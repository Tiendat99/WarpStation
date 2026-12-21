<#
.SYNOPSIS
    Build & verify script for WarpStation Windows Host (`warp-station.exe`).
.DESCRIPTION
    1. Ensures Visual Studio CMake (`opus-static-sys`) is on `PATH`.
    2. Builds `warp-xinput-shim.dll` for `x86_64-pc-windows-msvc` and `i686-pc-windows-msvc`.
    3. Runs formatting, Clippy (`-D warnings`), workspace unit/integration tests, and optional release build.
#>

param(
    [switch]$Release,
    [switch]$SkipTests
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

# Ensure CMake is available for compiling static `libopus` (`opus-static-sys`).
if (-not (Get-Command cmake -ErrorAction SilentlyContinue)) {
    $cmakeCandidates = @(
        "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Community\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Professional\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin",
        "C:\Program Files\Microsoft Visual Studio\2022\Enterprise\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin"
    )
    foreach ($dir in $cmakeCandidates) {
        if (Test-Path (Join-Path $dir "cmake.exe")) {
            $env:PATH = "$dir;$env:PATH"
            Write-Host "Added VS CMake to PATH: $dir"
            break
        }
    }
}

Push-Location (Join-Path $PSScriptRoot "..\host-rust")
try {
    Write-Host "[1/4] Building warp-xinput-shim (x64 & x86)..."
    cargo build -p warp-xinput-shim --release --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $installedTargets = rustup target list --installed
    if ($installedTargets -contains "i686-pc-windows-msvc") {
        cargo build -p warp-xinput-shim --release --target i686-pc-windows-msvc
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } else {
        Write-Warning "i686-pc-windows-msvc target not installed; 32-bit game XInput shim omitted."
    }

    Write-Host "[2/4] Running cargo fmt & clippy..."
    cargo fmt --all -- --check
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    cargo clippy --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    if (-not $SkipTests) {
        Write-Host "[3/4] Running workspace tests..."
        cargo test --workspace
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if ($Release) {
        Write-Host "[4/4] Building portable release binary warp-station.exe..."
        cargo build -p warp-app --release
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path (Get-Location) "target" }
        $exe = Join-Path $targetDir "release\warp-station.exe"
        Write-Host "Built: $exe ($((Get-Item $exe).Length) bytes)"
    }
}
finally {
    Pop-Location
}
