# ==============================================================================
# MyGiga — Release Integrity, Payload, Zero-Secret & Minisign Verification Audit
#
# Verifies:
#   1. Zero secret key, certificate, or `.pub` files in `dist/`
#   2. Required Flutter + Rust runtime companions (`flutter_windows.dll`,
#      `mygigadesktop.dll`, `data/app.so`) and `MGPKTAIL` overlay on `dist/MyGiga.exe`
#   3. `MyGiga-Setup.exe` embedded `mgpk_v1` payload integrity (`--verify-payload`)
#      and parity with `MyGiga_bundle.mgpk` & raw `MyGiga.exe` PE prefix
#   4. `SHA256SUMS` digest matching across staged `dist/` artifacts
#   5. Detached `.minisig` cryptographic signatures against the built-in trust anchor
# ==============================================================================
param(
    [string]$DistDir = '',
    [switch]$RequireSignatures
)

$ErrorActionPreference = 'Stop'

$repoRoot = [System.IO.Path]::GetFullPath((Get-Item -LiteralPath $PSScriptRoot).Parent.Parent.FullName)
$resolvedDist = if ($DistDir) { [System.IO.Path]::GetFullPath($DistDir) } else { Join-Path $repoRoot 'dist' }

if (-not (Test-Path -LiteralPath $resolvedDist -PathType Container)) {
    throw "Release directory missing: $resolvedDist"
}

$secretMatches = Get-ChildItem -LiteralPath $resolvedDist -Recurse -File | Where-Object {
    $_.Name -match '(?i)\.(key|sec|pfx|p12|jks|keystore|pem|pub)$' -or $_.Name -match '^\.env(\.|$)'
}
if ($secretMatches) {
    throw "Forbidden key material detected in dist/: $($secretMatches.FullName -join ', ')"
}

$appExe = Join-Path $resolvedDist 'MyGiga.exe'
$setupExe = Join-Path $resolvedDist 'MyGiga-Setup.exe'
$flutterDll = Join-Path $resolvedDist 'flutter_windows.dll'
$desktopDll = Join-Path $resolvedDist 'mygigadesktop.dll'
$appSo = Join-Path $resolvedDist 'data\app.so'

foreach ($required in @($appExe, $setupExe, $flutterDll, $desktopDll, $appSo)) {
    if (-not (Test-Path -LiteralPath $required -PathType Leaf) -or ((Get-Item -LiteralPath $required).Length -le 0)) {
        throw "Required release artifact missing or empty: $required"
    }
}

$exeBytes = [System.IO.File]::ReadAllBytes($appExe)
if ($exeBytes.Length -lt 24) {
    throw "dist/MyGiga.exe is unexpectedly small ($($exeBytes.Length) bytes)."
}
$tailMagic = [System.Text.Encoding]::ASCII.GetString($exeBytes, $exeBytes.Length - 8, 8)
if ($tailMagic -ne 'MGPKTAIL') {
    throw "dist/MyGiga.exe is missing trailing MGPKTAIL companion footer (got '$tailMagic')."
}
$lenOffset = $exeBytes.Length - 16
$companionLen = [System.BitConverter]::ToUInt64($exeBytes, $lenOffset)
if ($companionLen -eq 0 -or $companionLen -gt [uint64]$lenOffset) {
    throw "dist/MyGiga.exe has invalid MGPKTAIL companion length: $companionLen"
}
$peLen = [int]($lenOffset - [int]$companionLen)
$companionMagic = [System.Text.Encoding]::ASCII.GetString($exeBytes, $peLen, 8)
if ($companionMagic -ne "MGPKV1`0`0") {
    throw 'dist/MyGiga.exe MGPKTAIL companion payload does not begin with MGPKV1 magic.'
}

$sha256Hasher = [System.Security.Cryptography.SHA256]::Create()
try {
    $rawPeHashBytes = $sha256Hasher.ComputeHash($exeBytes, 0, $peLen)
    $rawPeSha = ([System.BitConverter]::ToString($rawPeHashBytes) -replace '-', '').ToLowerInvariant()
} finally {
    $sha256Hasher.Dispose()
}

