<#
.SYNOPSIS
    Local release bundler producing Windows EXE, Android APK, and `SHA256SUMS.txt` under `./dist/`.
.DESCRIPTION
    Optionally performs Windows Authenticode signing if `WARP_WINDOWS_PFX` is set, and Android APK v2/v3
    signing if `WARP_KEYSTORE_PATH` + password/alias environment variables are configured.
#>

param(
    [switch]$SkipTests
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$distDir = Join-Path $repoRoot "dist"
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

$hostArgs = @("-Release")
if ($SkipTests) { $hostArgs += "-SkipTests" }
& (Join-Path $PSScriptRoot "build-host.ps1") @hostArgs

$androidArgs = @("-Release")
if ($SkipTests) { $androidArgs += "-SkipTests" }
& (Join-Path $PSScriptRoot "build-android.ps1") @androidArgs

$exeSrc = Join-Path $repoRoot "host-rust\target\release\warp-station.exe"
$exeDst = Join-Path $distDir "warp-station-windows-x64.exe"
Copy-Item -Force $exeSrc $exeDst

if ($env:WARP_WINDOWS_PFX -and (Test-Path $env:WARP_WINDOWS_PFX)) {
    $signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($signtool) {
        $stArgs = @("sign", "/fd", "SHA256", "/f", $env:WARP_WINDOWS_PFX, "/tr", "http://timestamp.digicert.com", "/td", "SHA256")
        if ($env:WARP_WINDOWS_PFX_PASSWORD) { $stArgs += @("/p", $env:WARP_WINDOWS_PFX_PASSWORD) }
        $stArgs += $exeDst
        & $signtool.Source @stArgs
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } else {
        Write-Warning "signtool.exe not found in PATH; skipping Authenticode signature."
    }
}

$apkSigned = Join-Path $repoRoot "client-android\app\build\outputs\apk\release\app-release.apk"
$apkUnsigned = Join-Path $repoRoot "client-android\app\build\outputs\apk\release\app-release-unsigned.apk"
$apkDst = Join-Path $distDir "WarpStation-android.apk"
if (Test-Path $apkSigned) {
    Copy-Item -Force $apkSigned $apkDst
} elseif (Test-Path $apkUnsigned) {
    Copy-Item -Force $apkUnsigned $apkDst
    Write-Warning "Android release keystore not set; copied unsigned APK to $apkDst"
}

Push-Location $distDir
try {
    $hashes = @("warp-station-windows-x64.exe", "WarpStation-android.apk") | ForEach-Object {
        $h = (Get-FileHash -Algorithm SHA256 $_).Hash.ToLowerInvariant()
        "$h  $_"
    }
    [IO.File]::WriteAllLines((Join-Path $distDir "SHA256SUMS.txt"), $hashes, [System.Text.UTF8Encoding]::new($false))
    Write-Host "`nGenerated dist/SHA256SUMS.txt:"
    $hashes | ForEach-Object { Write-Host "  $_" }
}
finally {
    Pop-Location
}
