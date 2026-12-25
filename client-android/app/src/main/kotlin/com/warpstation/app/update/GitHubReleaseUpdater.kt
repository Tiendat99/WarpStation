package com.warpstation.app.update

import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import com.warpstation.app.BuildConfig
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URI
import java.net.URL
import java.security.MessageDigest
import java.util.Locale
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

data class AndroidReleaseInfo(
    val currentVersion: String,
    val latestVersion: String,
    val updateAvailable: Boolean,
    val changelog: String,
    val apkUrl: String?,
    val sha256SumsUrl: String?,
)

sealed class AndroidUpdateResult {
    data class ReadyToInstall(val apkFile: File, val signingCertMatches: Boolean) : AndroidUpdateResult()
    data class NeedsInstallPermission(val settingsIntent: Intent) : AndroidUpdateResult()
    data class Error(val message: String) : AndroidUpdateResult()
}

/**
 * Checks GitHub Releases (`Tiendat99/WarpStation`), verifies `SHA256SUMS.txt` + APK signature,
 * and launches Android package installation via `FileProvider`.
 */
object GitHubReleaseUpdater {
    private const val REPO = "Tiendat99/WarpStation"
    private const val APK_ASSET_NAME = "WarpStation-android.apk"
    private const val MAX_APK_BYTES = 150L * 1024L * 1024L
    private const val MAX_SUMS_BYTES = 1L * 1024L * 1024L
    private val json = Json { ignoreUnknownKeys = true }

    fun parseSemver(raw: String): Triple<Long, Long, Long>? {
        val core = raw.trim().trimStart('v', 'V').substringBefore('-').substringBefore('+')
        val parts = core.split('.')
        val maj = parts.getOrNull(0)?.toLongOrNull() ?: return null
        val min = parts.getOrNull(1)?.toLongOrNull() ?: 0L
        val pat = parts.getOrNull(2)?.toLongOrNull() ?: 0L
        return Triple(maj, min, pat)
    }

    fun isNewerVersion(current: String, latest: String): Boolean {
        val c = parseSemver(current) ?: return false
        val l = parseSemver(latest) ?: return false
        if (l.first != c.first) return l.first > c.first
        if (l.second != c.second) return l.second > c.second
        return l.third > c.third
    }

    fun parseSha256Sums(contents: String): Map<String, String> {
        val out = mutableMapOf<String, String>()
        for (line in contents.lineSequence()) {
            val parts = line.trim().split(Regex("\\s+"))
            if (parts.size < 2) continue
            val hex = parts[0].lowercase(Locale.US)
            val fileName = parts[1].trimStart('*').substringAfterLast('/').substringAfterLast('\\').lowercase(Locale.US)
            if (hex.length == 64 && hex.all { it in '0'..'9' || it in 'a'..'f' }) {
                out[fileName] = hex
            }
        }
        return out
    }

    private fun requireHttpsUrl(raw: String): URL {
        val uri = URI(raw)
        require(uri.scheme.equals("https", ignoreCase = true)) { "Only HTTPS update URLs are allowed" }
        return uri.toURL()
    }

    fun checkLatestRelease(currentVersion: String = BuildConfig.VERSION_NAME): Result<AndroidReleaseInfo> = runCatching {
        val conn = (URL("https://api.github.com/repos/$REPO/releases/latest").openConnection() as HttpURLConnection).apply {
            connectTimeout = 5000
            readTimeout = 10000
            instanceFollowRedirects = true
            setRequestProperty("Accept", "application/vnd.github+json")
            setRequestProperty("User-Agent", "WarpStation-Android/$currentVersion")
        }
        val body = try {
            val code = conn.responseCode
            require(code in 200..299) { "GitHub API returned HTTP $code" }
            conn.inputStream.bufferedReader().use { it.readText() }
        } finally {
            conn.disconnect()
        }
        val root = json.parseToJsonElement(body).jsonObject
        val tag = root["tag_name"]?.jsonPrimitive?.content?.trim().orEmpty()
        require(tag.isNotEmpty()) { "Release missing tag_name" }
        val notes = root["body"]?.jsonPrimitive?.content.orEmpty()

        var apkUrl: String? = null
        var sumsUrl: String? = null
        val assets = root["assets"]?.jsonArray.orEmpty()
        for (el in assets) {
            val obj = el.jsonObject
            val name = obj["name"]?.jsonPrimitive?.content.orEmpty().lowercase(Locale.US)
            val dl = obj["browser_download_url"]?.jsonPrimitive?.content
            if (name == APK_ASSET_NAME.lowercase(Locale.US)) apkUrl = dl
            if (name == "sha256sums.txt") sumsUrl = dl
        }

        AndroidReleaseInfo(
            currentVersion = currentVersion,
            latestVersion = tag,
            updateAvailable = isNewerVersion(currentVersion, tag),
            changelog = notes,
            apkUrl = apkUrl,
            sha256SumsUrl = sumsUrl,
        )
    }

