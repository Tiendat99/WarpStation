<#
.SYNOPSIS
    Local release bundler producing portable `warp-station-windows-x64.zip`, `WarpStation-android.apk`, and `SHA256SUMS.txt` under `./dist/`.
.DESCRIPTION
    Packages the silent zero-terminal Windows Host (`warp-station.exe`) inside a standalone `WarpStation/` ZIP bundle
    with README.txt, LICENSE, THIRD_PARTY_NOTICES.txt, windows-sig.txt, inner SHA256SUMS.txt, and default `./data/config.toml`.
    Optionally performs Windows Authenticode signing if `WARP_WINDOWS_PFX` is set, and Android APK v2/v3 signing if `WARP_KEYSTORE_PATH` is set.
#>

param(
    [switch]$SkipTests
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$distDir = Join-Path $repoRoot "dist"
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

$hostParams = @{ Release = $true; SkipTests = [bool]$SkipTests }
& (Join-Path $PSScriptRoot "build-host.ps1") @hostParams
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$androidParams = @{ Release = $true; SkipTests = [bool]$SkipTests }
& (Join-Path $PSScriptRoot "build-android.ps1") @androidParams
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$stageRoot = Join-Path $distDir "WarpStation"
if (Test-Path $stageRoot) {
    Remove-Item -Recurse -Force $stageRoot
}
$stageData = Join-Path $stageRoot "data"
New-Item -ItemType Directory -Force -Path $stageRoot, $stageData | Out-Null

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repoRoot "host-rust\target" }
$exeSrc = Join-Path $targetDir "release\warp-station.exe"
$exeDst = Join-Path $stageRoot "warp-station.exe"
Copy-Item -Force $exeSrc $exeDst

$sigText = "WINDOWS_SIGNING=Unsigned (SHA-256 checksum verified)"
if ($env:WARP_WINDOWS_PFX -and (Test-Path $env:WARP_WINDOWS_PFX)) {
    $signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($signtool) {
        $stArgs = @("sign", "/fd", "SHA256", "/f", $env:WARP_WINDOWS_PFX, "/tr", "http://timestamp.digicert.com", "/td", "SHA256")
        if ($env:WARP_WINDOWS_PFX_PASSWORD) { $stArgs += @("/p", $env:WARP_WINDOWS_PFX_PASSWORD) }
        $stArgs += $exeDst
        & $signtool.Source @stArgs
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        $sigText = "WINDOWS_SIGNING=Authenticode (SHA-256 Timestamped)"
    } else {
        Write-Warning "signtool.exe not found in PATH; skipping Authenticode signature."
    }
}

$readmeTxt = @(
    "WarpStation (Windows Portable Host)",
    "===================================",
    "",
    "1. PORTABLE QUICK START",
    "   - Extract the entire WarpStation folder anywhere (e.g. D:\WarpStation\).",
    "   - Run warp-station.exe directly -- NO terminal window is opened in GUI or tray mode.",
    "   - All settings, backups, certificates, SteamGridDB cache, and staged updates stay inside .\data\.",
    "   - Run from PowerShell for CLI diagnostics: .\warp-station.exe doctor",
    "",
    "2. INSTANT QR-ONLY PAIRING",
    "   - Open Link QR in the left Orbital rail.",
    "   - Open WarpStation on Android -> Scan QR Code (100% QR-Only, zero manual IP or PIN entry).",
    "",
    "3. STEAMGRIDDB AUTO-ARTWORK & STEAM SYNC",
    "   - Add your game folders in Vault / Settings.",
    "   - Optional: paste your free SteamGridDB API key in Settings to enable 600x900 / 920x430 / 1920x620 / logo artwork search; keyless fallback uses Steam CDN + Orbital procedural covers.",
    "",
    "4. SELF-UPDATE",
    "   - Update directly in Settings -> Updates, or trigger host updates remotely from your paired Android client.",
    "   - Your .\data\ folder is always preserved across updates.",
    "",
    "5. VERIFY CHECKSUMS",
    "   - Compare SHA256SUMS.txt inside this folder against your local files via PowerShell:",
    "     Get-FileHash .\warp-station.exe -Algorithm SHA256"
) -join "`r`n"
[IO.File]::WriteAllText((Join-Path $stageRoot "README.txt"), $readmeTxt, [System.Text.UTF8Encoding]::new($false))
Copy-Item -Force (Join-Path $repoRoot "LICENSE") (Join-Path $stageRoot "LICENSE")
Copy-Item -Force (Join-Path $repoRoot "THIRD_PARTY_NOTICES.md") (Join-Path $stageRoot "THIRD_PARTY_NOTICES.txt")
Copy-Item -Force (Join-Path $repoRoot "assets\fonts\OFL.txt") (Join-Path $stageRoot "OFL.txt")
[IO.File]::WriteAllText((Join-Path $stageRoot "windows-sig.txt"), $sigText, [System.Text.UTF8Encoding]::new($false))

$defaultConfigToml = @(
    "# WarpStation Portable Host Configuration",
    "# Stored cleanly inside .\data\config.toml alongside warp-station.exe",
    "# Omit 'language' to auto-detect from your Windows display language ('en' or 'vi').",
    "control_port = 48100",
    "media_port = 48101",
    "auto_sync_on_startup = false",
    "minimize_to_tray_on_close = true",
    "auto_fetch_artwork = true"
) -join "`r`n"
[IO.File]::WriteAllText((Join-Path $stageData "config.toml"), $defaultConfigToml, [System.Text.UTF8Encoding]::new($false))

Push-Location $stageRoot
try {
    $innerFiles = @(
        "warp-station.exe",
        "README.txt",
        "LICENSE",
        "THIRD_PARTY_NOTICES.txt",
        "OFL.txt",
        "windows-sig.txt",
        "data/config.toml"
    )
    $innerHashes = $innerFiles | ForEach-Object {
        $h = (Get-FileHash -Algorithm SHA256 $_).Hash.ToLowerInvariant()
        "$h  $_"
    }
    [IO.File]::WriteAllLines((Join-Path $stageRoot "SHA256SUMS.txt"), $innerHashes, [System.Text.UTF8Encoding]::new($false))
}
finally {
    Pop-Location
}

$zipDst = Join-Path $distDir "warp-station-windows-x64.zip"
if (Test-Path $zipDst) { Remove-Item -Force $zipDst }
Compress-Archive -Path $stageRoot -DestinationPath $zipDst -CompressionLevel Optimal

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
    $assets = @("warp-station-windows-x64.zip")
    if (Test-Path $apkDst) { $assets += "WarpStation-android.apk" }
    $hashes = $assets | ForEach-Object {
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
