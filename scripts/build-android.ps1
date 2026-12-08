<#
.SYNOPSIS
    Build & verify script for WarpStation Android Client (`WarpStation-android.apk`).
.DESCRIPTION
    1. Resolves JDK 17 (`JAVA_HOME`) and Android SDK (`ANDROID_HOME`).
    2. Runs `:core-proto:test` and `testDebugUnitTest`.
    3. Builds debug APK (and R8-minified release APK when `-Release` is passed).
#>

param(
    [switch]$Release,
    [switch]$SkipTests
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if (-not $env:JAVA_HOME -or -not (Test-Path (Join-Path $env:JAVA_HOME "bin\java.exe"))) {
    $jdkCandidates = @(
        (Get-ChildItem "$env:ProgramFiles\Eclipse Adoptium\jdk-17*" -Directory -ErrorAction SilentlyContinue),
        (Get-ChildItem "$env:ProgramFiles\Microsoft\jdk-17*" -Directory -ErrorAction SilentlyContinue),
        (Get-ChildItem "$env:ProgramFiles\Java\jdk-17*" -Directory -ErrorAction SilentlyContinue),
        (Get-Item "$env:ProgramFiles\Android\Android Studio\jbr" -ErrorAction SilentlyContinue)
    ) | Where-Object { $_ -and (Test-Path (Join-Path $_.FullName "bin\java.exe")) } | Select-Object -First 1
    if ($jdkCandidates) {
        $env:JAVA_HOME = $jdkCandidates.FullName
        Write-Host "Using JAVA_HOME: $env:JAVA_HOME"
    } elseif (-not (Get-Command java -ErrorAction SilentlyContinue)) {
        throw "JDK 17 not found. Please install JDK 17 and set JAVA_HOME."
    }
}
if (-not $env:ANDROID_HOME) {
    if ($env:ANDROID_SDK_ROOT -and (Test-Path $env:ANDROID_SDK_ROOT)) {
        $env:ANDROID_HOME = $env:ANDROID_SDK_ROOT
    } elseif ($env:LOCALAPPDATA -and (Test-Path (Join-Path $env:LOCALAPPDATA "Android\Sdk"))) {
        $env:ANDROID_HOME = Join-Path $env:LOCALAPPDATA "Android\Sdk"
    }
}

Push-Location (Join-Path $PSScriptRoot "..\client-android")
try {
    $tasks = @()
    if (-not $SkipTests) {
        $tasks += ":core-proto:test"
        $tasks += "testDebugUnitTest"
    }
    $tasks += "assembleDebug"
    if ($Release) {
        $tasks += "assembleRelease"
    }

    Write-Host "Running Gradle tasks: $($tasks -join ' ')"
    & .\gradlew.bat @tasks --no-daemon
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $dbg = Join-Path (Get-Location) "app\build\outputs\apk\debug\app-debug.apk"
    if (Test-Path $dbg) {
        Write-Host "Built Debug APK: $dbg ($((Get-Item $dbg).Length) bytes)"
    }
    if ($Release) {
        $relSigned = Join-Path (Get-Location) "app\build\outputs\apk\release\app-release.apk"
        $relUnsigned = Join-Path (Get-Location) "app\build\outputs\apk\release\app-release-unsigned.apk"
        if (Test-Path $relSigned) {
            Write-Host "Built Signed Release APK: $relSigned ($((Get-Item $relSigned).Length) bytes)"
        } elseif (Test-Path $relUnsigned) {
            Write-Host "Built Unsigned Release APK: $relUnsigned ($((Get-Item $relUnsigned).Length) bytes)"
        }
    }
}
finally {
    Pop-Location
}
