# ==============================================================================
# MyGiga — Release Integrity, Payload, Zero-Secret & Minisign Verification Audit
#
# Verifies:
#   1. Zero secret key, certificate, or `.pub` files in `dist/`
#   2. `MyGiga-Setup.exe` embedded payload integrity (`--verify-payload`)
#   3. `SHA256SUMS` digest matching across staged `dist/` artifacts
#   4. Detached `.minisig` cryptographic signatures against the built-in trust anchor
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
foreach ($exe in @($appExe, $setupExe)) {
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf) -or ((Get-Item -LiteralPath $exe).Length -le 0)) {
        throw "Required release binary missing or empty: $exe"
    }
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
    $appSha = (Get-FileHash -LiteralPath $appExe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($report.payload_sha256.ToLowerInvariant() -ne $appSha) {
        throw "Payload SHA-256 mismatch: Setup embeds $($report.payload_sha256), dist/MyGiga.exe is $appSha."
    }
    Write-Host "==> Verified embedded payload: $($report.payload_size_bytes) bytes (SHA-256: $appSha)" -ForegroundColor Green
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
