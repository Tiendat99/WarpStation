package com.warpstation.app.debug

import android.content.Context
import java.io.File
import java.io.PrintWriter
import java.io.StringWriter
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Lightweight local crash recorder for Android diagnostics (stores no secrets/keys/tokens).
 */
object CrashGuard {
    private const val LOG_DIR = "logs"
    private const val CRASH_FILE = "last_crash.txt"
    private const val MAX_STACK_CHARS = 3500

    @Volatile
    private var installed = false

    fun install(context: Context) {
        if (installed) return
        installed = true
        val appContext = context.applicationContext
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, throwable ->
            runCatching {
                val file = crashFile(appContext)
                file.parentFile?.mkdirs()
                val sw = StringWriter()
                throwable.printStackTrace(PrintWriter(sw))
                val ts = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US).format(Date())
                val body = buildString {
                    appendLine("[$ts] Thread: ${thread.name}")
                    appendLine("${throwable.javaClass.name}: ${throwable.message.orEmpty()}")
                    appendLine(sw.toString().take(MAX_STACK_CHARS))
                }
                file.writeText(body)
            }
            previous?.uncaughtException(thread, throwable)
        }
    }

    fun readLastCrashSummary(context: Context): String? =
        runCatching {
            val file = crashFile(context.applicationContext)
            if (!file.exists()) return null
            file.readText().trim().takeIf { it.isNotEmpty() }
        }.getOrNull()

    fun clearLastCrash(context: Context) {
        runCatching {
            val file = crashFile(context.applicationContext)
            if (file.exists()) file.delete()
        }
    }

    private fun crashFile(context: Context): File = File(File(context.filesDir, LOG_DIR), CRASH_FILE)
}
