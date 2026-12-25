package com.warpstation.media.video

import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Build
import com.warpstation.proto.tls.VideoCodec

/** Frame presentation pacing strategy (`docs/PLAN.md §8.3`). */
enum class FramePacingMode {
    /** Lowest possible input latency: drops stale buffered frames when >= 2 outputs queue up. */
    IMMEDIATE,
    /** Smooth VSYNC-locked pacing targeting `nextVsyncNs` via `Choreographer`. */
    BALANCED,
}

/** Decoder configuration step along the crash/stall safe-fallback ladder. */
data class DecoderProfile(
    val codec: VideoCodec,
    val preferLowLatency: Boolean,
    val hdr10: Boolean = false,
)

/** Pure metadata describing an Android `MediaCodec` candidate for deterministic unit testing. */
data class CodecCandidateInfo(
    val name: String,
    val isEncoder: Boolean,
    val isSoftwareOnly: Boolean,
    val isHardwareAccelerated: Boolean,
    val supportsLowLatencyFeature: Boolean,
)

/** Pure colorimetry values applied to `MediaFormat` so SDR & HDR10 match the PC encoder exactly. */
data class VideoColorConfig(
    val standard: Int,
    val transfer: Int,
    val range: Int,
)

object HardwareDecoderSelector {
    /**
     * - SDR (`hdr10 == false`): BT.709 **Limited/Studio range (16-235)** matching Windows D3D11/MF encoder output.
     * - HDR10 (`hdr10 == true`): BT.2020 PQ (`ST2084`) Limited range per CTA-861/MediaCodec spec.
     */
    fun colorConfigFor(hdr10: Boolean): VideoColorConfig =
        if (hdr10) {
            VideoColorConfig(
                standard = MediaFormat.COLOR_STANDARD_BT2020,
                transfer = MediaFormat.COLOR_TRANSFER_ST2084,
                range = MediaFormat.COLOR_RANGE_LIMITED,
            )
        } else {
            VideoColorConfig(
                standard = MediaFormat.COLOR_STANDARD_BT709,
                transfer = MediaFormat.COLOR_TRANSFER_SDR_VIDEO,
                range = MediaFormat.COLOR_RANGE_LIMITED,
            )
        }

    fun mimeTypeFor(codec: VideoCodec): String =
        when (codec) {
            VideoCodec.H264 -> MediaFormat.MIMETYPE_VIDEO_AVC
            VideoCodec.Hevc -> MediaFormat.MIMETYPE_VIDEO_HEVC
            VideoCodec.Av1 -> "video/av01"
        }

    /**
     * Generates the ordered stall/codec-error fallback ladder (`docs/PLAN.md §8.3`):
     * e.g. `HEVC LowLatency -> HEVC Safe -> H.264 LowLatency -> H.264 Safe`.
     */
    fun buildFallbackLadder(initialCodec: VideoCodec, hdr10: Boolean): List<DecoderProfile> {
        val list = ArrayList<DecoderProfile>(6)
        when (initialCodec) {
            VideoCodec.Av1 -> {
                list.add(DecoderProfile(VideoCodec.Av1, preferLowLatency = true, hdr10 = hdr10))
                list.add(DecoderProfile(VideoCodec.Av1, preferLowLatency = false, hdr10 = hdr10))
                list.add(DecoderProfile(VideoCodec.Hevc, preferLowLatency = true, hdr10 = hdr10))
                list.add(DecoderProfile(VideoCodec.H264, preferLowLatency = false, hdr10 = false))
            }
            VideoCodec.Hevc -> {
                list.add(DecoderProfile(VideoCodec.Hevc, preferLowLatency = true, hdr10 = hdr10))
                list.add(DecoderProfile(VideoCodec.Hevc, preferLowLatency = false, hdr10 = hdr10))
                list.add(DecoderProfile(VideoCodec.H264, preferLowLatency = true, hdr10 = false))
                list.add(DecoderProfile(VideoCodec.H264, preferLowLatency = false, hdr10 = false))
            }
            VideoCodec.H264 -> {
                list.add(DecoderProfile(VideoCodec.H264, preferLowLatency = true, hdr10 = false))
                list.add(DecoderProfile(VideoCodec.H264, preferLowLatency = false, hdr10 = false))
            }
        }
        return list
    }

