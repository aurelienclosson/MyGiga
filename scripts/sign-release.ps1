# Thin compatibility alias forwarding to scripts/sign_release.ps1 (mirrors dist/sign-release.ps1 CLI).
param(
    [string]$DistDir = '',
    [string]$ServerUrl = 'https://vault.seaow.com',
    [string]$ItemName = 'Seaow Music Signing Keys',
    [string]$KeyField = 'minisign_key',
    [string]$PassphraseField = 'passphrase',
    [string]$PublicKeyPath = '',
    [string]$OutOfTreeKeyPath = '',
    [string]$Version = '2.0.0',
    [switch]$AutoInstallBwCli
)

$ErrorActionPreference = 'Stop'
$targetScript = Join-Path $PSScriptRoot 'sign_release.ps1'
& $targetScript @PSBoundParameters
exit $LASTEXITCODE
