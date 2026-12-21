# ==============================================================================
# MyGiga — Native Rust + Flutter Desktop Windows Packaging Script (PS 5.1+)
#
# Orchestrates workspace checks (Rust + Flutter), release compilation of
# `mygigadesktop.dll` + `MyGiga.exe` (Flutter Desktop), standalone compilation
# of `mygigainstaller.dll` + `mygiga_setup_ui.exe` + `MyGiga-Setup.exe`,
# deterministic `MGPKV1` payload & installer-UI bundling, `--verify-payload`
# parity validation, `MGPKTAIL` companion packing for `dist/MyGiga.exe`, and
# UTF-8 (no BOM) `SHA256SUMS` emission.
#
# Enforces:
#   - Immutable tracked `Cargo.toml` manifests (verified via SHA-256 before/after)
#   - Zero forbidden WebView2 / external helper / secret key files in staging
#   - Verified `MYGIGA_PAYLOAD_REAL=1` and `payload_format="mgpk_v1"` in Setup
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
$desktopPubspec = Join-Path $root 'apps\desktop\pubspec.yaml'
$installerPubspec = Join-Path $root 'apps\installer\pubspec.yaml'

if (-not (Test-Path -LiteralPath $rootManifest -PathType Leaf)) {
    throw "Root Cargo manifest missing: $rootManifest"
}
if (-not (Test-Path -LiteralPath $installerManifest -PathType Leaf)) {
    throw "Installer Cargo manifest missing: $installerManifest"
}
if (-not (Test-Path -LiteralPath $desktopPubspec -PathType Leaf)) {
    throw "Desktop Flutter pubspec missing: $desktopPubspec"
}
if (-not (Test-Path -LiteralPath $installerPubspec -PathType Leaf)) {
    throw "Installer Flutter pubspec missing: $installerPubspec"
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

function Resolve-FlutterBat {
    foreach ($cmdName in @('flutter.bat', 'flutter')) {
        $cmd = Get-Command $cmdName -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($cmd -and $cmd.Source -and (Test-Path -LiteralPath $cmd.Source -PathType Leaf)) {
            $dir = Split-Path -Parent $cmd.Source
            $batSibling = Join-Path $dir 'flutter.bat'
            if (Test-Path -LiteralPath $batSibling -PathType Leaf) {
                return $batSibling
            }
            return $cmd.Source
        }
    }

    $candidates = @()
    if (-not [string]::IsNullOrWhiteSpace($env:FLUTTER_HOME)) {
        $candidates += (Join-Path $env:FLUTTER_HOME 'bin\flutter.bat')
    }
    if (-not [string]::IsNullOrWhiteSpace($env:USERPROFILE)) {
        $candidates += (Join-Path $env:USERPROFILE 'flutter\bin\flutter.bat')
    }
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return $candidate
        }
    }

    throw 'Unable to locate flutter.bat. Add Flutter to PATH or set FLUTTER_HOME / install under %USERPROFILE%\flutter.'
}

function Resolve-FlutterReleaseDir([string]$AppDir, [string]$ExeName) {
    $candidates = @(
        (Join-Path $AppDir 'build\windows\x64\runner\Release'),
        (Join-Path $AppDir 'build\windows\runner\Release')
    )
    foreach ($dir in $candidates) {
        $exePath = Join-Path $dir $ExeName
        if (Test-Path -LiteralPath $exePath -PathType Leaf) {
            return $dir
        }
    }
    throw "Flutter Windows Release output directory missing '$ExeName' under $AppDir\build\windows"
}

