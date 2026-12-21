package com.warpstation.app.ui.i18n

import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import com.warpstation.app.data.AppLanguage
import java.util.Locale

private val LocalWarpResources = staticCompositionLocalOf<Resources> {
    error("LocalWarpResources not provided")
}

fun AppLanguage.toLocale(): Locale = when (this) {
    AppLanguage.VI -> Locale.forLanguageTag("vi")
    AppLanguage.EN -> Locale.ENGLISH
}

fun localizedResources(context: Context, language: AppLanguage): Resources {
    val config = Configuration(context.resources.configuration).apply {
        setLocale(language.toLocale())
    }
    return context.createConfigurationContext(config).resources
}

fun localizedString(
    context: Context,
    language: AppLanguage,
    @StringRes id: Int,
    vararg args: Any,
): String {
    val res = localizedResources(context, language)
    return if (args.isEmpty()) res.getString(id) else res.getString(id, *args)
}

@Composable
fun ProvideWarpLanguage(
    language: AppLanguage,
    content: @Composable () -> Unit,
) {
    val context = LocalContext.current
    val resources = remember(context, language) {
        localizedResources(context, language)
    }
    CompositionLocalProvider(LocalWarpResources provides resources) {
        content()
    }
}

@Composable
fun warpString(@StringRes id: Int, vararg args: Any): String {
    val res = LocalWarpResources.current
    return if (args.isEmpty()) res.getString(id) else res.getString(id, *args)
}