    fun downloadAndVerifyApk(
        context: Context,
        release: AndroidReleaseInfo,
        onProgress: (Int) -> Unit,
    ): AndroidUpdateResult {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !context.packageManager.canRequestPackageInstalls()) {
            val intent = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:${context.packageName}"),
            ).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            return AndroidUpdateResult.NeedsInstallPermission(intent)
        }

        val apkUrlStr = release.apkUrl ?: return AndroidUpdateResult.Error("Release missing $APK_ASSET_NAME")
        val sumsUrlStr = release.sha256SumsUrl ?: return AndroidUpdateResult.Error("Release missing SHA256SUMS.txt")

        val updatesDir = File(context.cacheDir, "updates").apply { mkdirs() }
        val apkFile = File(updatesDir, APK_ASSET_NAME)
        val tmpFile = File(updatesDir, "$APK_ASSET_NAME.tmp")

        return runCatching {
            onProgress(5)
            val sumsUrl = requireHttpsUrl(sumsUrlStr)
            val apkUrl = requireHttpsUrl(apkUrlStr)

            val sumsConn = (sumsUrl.openConnection() as HttpURLConnection).apply {
                connectTimeout = 6000
                readTimeout = 10000
                instanceFollowRedirects = true
                setRequestProperty("User-Agent", "WarpStation-Android/${BuildConfig.VERSION_NAME}")
            }
            val sumsText = try {
                val code = sumsConn.responseCode
                require(code in 200..299) { "SHA256SUMS download returned HTTP $code" }
                val len = sumsConn.contentLengthLong
                require(len <= MAX_SUMS_BYTES) { "SHA256SUMS file too large" }
                sumsConn.inputStream.bufferedReader().use { reader ->
                    val sb = StringBuilder()
                    val cbuf = CharArray(4096)
                    var totalChars = 0L
                    while (true) {
                        val n = reader.read(cbuf)
                        if (n <= 0) break
                        totalChars += n
                        require(totalChars <= MAX_SUMS_BYTES) { "SHA256SUMS file exceeded size cap" }
                        sb.append(cbuf, 0, n)
                    }
                    sb.toString()
                }
            } finally {
                sumsConn.disconnect()
            }

            val expectedSha = parseSha256Sums(sumsText)[APK_ASSET_NAME.lowercase(Locale.US)]
                ?: error("SHA256SUMS.txt has no digest for $APK_ASSET_NAME")

            tmpFile.delete()
            val conn = (apkUrl.openConnection() as HttpURLConnection).apply {
                connectTimeout = 6000
                readTimeout = 30000
                instanceFollowRedirects = true
                setRequestProperty("User-Agent", "WarpStation-Android/${BuildConfig.VERSION_NAME}")
            }
            val md = MessageDigest.getInstance("SHA-256")
            try {
                val code = conn.responseCode
                require(code in 200..299) { "APK download returned HTTP $code" }
                val total = conn.contentLengthLong.coerceAtLeast(0L)
                require(total <= MAX_APK_BYTES) { "APK exceeds maximum allowed size" }
                conn.inputStream.use { input ->
                    FileOutputStream(tmpFile).use { output ->
                        val buf = ByteArray(16 * 1024)
                        var readTotal = 0L
                        while (true) {
                            val n = input.read(buf)
                            if (n <= 0) break
                            readTotal += n
                            require(readTotal <= MAX_APK_BYTES) { "APK exceeded maximum allowed size" }
                            output.write(buf, 0, n)
                            md.update(buf, 0, n)
                            if (total > 0L) {
                                onProgress((10 + (readTotal * 85L / total)).toInt().coerceIn(10, 95))
                            }
                        }
                    }
                }
            } finally {
                conn.disconnect()
            }

            val actualSha = md.digest().joinToString("") { "%02x".format(Locale.US, it.toInt() and 0xFF) }
            if (!actualSha.equals(expectedSha, ignoreCase = true)) {
                tmpFile.delete()
                error("SHA-256 mismatch")
            }

            val certMatches = verifySameSigningCertificate(context, tmpFile)
            if (!certMatches) {
                tmpFile.delete()
                apkFile.delete()
                return AndroidUpdateResult.ReadyToInstall(apkFile, signingCertMatches = false)
            }

            if (apkFile.exists()) apkFile.delete()
            check(tmpFile.renameTo(apkFile)) { "Failed to finalize APK file" }
            onProgress(100)
            AndroidUpdateResult.ReadyToInstall(apkFile, signingCertMatches = true)
        }.getOrElse { err ->
            tmpFile.delete()
            apkFile.delete()
            AndroidUpdateResult.Error(err.message ?: "Download failed")
        }
    }

    fun launchApkInstaller(context: Context, apkFile: File) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", apkFile)
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        runCatching { context.startActivity(intent) }
    }

    @Suppress("DEPRECATION")
    private fun verifySameSigningCertificate(context: Context, apkFile: File): Boolean = runCatching {
        val pm = context.packageManager
        val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            PackageManager.GET_SIGNING_CERTIFICATES
        } else {
            PackageManager.GET_SIGNATURES
        }
        val installedInfo = pm.getPackageInfo(context.packageName, flags)
        val archiveInfo = pm.getPackageArchiveInfo(apkFile.absolutePath, flags) ?: return false
        val installedSigs = extractCertDigests(installedInfo)
        val archiveSigs = extractCertDigests(archiveInfo)
        installedSigs.isNotEmpty() && installedSigs == archiveSigs
    }.getOrDefault(false)

    @Suppress("DEPRECATION")
    private fun extractCertDigests(info: PackageInfo): Set<String> {
        val sigs = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            info.signingInfo?.apkContentsSigners
        } else {
            info.signatures
        } ?: return emptySet()
        val md = MessageDigest.getInstance("SHA-256")
        return sigs.map { sig ->
            md.digest(sig.toByteArray()).joinToString("") { "%02x".format(Locale.US, it.toInt() and 0xFF) }
        }.toSet()
    }
}
