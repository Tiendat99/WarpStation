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
import java.net.URL
import java.security.MessageDigest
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
            val hex = parts[0].lowercase()
            val fileName = parts[1].trimStart('*').substringAfterLast('/').substringAfterLast('\\').lowercase()
            if (hex.length == 64 && hex.all { it in '0'..'9' || it in 'a'..'f' }) {
                out[fileName] = hex
            }
        }
        return out
    }

    fun checkLatestRelease(currentVersion: String = BuildConfig.VERSION_NAME): Result<AndroidReleaseInfo> = runCatching {
        val conn = (URL("https://api.github.com/repos/$REPO/releases/latest").openConnection() as HttpURLConnection).apply {
            connectTimeout = 5000
            readTimeout = 10000
            setRequestProperty("Accept", "application/vnd.github+json")
            setRequestProperty("User-Agent", "WarpStation-Android/$currentVersion")
        }
        val body = conn.inputStream.bufferedReader().use { it.readText() }
        val root = json.parseToJsonElement(body).jsonObject
        val tag = root["tag_name"]?.jsonPrimitive?.content?.trim().orEmpty()
        require(tag.isNotEmpty()) { "Release missing tag_name" }
        val notes = root["body"]?.jsonPrimitive?.content.orEmpty()

        var apkUrl: String? = null
        var sumsUrl: String? = null
        val assets = root["assets"]?.jsonArray.orEmpty()
        for (el in assets) {
            val obj = el.jsonObject
            val name = obj["name"]?.jsonPrimitive?.content.orEmpty().lowercase()
            val dl = obj["browser_download_url"]?.jsonPrimitive?.content
            if (name == APK_ASSET_NAME.lowercase()) apkUrl = dl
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

        val apkUrl = release.apkUrl ?: return AndroidUpdateResult.Error("Release missing $APK_ASSET_NAME")
        val sumsUrl = release.sha256SumsUrl ?: return AndroidUpdateResult.Error("Release missing SHA256SUMS.txt")

        return runCatching {
            onProgress(5)
            val sumsText = URL(sumsUrl).openStream().bufferedReader().use { it.readText() }
            val expectedSha = parseSha256Sums(sumsText)[APK_ASSET_NAME.lowercase()]
                ?: error("SHA256SUMS.txt has no digest for $APK_ASSET_NAME")

            val updatesDir = File(context.cacheDir, "updates").apply { mkdirs() }
            val apkFile = File(updatesDir, APK_ASSET_NAME)

            val conn = (URL(apkUrl).openConnection() as HttpURLConnection).apply {
                connectTimeout = 6000
                readTimeout = 30000
                setRequestProperty("User-Agent", "WarpStation-Android/${BuildConfig.VERSION_NAME}")
            }
            val total = conn.contentLengthLong.coerceAtLeast(0L)
            val md = MessageDigest.getInstance("SHA-256")
            conn.inputStream.use { input ->
                FileOutputStream(apkFile).use { output ->
                    val buf = ByteArray(16 * 1024)
                    var readTotal = 0L
                    while (true) {
                        val n = input.read(buf)
                        if (n <= 0) break
                        output.write(buf, 0, n)
                        md.update(buf, 0, n)
                        readTotal += n
                        if (total > 0L) {
                            onProgress((10 + (readTotal * 85L / total)).toInt().coerceIn(10, 95))
                        }
                    }
                }
            }

            val actualSha = md.digest().joinToString("") { "%02x".format(it.toInt() and 0xFF) }
            if (!actualSha.equals(expectedSha, ignoreCase = true)) {
                apkFile.delete()
                error("SHA-256 mismatch: expected $expectedSha, got $actualSha")
            }

            val certMatches = verifySameSigningCertificate(context, apkFile)
            onProgress(100)
            AndroidUpdateResult.ReadyToInstall(apkFile, certMatches)
        }.getOrElse { err ->
            AndroidUpdateResult.Error(err.message ?: "Download failed")
        }
    }

    fun launchApkInstaller(context: Context, apkFile: File) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", apkFile)
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        context.startActivity(intent)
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
    }.getOrDefault(true)

    @Suppress("DEPRECATION")
    private fun extractCertDigests(info: PackageInfo): Set<String> {
        val sigs = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            info.signingInfo?.apkContentsSigners
        } else {
            info.signatures
        } ?: return emptySet()
        val md = MessageDigest.getInstance("SHA-256")
        return sigs.map { sig ->
            md.digest(sig.toByteArray()).joinToString("") { "%02x".format(it.toInt() and 0xFF) }
        }.toSet()
    }
}