function Copy-CleanRuntimeBundle([string]$ReleaseDir, [string]$ExeName, [string]$DllPath, [string]$DestDir) {
    if (Test-Path -LiteralPath $DestDir) {
        Remove-Item -LiteralPath $DestDir -Recurse -Force
    }
    New-Item -ItemType Directory -Path $DestDir -Force | Out-Null

    $exeSrc = Join-Path $ReleaseDir $ExeName
    $flutterDllSrc = Join-Path $ReleaseDir 'flutter_windows.dll'
    $dataSrc = Join-Path $ReleaseDir 'data'

    foreach ($reqFile in @($exeSrc, $flutterDllSrc, $DllPath)) {
        if (-not (Test-Path -LiteralPath $reqFile -PathType Leaf) -or ((Get-Item -LiteralPath $reqFile).Length -le 0)) {
            throw "Required runtime file missing or empty: $reqFile"
        }
    }
    if (-not (Test-Path -LiteralPath $dataSrc -PathType Container)) {
        throw "Required Flutter data directory missing: $dataSrc"
    }

    Copy-Item -LiteralPath $exeSrc -Destination (Join-Path $DestDir $ExeName) -Force
    Copy-Item -LiteralPath $flutterDllSrc -Destination (Join-Path $DestDir 'flutter_windows.dll') -Force
    Copy-Item -LiteralPath $DllPath -Destination (Join-Path $DestDir ([System.IO.Path]::GetFileName($DllPath))) -Force
    Copy-Item -LiteralPath $dataSrc -Destination (Join-Path $DestDir 'data') -Recurse -Force
    Assert-CleanStagingDirectory $DestDir
}

$flutterBat = Resolve-FlutterBat
Write-Host "==> Using Flutter CLI: $flutterBat" -ForegroundColor Cyan

$rootHashBefore = (Get-FileHash -LiteralPath $rootManifest -Algorithm SHA256).Hash
$installerHashBefore = (Get-FileHash -LiteralPath $installerManifest -Algorithm SHA256).Hash

Get-Process -Name 'MyGiga*', 'mygiga_setup_ui*' -ErrorAction SilentlyContinue | Where-Object {
    $_.Path -and (
        $_.Path.StartsWith($root, [System.StringComparison]::OrdinalIgnoreCase) -or
        $_.Path.StartsWith($distDir, [System.StringComparison]::OrdinalIgnoreCase)
    )
} | Stop-Process -Force

$desktopAppDir = Join-Path $root 'apps\desktop'
$installerAppDir = Join-Path $root 'apps\installer'
$targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$installerTargetDir = Join-Path $targetRoot 'installer_build'