$tmpJson = Join-Path ([System.IO.Path]::GetTempPath()) "mygiga_verify_$([guid]::NewGuid().ToString('N')).json"
try {
    & $setupExe --verify-payload --out $tmpJson | Out-Null
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $tmpJson -PathType Leaf)) {
        throw 'MyGiga-Setup.exe --verify-payload failed.'
    }
    $report = Get-Content -LiteralPath $tmpJson -Raw -Encoding UTF8 | ConvertFrom-Json
    if (-not $report.payload_real) {
        throw 'MyGiga-Setup.exe contains a placeholder payload (payload_real = false).'
    }
    if ($report.payload_format -ne 'mgpk_v1') {
        throw "Unexpected embedded payload_format '$($report.payload_format)' (expected mgpk_v1)."
    }
    if (-not $report.desktop_exe_sha256) {
        throw 'MyGiga-Setup.exe --verify-payload omitted desktop_exe_sha256.'
    }
    if ($report.desktop_exe_sha256.ToLowerInvariant() -ne $rawPeSha) {
        throw "Embedded desktop_exe_sha256 ($($report.desktop_exe_sha256)) does not match stripped dist/MyGiga.exe PE ($rawPeSha)."
    }

    $bundleMgpk = Join-Path $repoRoot 'target\release\MyGiga_bundle.mgpk'
    if (Test-Path -LiteralPath $bundleMgpk -PathType Leaf) {
        $bundleSha = (Get-FileHash -LiteralPath $bundleMgpk -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($report.payload_sha256.ToLowerInvariant() -ne $bundleSha) {
            throw "Payload SHA-256 mismatch: Setup embeds $($report.payload_sha256), target/release/MyGiga_bundle.mgpk is $bundleSha."
        }
    }

    $rawBuiltExe = Join-Path $repoRoot 'target\release\mygiga_desktop_bundle\MyGiga.exe'
    if (Test-Path -LiteralPath $rawBuiltExe -PathType Leaf) {
        $rawBuiltSha = (Get-FileHash -LiteralPath $rawBuiltExe -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($rawBuiltSha -ne $rawPeSha) {
            throw "Raw MyGiga.exe ($rawBuiltSha) does not match stripped dist/MyGiga.exe PE ($rawPeSha)."
        }
    }

    Write-Host "==> Verified MGPKV1 payload ($($report.payload_size_bytes) bytes) & MGPKTAIL overlay (desktop PE SHA-256: $rawPeSha)" -ForegroundColor Green
} finally {
    if (Test-Path -LiteralPath $tmpJson) {
        Remove-Item -LiteralPath $tmpJson -Force -ErrorAction SilentlyContinue
    }
}

$sumsPath = Join-Path $resolvedDist 'SHA256SUMS'
if (Test-Path -LiteralPath $sumsPath -PathType Leaf) {
    foreach ($line in Get-Content -LiteralPath $sumsPath -Encoding UTF8) {
        $trimmed = $line.Trim()
        if (-not $trimmed) { continue }
        if ($trimmed -notmatch '^([0-9a-f]{64})\s{2}(.+)$') {
            throw "Malformed line in SHA256SUMS: $trimmed"
        }
        $expectedHash = $Matches[1]
        $relFile = $Matches[2]
        $target = Join-Path $resolvedDist $relFile
        if (-not (Test-Path -LiteralPath $target -PathType Leaf)) {
            throw "File listed in SHA256SUMS is missing: $target"
        }
        $actualHash = (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actualHash -ne $expectedHash) {
            throw "SHA-256 mismatch for ${relFile}: expected $expectedHash, got $actualHash"
        }
    }
    Write-Host '==> Verified SHA256SUMS digests.' -ForegroundColor Green
}

foreach ($exe in @($appExe, $setupExe)) {
    $sigPath = "$exe.minisig"
    $leaf = [System.IO.Path]::GetFileName($exe)
    if (Test-Path -LiteralPath $sigPath -PathType Leaf) {
        & $setupExe --verify-minisig $exe | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "Minisign signature verification failed for $leaf"
        }
        Write-Host "==> Verified Minisign Ed25519 signature for $leaf." -ForegroundColor Green
    } elseif ($RequireSignatures) {
        throw "Missing required detached Minisign signature: $sigPath"
    } else {
        Write-Host "==> Detached signature not yet generated for $leaf (run tools/desktop/sign_release.ps1)." -ForegroundColor Yellow
    }
}

Write-Host '==> MyGiga release verification passed.' -ForegroundColor Green
