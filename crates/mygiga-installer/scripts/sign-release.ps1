# ==============================================================================
# MyGiga — Zero-Trust Out-of-Tree Bitwarden CLI (bw) + Minisign Release Signer
#
# Replicates the zero-secret out-of-tree signing posture of
# https://github.com/aurelienclosson/Music.git:
#   - Official public trust anchor: minisign.pub (Key ID 481DFBE96ADEDA3F,
#     RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d)
#   - Default self-hosted Bitwarden server: https://vault.seaow.com
#   - Auto-discovers Bitwarden CLI (`bw.exe` / `bw.cmd`) across Registry PATH
#     (Machine + User), WinGet Links/Packages (Machine + User scopes), npm,
#     pnpm, Scoop, Chocolatey, and Program Files (preferring .exe/.cmd over
#     .ps1 shims to avoid PowerShell ExecutionPolicy blocks)
#   - Automatically configures `bw config server $ServerUrl` and prompts
#     interactive `bw login --raw` / `bw unlock --raw` strictly in memory so
#     a single invocation signs & verifies the entire release
#   - NEVER prints, logs, echoes, or writes BW_SESSION, secret keys, or
#     passphrases to disk or process command lines
#   - Pipes key material via stdin into MyGiga-Setup.exe --sign-minisig
#     (with optional external minisign CLI fallback for out-of-tree key files),
#     cryptographically verifies every .minisig against minisign.pub, and writes
#     UTF-8 (no BOM) SHA256SUMS
# ==============================================================================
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

# Resolve repository root whether invoked from dist/, scripts/, or crates/mygiga-installer/scripts/
$scriptParent = (Get-Item -LiteralPath $PSScriptRoot).FullName
if (Test-Path -LiteralPath (Join-Path $scriptParent 'MyGiga-Setup.exe') -PathType Leaf) {
    $repoRoot = [System.IO.Path]::GetFullPath((Get-Item -LiteralPath $scriptParent).Parent.FullName)
    $resolvedDist = if ($DistDir) { [System.IO.Path]::GetFullPath($DistDir) } else { $scriptParent }
} else {
    $probe = Get-Item -LiteralPath $scriptParent
    $foundRoot = $null
    for ($depth = 0; $depth -lt 4 -and $null -ne $probe; $depth++) {
        if ((Test-Path -LiteralPath (Join-Path $probe.FullName 'minisign.pub') -PathType Leaf) -or
            (Test-Path -LiteralPath (Join-Path $probe.FullName 'crates') -PathType Container)) {
            $foundRoot = $probe.FullName
            break
        }
        $probe = $probe.Parent
    }
    $repoRoot = if ($foundRoot) {
        [System.IO.Path]::GetFullPath($foundRoot)
    } else {
        [System.IO.Path]::GetFullPath((Get-Item -LiteralPath $scriptParent).Parent.FullName)
    }
    $resolvedDist = if ($DistDir) { [System.IO.Path]::GetFullPath($DistDir) } else { Join-Path $repoRoot 'dist' }
}

if (-not (Test-Path -LiteralPath $resolvedDist -PathType Container)) {
    throw "Release directory not found: $resolvedDist. Run scripts/build_release.ps1 first."
}

$appExe = Join-Path $resolvedDist 'MyGiga.exe'
$setupExe = Join-Path $resolvedDist 'MyGiga-Setup.exe'
foreach ($artifact in @($appExe, $setupExe)) {
    if (-not (Test-Path -LiteralPath $artifact -PathType Leaf) -or ((Get-Item -LiteralPath $artifact).Length -le 0)) {
        throw "Required release executable missing or empty: $artifact"
    }
}

$defaultPubKeyContent = @(
    'untrusted comment: minisign public key: 481DFBE96ADEDA3F',
    'RWQ/2t5q6fsdSPNaaDUO+hdLt9GqzAJ0o+IBqDOPJ3rOyfEImkKcZy4d'
) -join "`n"

$resolvedPubSource = if ($PublicKeyPath) {
    [System.IO.Path]::GetFullPath($PublicKeyPath)
} elseif (Test-Path -LiteralPath (Join-Path $repoRoot 'minisign.pub') -PathType Leaf) {
    Join-Path $repoRoot 'minisign.pub'
} else {
    ''
}

function Refresh-ProcessPathFromRegistry {
    $machinePath = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $combined = @($machinePath, $userPath, $env:Path) | Where-Object { -not [string]::IsNullOrWhiteSpace($_) }
    $env:Path = ($combined -join ';')
}