Push-Location $root
try {
    if (-not $SkipTests) {
        Write-Host '==> Running main Rust workspace checks (fmt, clippy, test)...' -ForegroundColor Cyan
        & cargo fmt --all -- --check
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        & cargo clippy --workspace --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        & cargo test --workspace
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        Write-Host '==> Running standalone installer Rust checks (fmt, clippy, test)...' -ForegroundColor Cyan
        & cargo fmt --manifest-path $installerManifest --all -- --check
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        & cargo clippy --manifest-path $installerManifest --target-dir $installerTargetDir --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        & cargo test --manifest-path $installerManifest --target-dir $installerTargetDir
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        Write-Host '==> Running Flutter analyze & test in apps/desktop...' -ForegroundColor Cyan
        Push-Location $desktopAppDir
        try {
            & $flutterBat analyze
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

            & $flutterBat test
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        } finally {
            Pop-Location
        }

        Write-Host '==> Running Flutter analyze & test in apps/installer...' -ForegroundColor Cyan
        Push-Location $installerAppDir
        try {
            & $flutterBat analyze
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

            & $flutterBat test
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        } finally {
            Pop-Location
        }
    }

    Write-Host '==> Building mygigadesktop.dll (--release)...' -ForegroundColor Cyan
    & cargo build --release -p mygigadesktop --lib
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $desktopDll = Join-Path $targetRoot 'release\mygigadesktop.dll'
    if (-not (Test-Path -LiteralPath $desktopDll -PathType Leaf) -or ((Get-Item -LiteralPath $desktopDll).Length -le 0)) {
        throw "Compiled desktop DLL missing or empty: $desktopDll"
    }

    Write-Host '==> Building apps/desktop Flutter Windows release...' -ForegroundColor Cyan
    Push-Location $desktopAppDir
    try {
        & $flutterBat build windows --release
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } finally {
        Pop-Location
    }

    $desktopReleaseDir = Resolve-FlutterReleaseDir $desktopAppDir 'MyGiga.exe'
    $desktopBundleDir = Join-Path $targetRoot 'release\mygiga_desktop_bundle'
    Copy-CleanRuntimeBundle $desktopReleaseDir 'MyGiga.exe' $desktopDll $desktopBundleDir

    Write-Host '==> Building mygigainstaller.dll (--release)...' -ForegroundColor Cyan
    & cargo build --release --manifest-path $installerManifest --target-dir $installerTargetDir --lib
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $installerDll = Join-Path $installerTargetDir 'release\mygigainstaller.dll'
    if (-not (Test-Path -LiteralPath $installerDll -PathType Leaf) -or ((Get-Item -LiteralPath $installerDll).Length -le 0)) {
        throw "Compiled installer DLL missing or empty: $installerDll"
    }

    Write-Host '==> Building apps/installer Flutter Windows release...' -ForegroundColor Cyan
    Push-Location $installerAppDir
    try {
        & $flutterBat build windows --release
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } finally {
        Pop-Location
    }

    $installerReleaseDir = Resolve-FlutterReleaseDir $installerAppDir 'mygiga_setup_ui.exe'
    $installerUiBundleDir = Join-Path $installerTargetDir 'release\mygiga_installer_ui_bundle'
    Copy-CleanRuntimeBundle $installerReleaseDir 'mygiga_setup_ui.exe' $installerDll $installerUiBundleDir

    Write-Host '==> Building bootstrap MyGiga-Setup.exe to pack MGPKV1 bundles...' -ForegroundColor Cyan
    & cargo build --release --manifest-path $installerManifest --target-dir $installerTargetDir --bin MyGiga-Setup
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $builtSetupExe = Join-Path $installerTargetDir 'release\MyGiga-Setup.exe'
    if (-not (Test-Path -LiteralPath $builtSetupExe -PathType Leaf) -or ((Get-Item -LiteralPath $builtSetupExe).Length -le 0)) {
        throw "Compiled installer executable missing or empty: $builtSetupExe"
    }

    $desktopMgpk = Join-Path $root 'target\release\MyGiga_bundle.mgpk'
    $installerUiMgpk = Join-Path $root 'target\installer_build\release\MyGiga_installer_ui.mgpk'

    $packerExe = Join-Path ([System.IO.Path]::GetTempPath()) "mygiga_packer_$([guid]::NewGuid().ToString('N')).exe"
    Copy-Item -LiteralPath $builtSetupExe -Destination $packerExe -Force
    try {
        & $packerExe --pack-mgpk $desktopBundleDir $desktopMgpk | Out-Host
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        & $packerExe --pack-mgpk $installerUiBundleDir $installerUiMgpk | Out-Host
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } finally {
        if (Test-Path -LiteralPath $packerExe) {
            Remove-Item -LiteralPath $packerExe -Force -ErrorAction SilentlyContinue
        }
    }

    Write-Host '==> Rebuilding MyGiga-Setup.exe with real embedded MGPKV1 payload & installer UI...' -ForegroundColor Cyan
    $cleanOk = $false
    for ($attempt = 1; $attempt -le 5; $attempt++) {
        & cargo clean -p mygigainstaller --manifest-path $installerManifest --target-dir $installerTargetDir --release
        if ($LASTEXITCODE -eq 0) {
            $cleanOk = $true
            break
        }
        Start-Sleep -Milliseconds 700
    }
    if (-not $cleanOk) {
        throw 'cargo clean -p mygigainstaller failed after retries.'
    }

    & cargo build --release --manifest-path $installerManifest --target-dir $installerTargetDir --bin MyGiga-Setup
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    if (-not (Test-Path -LiteralPath $builtSetupExe -PathType Leaf) -or ((Get-Item -LiteralPath $builtSetupExe).Length -le 0)) {
        throw "Final compiled installer executable missing or empty: $builtSetupExe"
    }

    $rawDesktopExe = Join-Path $desktopBundleDir 'MyGiga.exe'
    $expectedMgpkSha = (Get-FileHash -LiteralPath $desktopMgpk -Algorithm SHA256).Hash.ToLowerInvariant()
    $expectedDesktopExeSha = (Get-FileHash -LiteralPath $rawDesktopExe -Algorithm SHA256).Hash.ToLowerInvariant()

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
        if ($payloadReport.payload_format -ne 'mgpk_v1') {
            throw "Refusing release staging: unexpected payload_format '$($payloadReport.payload_format)' (expected mgpk_v1)."
        }
        if ($payloadReport.payload_sha256.ToLowerInvariant() -ne $expectedMgpkSha) {
            throw "Embedded payload SHA-256 ($($payloadReport.payload_sha256)) does not match MyGiga_bundle.mgpk ($expectedMgpkSha)."
        }
        if (-not $payloadReport.desktop_exe_sha256 -or ($payloadReport.desktop_exe_sha256.ToLowerInvariant() -ne $expectedDesktopExeSha)) {
            throw "Embedded desktop_exe_sha256 ($($payloadReport.desktop_exe_sha256)) does not match raw MyGiga.exe ($expectedDesktopExeSha)."
        }
    } finally {
        if (Test-Path -LiteralPath $verifyTmp) {
            Remove-Item -LiteralPath $verifyTmp -Force -ErrorAction SilentlyContinue
        }
    }

    Write-Host "==> Staging deliverables into $distDir..." -ForegroundColor Cyan
    New-Item -ItemType Directory -Path $distDir -Force | Out-Null
    $staleItems = @(
        'MyGiga.exe',
        'MyGiga.exe.minisig',
        'MyGiga.exe.sig',
        'MyGiga-Setup.exe',
        'MyGiga-Setup.exe.minisig',
        'MyGiga-Setup.exe.sig',
        'SHA256SUMS',
        'flutter_windows.dll',
        'mygigadesktop.dll',
        'data'
    )
    foreach ($item in $staleItems) {
        $p = Join-Path $distDir $item
        if (Test-Path -LiteralPath $p) {
            Remove-Item -LiteralPath $p -Recurse -Force
        }
    }
    Assert-CleanStagingDirectory $distDir

    Copy-Item -LiteralPath (Join-Path $desktopBundleDir 'flutter_windows.dll') -Destination (Join-Path $distDir 'flutter_windows.dll') -Force
    Copy-Item -LiteralPath (Join-Path $desktopBundleDir 'mygigadesktop.dll') -Destination (Join-Path $distDir 'mygigadesktop.dll') -Force
    Copy-Item -LiteralPath (Join-Path $desktopBundleDir 'data') -Destination (Join-Path $distDir 'data') -Recurse -Force

    $companionTmp = Join-Path ([System.IO.Path]::GetTempPath()) "mygiga_companion_$([guid]::NewGuid().ToString('N'))"
    try {
        New-Item -ItemType Directory -Path $companionTmp -Force | Out-Null
        Copy-Item -LiteralPath (Join-Path $desktopBundleDir 'flutter_windows.dll') -Destination (Join-Path $companionTmp 'flutter_windows.dll') -Force
        Copy-Item -LiteralPath (Join-Path $desktopBundleDir 'mygigadesktop.dll') -Destination (Join-Path $companionTmp 'mygigadesktop.dll') -Force
        Copy-Item -LiteralPath (Join-Path $desktopBundleDir 'data') -Destination (Join-Path $companionTmp 'data') -Recurse -Force

        & $builtSetupExe --pack-tail $rawDesktopExe $companionTmp (Join-Path $distDir 'MyGiga.exe') | Out-Host
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } finally {
        if (Test-Path -LiteralPath $companionTmp) {
            Remove-Item -LiteralPath $companionTmp -Recurse -Force -ErrorAction SilentlyContinue
        }
    }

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
