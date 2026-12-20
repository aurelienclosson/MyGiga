# ==============================================================================
# MyGiga — Single-Process Native Windows Packaging Script
#
# Owns Windows x86_64 validation, release compilation of `mygigadesktop`
# (`MyGiga.exe`), standalone compilation of `mygigainstaller` (`MyGiga-Setup.exe`)
# embedding the verified release payload, staging into `dist/`, and UTF-8 (no BOM)
# `SHA256SUMS` emission.
#
# Enforces:
#   - Immutable tracked `Cargo.toml` manifests (verified via SHA-256 before/after)
#   - Zero forbidden WebView2 / external helper / secret key files in `dist/`
#   - Verified `MYGIGA_PAYLOAD_REAL=1` inside `MyGiga-Setup.exe` (`--verify-payload`)
# ==============================================================================
param(
    [string]$OutDir = '',
    [switch]$SkipTests,
    [switch]$NoBump
)

$ErrorActionPreference = 'Stop'
$null = $NoBump

$root = [System.IO.Path]::GetFullPath((Get-Item -LiteralPath $PSScriptRoot).Parent.Parent.FullName)
$rootManifest = Join-Path $root 'Cargo.toml'
$installerManifest = Join-Path $root 'apps\installer\Cargo.toml'

if (-not (Test-Path -LiteralPath $rootManifest -PathType Leaf)) {
    throw "Root Cargo manifest missing: $rootManifest"
}
if (-not (Test-Path -LiteralPath $installerManifest -PathType Leaf)) {
    throw "Installer Cargo manifest missing: $installerManifest"
}

$distDir = if ($OutDir) { [System.IO.Path]::GetFullPath($OutDir) } else { Join-Path $root 'dist' }

$forbiddenPatterns = @('webview2', 'webkit2gtk', 'deno', 'yt-dlp', '\.key$', '\.sec$', '\.pfx$', '\.p12$', '\.pub$')
function Assert-CleanStagingDirectory([string]$DirectoryPath) {
    if (-not (Test-Path -LiteralPath $DirectoryPath -PathType Container)) {
        return
    }
    $entries = Get-ChildItem -LiteralPath $DirectoryPath -Recurse -File -ErrorAction SilentlyContinue
    foreach ($entry in $entries) {
        foreach ($pattern in $forbiddenPatterns) {
            if ($entry.Name -match "(?i)$pattern") {
                throw "Forbidden file detected in release staging directory: $($entry.FullName)"
            }
        }
    }
}

$rootHashBefore = (Get-FileHash -LiteralPath $rootManifest -Algorithm SHA256).Hash
$installerHashBefore = (Get-FileHash -LiteralPath $installerManifest -Algorithm SHA256).Hash

Get-Process -Name 'MyGiga*' -ErrorAction SilentlyContinue | Where-Object {
    $_.Path -and (
        $_.Path.StartsWith($root, [System.StringComparison]::OrdinalIgnoreCase) -or
        $_.Path.StartsWith($distDir, [System.StringComparison]::OrdinalIgnoreCase)
    )
} | Stop-Process -Force

