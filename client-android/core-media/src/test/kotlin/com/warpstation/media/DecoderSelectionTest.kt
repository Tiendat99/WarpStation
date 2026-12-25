package com.warpstation.media

import android.media.MediaFormat
import com.warpstation.media.video.CodecCandidateInfo
import com.warpstation.media.video.DecoderProfile
import com.warpstation.media.video.HardwareDecoderSelector
import com.warpstation.proto.tls.VideoCodec
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class DecoderSelectionTest {
    @Test
    fun ranksVendorHardwareDecodersAboveSoftwareCodecs() {
        val candidates = listOf(
            CodecCandidateInfo("c2.android.hevc.decoder", isEncoder = false, isSoftwareOnly = true, isHardwareAccelerated = false, supportsLowLatencyFeature = false),
            CodecCandidateInfo("c2.qti.hevc.decoder", isEncoder = false, isSoftwareOnly = false, isHardwareAccelerated = true, supportsLowLatencyFeature = true),
            CodecCandidateInfo("OMX.qcom.video.decoder.hevc", isEncoder = false, isSoftwareOnly = false, isHardwareAccelerated = true, supportsLowLatencyFeature = false),
        )
        val ranked = HardwareDecoderSelector.rankDecoderCandidates(candidates)
        assertEquals("c2.qti.hevc.decoder", ranked.first().name)
        assertEquals("c2.android.hevc.decoder", ranked.last().name)
    }

    @Test
    fun buildsCompleteStallFallbackLadderFromHevcToH264Safe() {
        val ladder = HardwareDecoderSelector.buildFallbackLadder(VideoCodec.Hevc, hdr10 = true)
        assertEquals(
            listOf(
                DecoderProfile(VideoCodec.Hevc, preferLowLatency = true, hdr10 = true),
                DecoderProfile(VideoCodec.Hevc, preferLowLatency = false, hdr10 = true),
                DecoderProfile(VideoCodec.H264, preferLowLatency = true, hdr10 = false),
                DecoderProfile(VideoCodec.H264, preferLowLatency = false, hdr10 = false),
            ),
            ladder,
        )
        assertTrue(HardwareDecoderSelector.mimeTypeFor(VideoCodec.Av1) == "video/av01")
    }

    @Test
    fun selectsBt709FullRangeForSdrAndBt2020PqLimitedForHdr10() {
        val sdr = HardwareDecoderSelector.colorConfigFor(hdr10 = false)
        assertEquals(MediaFormat.COLOR_STANDARD_BT709, sdr.standard)
        assertEquals(MediaFormat.COLOR_TRANSFER_SDR_VIDEO, sdr.transfer)
        assertEquals(MediaFormat.COLOR_RANGE_LIMITED, sdr.range)

        val hdr = HardwareDecoderSelector.colorConfigFor(hdr10 = true)
        assertEquals(MediaFormat.COLOR_STANDARD_BT2020, hdr.standard)
        assertEquals(MediaFormat.COLOR_TRANSFER_ST2084, hdr.transfer)
        assertEquals(MediaFormat.COLOR_RANGE_LIMITED, hdr.range)
    }
}