function Test-IsElevatedProcess {
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal = New-Object Security.Principal.WindowsPrincipal($identity)
    return $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Test-IsInteractiveConsole {
    try {
        $null = [Console]::WindowWidth
        return ([Environment]::UserInteractive -and -not [Console]::IsInputRedirected)
    } catch {
        return $false
    }
}

function Resolve-BitwardenCli {
    Refresh-ProcessPathFromRegistry

    # Prefer bw.exe / bw.cmd over bw.ps1 so Restricted ExecutionPolicy never blocks npm shims
    foreach ($cmdName in @('bw.exe', 'bw.cmd')) {
        $cmd = Get-Command $cmdName -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($cmd -and $cmd.Source -and (Test-Path -LiteralPath $cmd.Source -PathType Leaf)) {
            return $cmd.Source
        }
    }

    $directCandidates = @(
        'C:\Program Files\WinGet\Links\bw.exe',
        (Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Links\bw.exe'),
        (Join-Path $env:APPDATA 'npm\bw.cmd'),
        'C:\Program Files\nodejs\bw.cmd',
        (Join-Path $env:LOCALAPPDATA 'pnpm\bw.cmd'),
        (Join-Path $env:USERPROFILE 'scoop\shims\bw.exe'),
        'C:\ProgramData\chocolatey\bin\bw.exe',
        (Join-Path $env:LOCALAPPDATA 'Programs\Bitwarden CLI\bw.exe'),
        'C:\Program Files\Bitwarden CLI\bw.exe',
        'C:\Program Files (x86)\Bitwarden CLI\bw.exe'
    )
    foreach ($candidate in $directCandidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return $candidate
        }
    }

    foreach ($wingetPkgRoot in @(
        'C:\Program Files\WinGet\Packages',
        (Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Packages')
    )) {
        if (Test-Path -LiteralPath $wingetPkgRoot -PathType Container) {
            $wingetHit = Get-ChildItem -LiteralPath $wingetPkgRoot -Filter 'Bitwarden.CLI*' -Directory -ErrorAction SilentlyContinue |
                ForEach-Object { Get-ChildItem -LiteralPath $_.FullName -Filter 'bw.exe' -Recurse -File -ErrorAction SilentlyContinue } |
                Select-Object -First 1
            if ($wingetHit) {
                return $wingetHit.FullName
            }
        }
    }

    $scoopAppsRoot = Join-Path $env:USERPROFILE 'scoop\apps\bitwarden-cli'
    if (Test-Path -LiteralPath $scoopAppsRoot -PathType Container) {
        $scoopHit = Get-ChildItem -LiteralPath $scoopAppsRoot -Filter 'bw.exe' -Recurse -File -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if ($scoopHit) {
            return $scoopHit.FullName
        }
    }

    return $null
}

function Resolve-AmbientBwSession {
    foreach ($scope in @('Process', 'User', 'Machine')) {
        $val = [Environment]::GetEnvironmentVariable('BW_SESSION', $scope)
        if (-not [string]::IsNullOrWhiteSpace($val)) {
            return $val.Trim()
        }
    }
    if (Test-Path -LiteralPath 'HKCU:\Volatile Environment') {
        $vol = Get-ItemProperty -LiteralPath 'HKCU:\Volatile Environment' -Name 'BW_SESSION' -ErrorAction SilentlyContinue
        if ($vol -and -not [string]::IsNullOrWhiteSpace($vol.BW_SESSION)) {
            return ([string]$vol.BW_SESSION).Trim()
        }
    }
    return $null
}

function Assert-OutOfTreeKeyPath([string]$CandidatePath) {
    if (-not (Test-Path -LiteralPath $CandidatePath -PathType Leaf)) {
        throw "Minisign secret key file not found: $CandidatePath"
    }
    $fullKey = [System.IO.Path]::GetFullPath((Get-Item -LiteralPath $CandidatePath).FullName)
    $rootWithSep = $repoRoot.TrimEnd('\', '/') + [System.IO.Path]::DirectorySeparatorChar
    if ($fullKey.Equals($repoRoot, [System.StringComparison]::OrdinalIgnoreCase) -or
        $fullKey.StartsWith($rootWithSep, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing in-repository signing key: $fullKey"
    }
    return $fullKey
}

function Extract-BwCustomField([object]$BwItem, [string[]]$CandidateNames) {
    if ($null -eq $BwItem -or $null -eq $BwItem.fields) {
        return $null
    }
    foreach ($wanted in $CandidateNames) {
        if ([string]::IsNullOrWhiteSpace($wanted)) { continue }
        foreach ($field in $BwItem.fields) {
            if ($field.name -and $field.name.Equals($wanted, [System.StringComparison]::OrdinalIgnoreCase) -and
                -not [string]::IsNullOrWhiteSpace($field.value)) {
                return [string]$field.value
            }
        }
    }
    return $null
}

function Extract-MinisignSecretFromText([string]$RawText) {
    if ([string]::IsNullOrWhiteSpace($RawText)) {
        return $null
    }
    $trimmed = $RawText.Trim().TrimStart([char]0xFEFF)
    if ([string]::IsNullOrWhiteSpace($trimmed)) {
        return $null
    }

    # 1. Standard 2-line Minisign secret key box ("untrusted comment:...\nRW..."), even inside multi-line Notes
    $lines = @($trimmed -split "\r?\n" | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match '^untrusted comment:' -and ($i + 1) -lt $lines.Count -and $lines[$i + 1] -match '^RW[A-Za-z0-9+/=]{70,}$') {
            return ($lines[$i] + "`n" + $lines[$i + 1])
        }
    }

    # 2. Single-line raw Base64 Minisign secret key (158 bytes -> 212 chars starting with RW; public keys are 56 chars)
    foreach ($ln in $lines) {
        if ($ln -match '^RW[A-Za-z0-9+/=]{70,}$') {
            return $ln
        }
    }

    # 3. Base64-wrapped 2-line Minisign box (e.g. TAURI_SIGNING_PRIVATE_KEY / SEAOW_MINISIGN_KEY)
    $compact = ($trimmed -replace '\s+', '')
    if ($compact.Length -ge 96 -and $compact -match '^[A-Za-z0-9+/=]+$') {
        try {
            $decodedBytes = [Convert]::FromBase64String($compact)
            $decodedUtf8 = [System.Text.Encoding]::UTF8.GetString($decodedBytes)
            if ($decodedUtf8 -match 'untrusted comment:' -or $decodedUtf8 -match '(?m)^RW[A-Za-z0-9+/=]{70,}\r?$') {
                return $compact
            }
        } catch {
            # Not Base64-wrapped UTF-8 Minisign secret key
        }
    }

    return $null
}

function Read-EphemeralSecurePrompt([string]$PromptText) {
    $sec = Read-Host -Prompt $PromptText -AsSecureString
    if ($null -eq $sec -or $sec.Length -le 0) {
        return ''
    }
    $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec)
    try {
        return [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
    } finally {
        if ($bstr -ne [IntPtr]::Zero) {
            [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
        }
    }
}

function Parse-DotEnvPassphrase([string]$EnvContent, [string[]]$WantedVars) {
    if ([string]::IsNullOrWhiteSpace($EnvContent)) {
        return $null
    }
    $pairs = @{}
    foreach ($rawLine in ($EnvContent -split "\r?\n")) {
        $line = $rawLine.Trim()
        if ([string]::IsNullOrWhiteSpace($line) -or $line.StartsWith('#')) { continue }
        $eqIdx = $line.IndexOf('=')
        if ($eqIdx -le 0) { continue }
        $k = ($line.Substring(0, $eqIdx) -replace '^export\s+', '').Trim()
        $v = $line.Substring($eqIdx + 1).Trim()
        if ($v.Length -ge 2 -and (($v.StartsWith('"') -and $v.EndsWith('"')) -or ($v.StartsWith("'") -and $v.EndsWith("'")))) {
            $v = $v.Substring(1, $v.Length - 2)
        }
        if ($k -and -not [string]::IsNullOrEmpty($v)) {
            $pairs[$k] = $v
        }
    }
    foreach ($wanted in $WantedVars) {
        foreach ($existingKey in $pairs.Keys) {
            if ($existingKey.Equals($wanted, [System.StringComparison]::OrdinalIgnoreCase)) {
                return [string]$pairs[$existingKey]
            }
        }
    }
    return $null
}

function Extract-MinisignBundleFromTgzInMemory([string]$BwExePath, [string]$ItemId, [string]$AttachmentId) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $BwExePath
    $psi.Arguments = "get attachment $AttachmentId --itemid $ItemId --raw"
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true

    $proc = [System.Diagnostics.Process]::Start($psi)
    $gzMem = New-Object System.IO.MemoryStream
    $tarMem = New-Object System.IO.MemoryStream
    $tarBytes = $null
    try {
        $proc.StandardOutput.BaseStream.CopyTo($gzMem)
        $proc.WaitForExit()
        if ($proc.ExitCode -ne 0 -or $gzMem.Length -le 0) {
            return $null
        }
        $null = $gzMem.Seek(0, [System.IO.SeekOrigin]::Begin)
        $gz = New-Object System.IO.Compression.GZipStream($gzMem, [System.IO.Compression.CompressionMode]::Decompress, $true)
        try {
            $gz.CopyTo($tarMem)
        } finally {
            $gz.Dispose()
        }

        $tarBytes = $tarMem.ToArray()
        $primaryKey = $null
        $fallbackKey = $null
        $primaryPass = $null
        $fallbackPass = $null
        $wantedEnvVars = @(
            'TAURI_SIGNING_PRIVATE_KEY_PASSWORD',
            'MYGIGA_MINISIGN_PASSWORD',
            'SEAOW_MINISIGN_PASSWORD',
            'MINISIGN_PASSWORD',
            'SIGNING_PASSWORD',
            'PASSPHRASE',
            'PASSWORD'
        )

        $offset = 0
        while (($offset + 512) -le $tarBytes.Length) {
            $allZero = $true
            for ($k = 0; $k -lt 512; $k++) {
                if ($tarBytes[$offset + $k] -ne 0) { $allZero = $false; break }
            }
            if ($allZero) { break }

            $nameLen = 0
            while ($nameLen -lt 100 -and $tarBytes[$offset + $nameLen] -ne 0) { $nameLen++ }
            $entryName = [System.Text.Encoding]::UTF8.GetString($tarBytes, $offset, $nameLen)

            $prefixLen = 0
            while ($prefixLen -lt 155 -and $tarBytes[$offset + 345 + $prefixLen] -ne 0) { $prefixLen++ }
            if ($prefixLen -gt 0) {
                $prefix = [System.Text.Encoding]::UTF8.GetString($tarBytes, $offset + 345, $prefixLen)
                $entryName = "$prefix/$entryName"
            }

            $sizeStr = ([System.Text.Encoding]::ASCII.GetString($tarBytes, $offset + 124, 12)).Trim([char]0, ' ')
            $entrySize = if ($sizeStr) { [Convert]::ToInt64($sizeStr, 8) } else { 0 }
            $typeFlag = [char]$tarBytes[$offset + 156]
            $dataStart = $offset + 512

            if (($typeFlag -eq '0' -or $typeFlag -eq [char]0) -and $entrySize -gt 0 -and
                ($dataStart + $entrySize) -le $tarBytes.Length -and $entrySize -lt 65536) {
                $isAndroidPath = ($entryName -match '(?i)(^|/|\\)android')
                if ($entryName -match '(?i)\.(key|sec|minisign)$') {
                    $entryTxt = [System.Text.Encoding]::UTF8.GetString($tarBytes, $dataStart, [int]$entrySize)
                    $candidateKey = Extract-MinisignSecretFromText $entryTxt
                    $entryTxt = $null
                    if (-not [string]::IsNullOrWhiteSpace($candidateKey)) {
                        if (-not $isAndroidPath -and [string]::IsNullOrWhiteSpace($primaryKey)) {
                            $primaryKey = $candidateKey
                        } elseif ([string]::IsNullOrWhiteSpace($fallbackKey)) {
                            $fallbackKey = $candidateKey
                        }
                    }
                } elseif ($entryName -match '(?i)\.env$') {
                    $envTxt = [System.Text.Encoding]::UTF8.GetString($tarBytes, $dataStart, [int]$entrySize)
                    $candidatePass = Parse-DotEnvPassphrase $envTxt $wantedEnvVars
                    $envTxt = $null
                    if (-not [string]::IsNullOrEmpty($candidatePass)) {
                        if (-not $isAndroidPath -and [string]::IsNullOrEmpty($primaryPass)) {
                            $primaryPass = $candidatePass
                        } elseif ([string]::IsNullOrEmpty($fallbackPass)) {
                            $fallbackPass = $candidatePass
                        }
                    }
                }
            }

            $blocks = [int][Math]::Ceiling([double]$entrySize / 512.0)
            $offset = $dataStart + ($blocks * 512)
        }

        $chosenKey = if (-not [string]::IsNullOrWhiteSpace($primaryKey)) { $primaryKey } else { $fallbackKey }
        $chosenPass = if (-not [string]::IsNullOrEmpty($primaryPass)) { $primaryPass } else { $fallbackPass }
        if ([string]::IsNullOrWhiteSpace($chosenKey)) {
            return $null
        }
        return [pscustomobject]@{
            SecretKey  = $chosenKey
            Passphrase = $chosenPass
        }
    } finally {
        if ($null -ne $tarBytes -and $tarBytes.Length -gt 0) {
            [Array]::Clear($tarBytes, 0, $tarBytes.Length)
        }
        if ($gzMem.Length -gt 0) {
            $b1 = $gzMem.GetBuffer()
            [Array]::Clear($b1, 0, $b1.Length)
        }
        if ($tarMem.Length -gt 0) {
            $b2 = $tarMem.GetBuffer()
            [Array]::Clear($b2, 0, $b2.Length)
        }
        $gzMem.Dispose()
        $tarMem.Dispose()
    }
}

$bwSession = $null
$secretKeyText = $null
$passphraseText = $null
$pubKeyText = $null
$validatedExternalKeyFile = $null
$previousPassEnv = $env:MYGIGA_EPHEMERAL_PASSPHRASE
$previousBwSessionEnv = $env:BW_SESSION

try {
    $candidateKeyFile = if ($OutOfTreeKeyPath) {
        $OutOfTreeKeyPath.Trim()
    } elseif ($env:MYGIGA_MINISIGN_KEY) {
        $env:MYGIGA_MINISIGN_KEY.Trim()
    } elseif ($env:SEAOW_MINISIGN_KEY) {
        $env:SEAOW_MINISIGN_KEY.Trim()
    } else {
        ''
    }

    if ($candidateKeyFile) {
        $validatedExternalKeyFile = Assert-OutOfTreeKeyPath $candidateKeyFile
        $secretKeyText = [System.IO.File]::ReadAllText($validatedExternalKeyFile, [System.Text.Encoding]::UTF8)
        if ($env:MYGIGA_MINISIGN_PASSWORD) {
            $passphraseText = $env:MYGIGA_MINISIGN_PASSWORD
        } elseif ($env:SEAOW_MINISIGN_PASSWORD) {
            $passphraseText = $env:SEAOW_MINISIGN_PASSWORD
        } elseif ($env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
            $passphraseText = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
        }
        Write-Host '==> Using verified out-of-tree Minisign secret key (in-memory load)...' -ForegroundColor Cyan
    } else {
        $bwExe = Resolve-BitwardenCli
        if (-not $bwExe -and $AutoInstallBwCli) {
            $wingetCmd = Get-Command 'winget.exe' -ErrorAction SilentlyContinue
            if ($wingetCmd) {
                Write-Host '==> Installing official Bitwarden CLI (Bitwarden.CLI) via WinGet...' -ForegroundColor Cyan
                $wgArgs = @('install', '--exact', '--id', 'Bitwarden.CLI', '--accept-package-agreements', '--accept-source-agreements')
                if (Test-IsElevatedProcess) {
                    $wgArgs += @('--scope', 'machine')
                }
                & $wingetCmd.Source @wgArgs
                $bwExe = Resolve-BitwardenCli
            }
        }
        if (-not $bwExe) {
            $desktopNote = if (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'Programs\Bitwarden\Bitwarden.exe')) {
                ' (Note: Bitwarden Desktop GUI is installed, which does not bundle bw.exe; install the CLI via `winget install -e --id Bitwarden.CLI` or re-run with `-AutoInstallBwCli`).'
            } else {
                " (Install via 'winget install -e --id Bitwarden.CLI' or pass -AutoInstallBwCli)."
            }
            throw "Bitwarden CLI ('bw.exe' / 'bw.cmd') was not found in Registry PATH or standard install locations.$desktopNote"
        }

        $desiredServer = if ([string]::IsNullOrWhiteSpace($ServerUrl)) {
            'https://vault.seaow.com'
        } else {
            $ServerUrl.Trim().TrimEnd('/')
        }

        $ambientSession = Resolve-AmbientBwSession
        if (-not [string]::IsNullOrWhiteSpace($ambientSession)) {
            $env:BW_SESSION = $ambientSession
        }
        $statusRaw = & $bwExe status 2>$null
        if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($statusRaw)) {
            Remove-Item Env:BW_SESSION -ErrorAction SilentlyContinue
            $statusRaw = & $bwExe status 2>$null
        }
        if ([string]::IsNullOrWhiteSpace($statusRaw)) {
            throw "Unable to query Bitwarden CLI status via: $bwExe"
        }

        $statusObj = $statusRaw | ConvertFrom-Json
        if ($statusObj.status -eq 'unauthenticated') {
            $currentServer = if ($statusObj.serverUrl) { ([string]$statusObj.serverUrl).Trim().TrimEnd('/') } else { '' }
            if (-not $currentServer.Equals($desiredServer, [System.StringComparison]::OrdinalIgnoreCase)) {
                Write-Host "==> Configuring Bitwarden CLI server URL to $desiredServer..." -ForegroundColor Cyan
                & $bwExe config server $desiredServer | Out-Null
                if ($LASTEXITCODE -ne 0) {
                    throw "Failed to configure Bitwarden CLI server URL to $desiredServer"
                }
            }

            if (Test-IsInteractiveConsole) {
                Write-Host "==> Bitwarden CLI is unauthenticated on $desiredServer. Prompting interactive `bw login --raw` (session stays strictly in memory)..." -ForegroundColor Cyan
                $loginToken = (& $bwExe login --raw)
                if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($loginToken)) {
                    throw "Bitwarden login on $desiredServer was cancelled or failed."
                }
                $bwSession = ($loginToken | Select-Object -Last 1).ToString().Trim()
                $loginToken = $null
                $env:BW_SESSION = $bwSession
                $postLoginRaw = & $bwExe status 2>$null
                if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($postLoginRaw)) {
                    $statusObj = $postLoginRaw | ConvertFrom-Json
                }
            } else {
                throw "Bitwarden CLI ($bwExe) is unauthenticated on $desiredServer. Run '& `"$bwExe`" login' in an interactive terminal first."
            }
        }

        if (-not [string]::IsNullOrWhiteSpace($bwSession) -and $statusObj.status -eq 'unlocked') {
            $env:BW_SESSION = $bwSession
        } elseif ($statusObj.status -eq 'unlocked' -and -not [string]::IsNullOrWhiteSpace($ambientSession)) {
            $bwSession = $ambientSession
            $env:BW_SESSION = $bwSession
        } elseif ($statusObj.status -eq 'unlocked') {
            $bwSession = ''
        } elseif (Test-IsInteractiveConsole) {
            Write-Host '==> Bitwarden vault is locked. Prompting interactive `bw unlock --raw` (session stays strictly in memory)...' -ForegroundColor Cyan
            $unlockToken = (& $bwExe unlock --raw)
            if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($unlockToken)) {
                throw 'Bitwarden vault unlock cancelled or failed.'
            }
            $bwSession = ($unlockToken | Select-Object -Last 1).ToString().Trim()
            $unlockToken = $null
            $env:BW_SESSION = $bwSession
        } else {
            throw "Bitwarden vault on $desiredServer is locked and console input is non-interactive. Run:`n  `$env:BW_SESSION = (& `"$bwExe`" unlock --raw); powershell -ExecutionPolicy Bypass -File .\dist\sign-release.ps1"
        }

        $null = & $bwExe sync 2>$null

        $explicitItemBound = $PSBoundParameters.ContainsKey('ItemName') -and -not [string]::IsNullOrWhiteSpace($ItemName)
        $envItemOverride = if (-not [string]::IsNullOrWhiteSpace($env:MYGIGA_BW_MINISIGN_ITEM)) {
            $env:MYGIGA_BW_MINISIGN_ITEM.Trim()
        } else {
            ''
        }
        $lookupQuery = if ($explicitItemBound) {
            $ItemName.Trim()
        } elseif ($envItemOverride) {
            $envItemOverride
        } elseif (-not [string]::IsNullOrWhiteSpace($ItemName)) {
            $ItemName.Trim()
        } else {
            'Seaow Music Signing Keys'
        }

        $bwItem = $null
        if ($lookupQuery -match '^[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}$') {
            $itemJson = & $bwExe get item $lookupQuery 2>$null
            if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($itemJson)) {
                $bwItem = $itemJson | ConvertFrom-Json
            }
        }

        if ($null -eq $bwItem) {
            $searchTerms = if ($explicitItemBound -or $envItemOverride) {
                if ($lookupQuery -match '(?i)^Seaow\s+Music\s+Signing') {
                    @($lookupQuery, 'Seaow Music Signing Keys', 'Seaow Music Signings Key', 'Seaow Music Signing') | Select-Object -Unique
                } else {
                    @($lookupQuery)
                }
            } else {
                @($lookupQuery, 'Seaow Music Signing Keys', 'Seaow Music Signings Key', 'Seaow Music Signing Key', 'minisign', 'mygiga', 'seaow') | Select-Object -Unique
            }
            foreach ($term in $searchTerms) {
                if ([string]::IsNullOrWhiteSpace($term)) { continue }
                $listJson = & $bwExe list items --search $term 2>$null
                if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($listJson)) {
                    $parsedList = $listJson | ConvertFrom-Json
                    $candidates = @(foreach ($el in $parsedList) { if ($null -ne $el) { $el } })
                    if ($candidates.Count -gt 0) {
                        $exact = $candidates | Where-Object {
                            $_.name -and (
                                $_.name.Equals($term, [System.StringComparison]::OrdinalIgnoreCase) -or
                                ($lookupQuery -and $_.name.Equals($lookupQuery, [System.StringComparison]::OrdinalIgnoreCase))
                            )
                        } | Select-Object -First 1
                        $bwItem = if ($exact) { $exact } else { $candidates[0] }
                        break
                    }
                }
            }
        }

        if ($null -eq $bwItem) {
            throw 'No matching Minisign item found in Bitwarden vault. Pass -ItemName "<item-name-or-uuid>" explicitly.'
        }

        Write-Host "==> Retrieved Minisign signing item '$($bwItem.name)' from Bitwarden strictly in memory." -ForegroundColor Cyan

        $tgzPassphrase = $null
        $namedKeyRaw = Extract-BwCustomField $bwItem @(
            $KeyField, 'minisign_key', 'secret_key', 'private_key', 'seckey',
            'TAURI_SIGNING_PRIVATE_KEY', 'SEAOW_MINISIGN_KEY', 'signing_key',
            'Private Key', 'Secret Key', 'Minisign Key', 'Minisign Secret Key', 'key'
        )
        $secretKeyText = Extract-MinisignSecretFromText $namedKeyRaw

        if ([string]::IsNullOrWhiteSpace($secretKeyText) -and $null -ne $bwItem.fields) {
            foreach ($fld in @(foreach ($f in $bwItem.fields) { $f })) {
                if ($fld -and -not [string]::IsNullOrWhiteSpace($fld.value)) {
                    $detected = Extract-MinisignSecretFromText ([string]$fld.value)
                    if (-not [string]::IsNullOrWhiteSpace($detected)) {
                        $secretKeyText = $detected
                        break
                    }
                }
            }
        }

        if ([string]::IsNullOrWhiteSpace($secretKeyText) -and -not [string]::IsNullOrWhiteSpace($bwItem.notes)) {
            $secretKeyText = Extract-MinisignSecretFromText ([string]$bwItem.notes)
        }

        $allAttachments = @(foreach ($a in $bwItem.attachments) { if ($null -ne $a) { $a } })
        if ([string]::IsNullOrWhiteSpace($secretKeyText) -and $allAttachments.Count -gt 0) {
            $tgzAttachments = @($allAttachments | Where-Object { $_.fileName -match '(?i)\.(tgz|tar\.gz)$' })
            foreach ($tgzAtt in $tgzAttachments) {
                $bundle = Extract-MinisignBundleFromTgzInMemory $bwExe $bwItem.id $tgzAtt.id
                if ($null -ne $bundle -and -not [string]::IsNullOrWhiteSpace($bundle.SecretKey)) {
                    $secretKeyText = [string]$bundle.SecretKey
                    if (-not [string]::IsNullOrEmpty($bundle.Passphrase)) {
                        $tgzPassphrase = [string]$bundle.Passphrase
                    }
                    break
                }
            }
        }

        if ([string]::IsNullOrWhiteSpace($secretKeyText) -and $allAttachments.Count -gt 0) {
            $orderedAttachments = @(
                @($allAttachments | Where-Object { $_.fileName -match '(?i)\.(key|sec|minisign|txt)$' })
                @($allAttachments | Where-Object { $_.fileName -notmatch '(?i)\.(key|sec|minisign|txt|tgz|tar\.gz|jks)$' })
            )
            foreach ($att in $orderedAttachments) {
                if (-not $att) { continue }
                $rawAtt = & $bwExe get attachment $att.id --itemid $bwItem.id --raw 2>$null
                if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($rawAtt)) {
                    $detectedAtt = Extract-MinisignSecretFromText ($rawAtt -join "`n")
                    if (-not [string]::IsNullOrWhiteSpace($detectedAtt)) {
                        $secretKeyText = $detectedAtt
                        break
                    }
                }
            }
        }

        $loginPwHoldsKey = $false
        if ([string]::IsNullOrWhiteSpace($secretKeyText) -and $null -ne $bwItem.login -and -not [string]::IsNullOrWhiteSpace($bwItem.login.password)) {
            $detectedLoginKey = Extract-MinisignSecretFromText ([string]$bwItem.login.password)
            if (-not [string]::IsNullOrWhiteSpace($detectedLoginKey)) {
                $secretKeyText = $detectedLoginKey
                $loginPwHoldsKey = $true
            }
        }

        if ([string]::IsNullOrWhiteSpace($secretKeyText)) {
            throw "Bitwarden item '$($bwItem.name)' does not contain a valid Minisign secret key in custom fields, Notes, or attachments."
        }

        $passphraseText = Extract-BwCustomField $bwItem @(
            $PassphraseField, 'passphrase', 'password', 'minisign_password',
            'TAURI_SIGNING_PRIVATE_KEY_PASSWORD', 'SEAOW_MINISIGN_PASSWORD',
            'Key Password', 'Passphrase', 'Mot de passe'
        )
        if ([string]::IsNullOrEmpty($passphraseText) -and -not [string]::IsNullOrEmpty($tgzPassphrase)) {
            $passphraseText = $tgzPassphrase
        }
        $tgzPassphrase = $null
        if ([string]::IsNullOrWhiteSpace($passphraseText) -and -not $loginPwHoldsKey -and
            $null -ne $bwItem.login -and -not [string]::IsNullOrWhiteSpace($bwItem.login.password)) {
            $passphraseText = [string]$bwItem.login.password
        }

        $pubOverride = Extract-BwCustomField $bwItem @('public_key', 'pubkey', 'minisign_pub')
        if (-not [string]::IsNullOrWhiteSpace($pubOverride)) {
            $pubKeyText = $pubOverride.Trim()
        }
    }

    if ([string]::IsNullOrWhiteSpace($pubKeyText)) {
        if ($resolvedPubSource -and (Test-Path -LiteralPath $resolvedPubSource -PathType Leaf)) {
            $pubKeyText = ([System.IO.File]::ReadAllText($resolvedPubSource, [System.Text.Encoding]::UTF8)).Trim()
        } else {
            $pubKeyText = $defaultPubKeyContent
        }
    }

    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    $distPubPath = Join-Path $resolvedDist 'minisign.pub'
    [System.IO.File]::WriteAllText($distPubPath, ($pubKeyText + "`n"), $utf8NoBom)

    if (-not [string]::IsNullOrEmpty($passphraseText)) {
        $env:MYGIGA_EPHEMERAL_PASSPHRASE = $passphraseText
    } else {
        Remove-Item Env:MYGIGA_EPHEMERAL_PASSPHRASE -ErrorAction SilentlyContinue
    }

    Refresh-ProcessPathFromRegistry
    $minisignCli = Get-Command 'minisign.exe', 'minisign' -ErrorAction SilentlyContinue | Select-Object -First 1
    $unixTs = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()

    foreach ($targetFile in @($appExe, $setupExe)) {
        $leaf = [System.IO.Path]::GetFileName($targetFile)
        $sigPath = "$targetFile.minisig"
        $sigLeaf = [System.IO.Path]::GetFileName($sigPath)
        $trustedComment = "timestamp:$unixTs`tfile:$leaf`tproduct:MyGiga`tversion:$Version"

        Write-Host "==> Signing $leaf -> $sigLeaf (zero-disk key pipe)..." -ForegroundColor Cyan

        $signArgs = @('--sign-minisig', $targetFile, '--seckey-stdin', '--trusted-comment', $trustedComment)
        if (-not [string]::IsNullOrEmpty($passphraseText)) {
            $signArgs += @('--passphrase-env', 'MYGIGA_EPHEMERAL_PASSPHRASE')
        }

        $secretKeyText | & $setupExe @signArgs | Out-Null
        if (($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $sigPath -PathType Leaf)) -and
            [string]::IsNullOrEmpty($passphraseText) -and (Test-IsInteractiveConsole)) {
            $promptedPass = Read-EphemeralSecurePrompt 'Minisign secret key is encrypted; enter key passphrase (in-memory only)'
            if (-not [string]::IsNullOrEmpty($promptedPass)) {
                $passphraseText = $promptedPass
                $promptedPass = $null
                $env:MYGIGA_EPHEMERAL_PASSPHRASE = $passphraseText
                $signArgs += @('--passphrase-env', 'MYGIGA_EPHEMERAL_PASSPHRASE')
                $secretKeyText | & $setupExe @signArgs | Out-Null
            }
        }

        if ($LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath $sigPath -PathType Leaf) -and ((Get-Item -LiteralPath $sigPath).Length -gt 0)) {
            # Signed cleanly in memory via pure-Rust MyGiga-Setup.exe
        } elseif ($validatedExternalKeyFile -and $minisignCli) {
            if (-not [string]::IsNullOrEmpty($passphraseText)) {
                $passphraseText | & $minisignCli.Source -Sm $targetFile -s $validatedExternalKeyFile -t $trustedComment -x $sigPath
            } else {
                & $minisignCli.Source -Sm $targetFile -s $validatedExternalKeyFile -t $trustedComment -x $sigPath
            }
            if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $sigPath -PathType Leaf) -or ((Get-Item -LiteralPath $sigPath).Length -le 0)) {
                throw "External minisign CLI failed to sign $targetFile"
            }
        } else {
            throw "Minisign signing failed for $targetFile"
        }

        Write-Host "==> Verifying detached signature $sigLeaf against minisign.pub..." -ForegroundColor Cyan
        & $setupExe --verify-minisig $targetFile --pubkey $distPubPath | Out-Null
        if ($LASTEXITCODE -ne 0) {
            if ($minisignCli) {
                & $minisignCli.Source -Vm $targetFile -p $distPubPath -x $sigPath
                if ($LASTEXITCODE -ne 0) {
                    throw "Cryptographic signature verification failed for $targetFile"
                }
            } else {
                throw "Cryptographic signature verification failed for $targetFile"
            }
        }
    }

    $digestNames = @(
        'MyGiga.exe',
        'MyGiga.exe.minisig',
        'MyGiga-Setup.exe',
        'MyGiga-Setup.exe.minisig',
        'minisign.pub'
    )
    $shaLines = foreach ($name in $digestNames) {
        $fullPath = Join-Path $resolvedDist $name
        if (-not (Test-Path -LiteralPath $fullPath -PathType Leaf)) {
            throw "Expected signed release deliverable missing: $fullPath"
        }
        $hash = (Get-FileHash -LiteralPath $fullPath -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $name"
    }
    $sumsPath = Join-Path $resolvedDist 'SHA256SUMS'
    [System.IO.File]::WriteAllLines($sumsPath, $shaLines, $utf8NoBom)

    Write-Host "==========================================================" -ForegroundColor Green
    Write-Host "  MyGiga v$Version release signed & cryptographically verified!" -ForegroundColor Green
    Write-Host "  Output directory : $resolvedDist" -ForegroundColor Green
    Write-Host "  Deliverables     : $($digestNames -join ', '), SHA256SUMS" -ForegroundColor Green
    Write-Host "==========================================================" -ForegroundColor Green
} finally {
    $secretKeyText = $null
    $passphraseText = $null
    $bwSession = $null
    if ($null -eq $previousPassEnv) {
        Remove-Item Env:MYGIGA_EPHEMERAL_PASSPHRASE -ErrorAction SilentlyContinue
    } else {
        $env:MYGIGA_EPHEMERAL_PASSPHRASE = $previousPassEnv
    }
    if ($null -eq $previousBwSessionEnv) {
        Remove-Item Env:BW_SESSION -ErrorAction SilentlyContinue
    } else {
        $env:BW_SESSION = $previousBwSessionEnv
    }
}