Push-Location $root
try {
    if (-not $SkipTests) {
        Write-Host '==> Running workspace clippy & unit tests (0 warnings enforced)...' -ForegroundColor Cyan
        & cargo clippy --workspace --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        & cargo test --workspace
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    Write-Host '==> Building MyGiga.exe (--release)...' -ForegroundColor Cyan
    & cargo build --release -p mygigadesktop --bin MyGiga
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
    $builtAppExe = Join-Path $targetRoot 'release\MyGiga.exe'
    if (-not (Test-Path -LiteralPath $builtAppExe -PathType Leaf) -or ((Get-Item -LiteralPath $builtAppExe).Length -le 0)) {
        throw "Compiled release executable missing or empty: $builtAppExe"
    }

    $installerTargetDir = Join-Path $targetRoot 'installer_build'
    if (-not $SkipTests) {
        Write-Host '==> Running standalone installer clippy & unit tests...' -ForegroundColor Cyan
        & cargo clippy --manifest-path $installerManifest --target-dir $installerTargetDir --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        & cargo test --manifest-path $installerManifest --target-dir $installerTargetDir
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    Write-Host '==> Building MyGiga-Setup.exe (--release, embedding MyGiga.exe)...' -ForegroundColor Cyan
    & cargo build --release --manifest-path $installerManifest --target-dir $installerTargetDir
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $builtSetupExe = Join-Path $installerTargetDir 'release\MyGiga-Setup.exe'
    if (-not (Test-Path -LiteralPath $builtSetupExe -PathType Leaf) -or ((Get-Item -LiteralPath $builtSetupExe).Length -le 0)) {
        throw "Compiled installer executable missing or empty: $builtSetupExe"
    }

    $verifyTmp = Join-Path ([System.IO.Path]::GetTempPath()) "mygiga_payload_check_$([guid]::NewGuid().ToString('N')).json"
    try {
        & $builtSetupExe --verify-payload --out $verifyTmp | Out-Null
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $verifyTmp -PathType Leaf)) {
            throw 'MyGiga-Setup.exe --verify-payload failed.'
        }
        $payloadReport = Get-Content -LiteralPath $verifyTmp -Raw -Encoding UTF8 | ConvertFrom-Json
        if (-not $payloadReport.payload_real) {
            throw 'Refusing release staging: MyGiga-Setup.exe reported payload_real = false.'
        }
        $expectedAppSha = (Get-FileHash -LiteralPath $builtAppExe -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($payloadReport.payload_sha256.ToLowerInvariant() -ne $expectedAppSha) {
            throw "Embedded payload SHA-256 ($($payloadReport.payload_sha256)) does not match MyGiga.exe ($expectedAppSha)."
        }
    } finally {
        if (Test-Path -LiteralPath $verifyTmp) {
            Remove-Item -LiteralPath $verifyTmp -Force -ErrorAction SilentlyContinue
        }
    }

    New-Item -ItemType Directory -Path $distDir -Force | Out-Null
    Get-ChildItem -LiteralPath $distDir -File -ErrorAction SilentlyContinue | Where-Object {
        $_.Name -in @('MyGiga.exe', 'MyGiga.exe.minisig', 'MyGiga-Setup.exe', 'MyGiga-Setup.exe.minisig', 'SHA256SUMS')
    } | Remove-Item -Force
    Assert-CleanStagingDirectory $distDir

    Copy-Item -LiteralPath $builtAppExe -Destination (Join-Path $distDir 'MyGiga.exe') -Force
    Copy-Item -LiteralPath $builtSetupExe -Destination (Join-Path $distDir 'MyGiga-Setup.exe') -Force

    $digestFiles = @('MyGiga.exe', 'MyGiga-Setup.exe')
    $shaLines = foreach ($fileName in $digestFiles) {
        $full = Join-Path $distDir $fileName
        $hash = (Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $fileName"
    }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllLines((Join-Path $distDir 'SHA256SUMS'), $shaLines, $utf8NoBom)

    Assert-CleanStagingDirectory $distDir
} finally {
    Pop-Location
}

$rootHashAfter = (Get-FileHash -LiteralPath $rootManifest -Algorithm SHA256).Hash
$installerHashAfter = (Get-FileHash -LiteralPath $installerManifest -Algorithm SHA256).Hash
if ($rootHashBefore -ne $rootHashAfter -or $installerHashBefore -ne $installerHashAfter) {
    throw 'Tracked Cargo.toml manifest was unexpectedly modified during release build.'
}

Write-Host "==> MyGiga release deliverables staged in ${distDir}:" -ForegroundColor Green
Get-ChildItem -LiteralPath $distDir -File | Select-Object Name, Length