    /** Ranks decoders strictly favoring vendor hardware chips over generic/software implementations. */
    fun rankDecoderCandidates(candidates: List<CodecCandidateInfo>): List<CodecCandidateInfo> =
        candidates
            .filter { !it.isEncoder }
            .sortedByDescending { scoreCandidate(it) }

    private fun scoreCandidate(c: CodecCandidateInfo): Int {
        val lower = c.name.lowercase()
        val looksSoftware = c.isSoftwareOnly ||
            lower.startsWith("c2.android.") ||
            lower.startsWith("omx.google.") ||
            lower.contains(".sw.") ||
            lower.contains("ffmpeg")
        var score = 0
        if (!looksSoftware) score += 1_000
        if (c.isHardwareAccelerated) score += 500
        if (c.supportsLowLatencyFeature) score += 200
        if (lower.startsWith("c2.qti.") || lower.startsWith("omx.qcom.")) score += 150
        if (lower.startsWith("c2.mtk.") || lower.startsWith("omx.mtk.")) score += 140
        if (lower.startsWith("c2.exynos.") || lower.startsWith("omx.exynos.")) score += 140
        if (lower.startsWith("c2.google.")) score += 120 // Tensor HW video block
        return score
    }

    /** Selects the best hardware decoder name + `FEATURE_LowLatency` support for `mimeType`. */
    fun findBestHardwareDecoder(
        mimeType: String,
        excludedCodecNames: Set<String> = emptySet(),
    ): CodecCandidateInfo? {
        val codecList = MediaCodecList(MediaCodecList.REGULAR_CODECS)
        val candidates = codecList.codecInfos.mapNotNull { info ->
            if (info.isEncoder) return@mapNotNull null
            if (info.name in excludedCodecNames) return@mapNotNull null
            if (info.supportedTypes.none { it.equals(mimeType, ignoreCase = true) }) {
                return@mapNotNull null
            }
            val caps = runCatching { info.getCapabilitiesForType(mimeType) }.getOrNull()
            val supportsLowLatency = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && caps != null) {
                caps.isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency)
            } else {
                false
            }
            val lowerName = info.name.lowercase()
            val isSwOnly = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                info.isSoftwareOnly
            } else {
                lowerName.startsWith("omx.google.") || lowerName.startsWith("c2.android.")
            }
            val isHwAccel = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                info.isHardwareAccelerated
            } else {
                !isSwOnly
            }
            CodecCandidateInfo(
                name = info.name,
                isEncoder = false,
                isSoftwareOnly = isSwOnly,
                isHardwareAccelerated = isHwAccel,
                supportsLowLatencyFeature = supportsLowLatency,
            )
        }
        return rankDecoderCandidates(candidates).firstOrNull()
    }

    fun configureVideoFormat(
        profile: DecoderProfile,
        width: Int,
        height: Int,
        targetFps: Int,
        candidate: CodecCandidateInfo?,
    ): MediaFormat {
        val mime = mimeTypeFor(profile.codec)
        val format = MediaFormat.createVideoFormat(mime, width, height)
        format.setInteger(MediaFormat.KEY_PRIORITY, 0) // Real-time SoC scheduling priority
        format.setInteger(MediaFormat.KEY_OPERATING_RATE, targetFps.coerceAtLeast(30))
        format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, width * height)

        val color = colorConfigFor(profile.hdr10)
        format.setInteger(MediaFormat.KEY_COLOR_STANDARD, color.standard)
        format.setInteger(MediaFormat.KEY_COLOR_TRANSFER, color.transfer)
        format.setInteger(MediaFormat.KEY_COLOR_RANGE, color.range)

        if (profile.preferLowLatency) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R &&
                candidate?.supportsLowLatencyFeature == true
            ) {
                format.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            }
            // Vendor fallback for pre-Android 11 Snapdragon SoCs
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                runCatching {
                    format.setInteger("vendor.qti-ext-dec-low-latency.enable", 1)
                }
            }
        }
        return format
    }
}
