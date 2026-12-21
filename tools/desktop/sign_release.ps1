# ==============================================================================
# MyGiga — Zero-Trust Out-of-Tree Bitwarden CLI (bw) + Minisign Release Signer
#
# Signs staged Windows deliverables (`dist\MyGiga.exe` and `dist\MyGiga-Setup.exe`)
# strictly in memory without storing secret or public `.pub`/`.key` files in Git:
#   - Auto-discovers Bitwarden CLI (`bw.exe` / `bw.cmd`) on `https://vault.seaow.com`
#   - Refuses any signing key path located inside the repository tree
#   - Pipes key material via stdin into `MyGiga-Setup.exe --sign-minisig --seckey-stdin`
#   - Verifies detached `.minisig` files against the built-in Minisign trust anchor
#   - Emits UTF-8 (no BOM) `SHA256SUMS`
# ==============================================================================
param(
    [string]$DistDir = '',
    [string]$ServerUrl = 'https://vault.seaow.com',
    [string]$ItemName = 'Seaow Music Signing Keys',
    [string]$KeyField = 'minisign_key',
    [string]$PassphraseField = 'passphrase',
    [string]$OutOfTreeKeyPath = '',
    [string]$Version = '2.1.0',
    [switch]$AutoInstallBwCli
)

$ErrorActionPreference = 'Stop'

$repoRoot = [System.IO.Path]::GetFullPath((Get-Item -LiteralPath $PSScriptRoot).Parent.Parent.FullName)
$resolvedDist = if ($DistDir) { [System.IO.Path]::GetFullPath($DistDir) } else { Join-Path $repoRoot 'dist' }

if (-not (Test-Path -LiteralPath $resolvedDist -PathType Container)) {
    throw "Release directory not found: $resolvedDist. Run tools/desktop/build_windows.ps1 first."
}

$appExe = Join-Path $resolvedDist 'MyGiga.exe'
$setupExe = Join-Path $resolvedDist 'MyGiga-Setup.exe'
foreach ($artifact in @($appExe, $setupExe)) {
    if (-not (Test-Path -LiteralPath $artifact -PathType Leaf) -or ((Get-Item -LiteralPath $artifact).Length -le 0)) {
        throw "Required release executable missing or empty: $artifact"
    }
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
        'C:\Program Files\Bitwarden CLI\bw.exe'
    )
    foreach ($candidate in $directCandidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate -PathType Leaf)) {
            return $candidate
        }
    }

    foreach ($wingetPkgRoot in @('C:\Program Files\WinGet\Packages', (Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Packages'))) {
        if (Test-Path -LiteralPath $wingetPkgRoot -PathType Container) {
            $hit = Get-ChildItem -LiteralPath $wingetPkgRoot -Filter 'Bitwarden.CLI*' -Directory -ErrorAction SilentlyContinue |
                ForEach-Object { Get-ChildItem -LiteralPath $_.FullName -Filter 'bw.exe' -Recurse -File -ErrorAction SilentlyContinue } |
                Select-Object -First 1
            if ($hit) { return $hit.FullName }
        }
    }
    return $null
}

function Resolve-AmbientBwSession {
    foreach ($scope in @('Process', 'User', 'Machine')) {
        $val = [Environment]::GetEnvironmentVariable('BW_SESSION', $scope)
        if (-not [string]::IsNullOrWhiteSpace($val)) { return $val.Trim() }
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
    if ($null -eq $BwItem -or $null -eq $BwItem.fields) { return $null }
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
    if ([string]::IsNullOrWhiteSpace($RawText)) { return $null }
    $trimmed = $RawText.Trim().TrimStart([char]0xFEFF)
    if ([string]::IsNullOrWhiteSpace($trimmed)) { return $null }

    $lines = @($trimmed -split "\r?\n" | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match '^untrusted comment:' -and ($i + 1) -lt $lines.Count -and $lines[$i + 1] -match '^RW[A-Za-z0-9+/=]{70,}$') {
            return ($lines[$i] + "`n" + $lines[$i + 1])
        }
    }
    foreach ($ln in $lines) {
        if ($ln -match '^RW[A-Za-z0-9+/=]{70,}$') { return $ln }
    }

    $compact = ($trimmed -replace '\s+', '')
    if ($compact.Length -ge 96 -and $compact -match '^[A-Za-z0-9+/=]+$') {
        try {
            $decodedUtf8 = [System.Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($compact))
            if ($decodedUtf8 -match 'untrusted comment:' -or $decodedUtf8 -match '(?m)^RW[A-Za-z0-9+/=]{70,}\r?$') {
                return $compact
            }
        } catch {}
    }
    return $null
}

function Read-EphemeralSecurePrompt([string]$PromptText) {
    $sec = Read-Host -Prompt $PromptText -AsSecureString
    if ($null -eq $sec -or $sec.Length -le 0) { return '' }
    $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec)
    try {
        return [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
    } finally {
        if ($bstr -ne [IntPtr]::Zero) { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
    }
}

function Parse-DotEnvPassphrase([string]$EnvContent, [string[]]$WantedVars) {
    if ([string]::IsNullOrWhiteSpace($EnvContent)) { return $null }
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
        if ($k -and -not [string]::IsNullOrEmpty($v)) { $pairs[$k] = $v }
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
        if ($proc.ExitCode -ne 0 -or $gzMem.Length -le 0) { return $null }
        $null = $gzMem.Seek(0, [System.IO.SeekOrigin]::Begin)
        $gz = New-Object System.IO.Compression.GZipStream($gzMem, [System.IO.Compression.CompressionMode]::Decompress, $true)
        try { $gz.CopyTo($tarMem) } finally { $gz.Dispose() }

        $tarBytes = $tarMem.ToArray()
        $primaryKey = $null
        $fallbackKey = $null
        $primaryPass = $null
        $fallbackPass = $null
        $wantedEnvVars = @('TAURI_SIGNING_PRIVATE_KEY_PASSWORD', 'MYGIGA_MINISIGN_PASSWORD', 'SEAOW_MINISIGN_PASSWORD', 'MINISIGN_PASSWORD', 'PASSPHRASE', 'PASSWORD')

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

            if (($typeFlag -eq '0' -or $typeFlag -eq [char]0) -and $entrySize -gt 0 -and ($dataStart + $entrySize) -le $tarBytes.Length -and $entrySize -lt 65536) {
                $isAndroidPath = ($entryName -match '(?i)(^|/|\\)android')
                if ($entryName -match '(?i)\.(key|sec|minisign)$') {
                    $entryTxt = [System.Text.Encoding]::UTF8.GetString($tarBytes, $dataStart, [int]$entrySize)
                    $candidateKey = Extract-MinisignSecretFromText $entryTxt
                    $entryTxt = $null
                    if (-not [string]::IsNullOrWhiteSpace($candidateKey)) {
                        if (-not $isAndroidPath -and [string]::IsNullOrWhiteSpace($primaryKey)) { $primaryKey = $candidateKey }
                        elseif ([string]::IsNullOrWhiteSpace($fallbackKey)) { $fallbackKey = $candidateKey }
                    }
                } elseif ($entryName -match '(?i)\.env$') {
                    $envTxt = [System.Text.Encoding]::UTF8.GetString($tarBytes, $dataStart, [int]$entrySize)
                    $candidatePass = Parse-DotEnvPassphrase $envTxt $wantedEnvVars
                    $envTxt = $null
                    if (-not [string]::IsNullOrEmpty($candidatePass)) {
                        if (-not $isAndroidPath -and [string]::IsNullOrEmpty($primaryPass)) { $primaryPass = $candidatePass }
                        elseif ([string]::IsNullOrEmpty($fallbackPass)) { $fallbackPass = $candidatePass }
                    }
                }
            }

            $blocks = [int][Math]::Ceiling([double]$entrySize / 512.0)
            $offset = $dataStart + ($blocks * 512)
        }

        $chosenKey = if (-not [string]::IsNullOrWhiteSpace($primaryKey)) { $primaryKey } else { $fallbackKey }
        $chosenPass = if (-not [string]::IsNullOrEmpty($primaryPass)) { $primaryPass } else { $fallbackPass }
        if ([string]::IsNullOrWhiteSpace($chosenKey)) { return $null }
        return [pscustomobject]@{ SecretKey = $chosenKey; Passphrase = $chosenPass }
    } finally {
        if ($null -ne $tarBytes -and $tarBytes.Length -gt 0) { [Array]::Clear($tarBytes, 0, $tarBytes.Length) }
        if ($gzMem.Length -gt 0) { $b1 = $gzMem.GetBuffer(); [Array]::Clear($b1, 0, $b1.Length) }
        if ($tarMem.Length -gt 0) { $b2 = $tarMem.GetBuffer(); [Array]::Clear($b2, 0, $b2.Length) }
        $gzMem.Dispose()
        $tarMem.Dispose()
    }
}

$bwSession = $null
$secretKeyText = $null
$passphraseText = $null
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
        if ($env:MYGIGA_MINISIGN_PASSWORD) { $passphraseText = $env:MYGIGA_MINISIGN_PASSWORD }
        elseif ($env:SEAOW_MINISIGN_PASSWORD) { $passphraseText = $env:SEAOW_MINISIGN_PASSWORD }
        elseif ($env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $passphraseText = $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD }
        Write-Host '==> Using verified out-of-tree Minisign secret key (in-memory load)...' -ForegroundColor Cyan
    } else {
        $bwExe = Resolve-BitwardenCli
        if (-not $bwExe -and $AutoInstallBwCli) {
            $wingetCmd = Get-Command 'winget.exe' -ErrorAction SilentlyContinue
            if ($wingetCmd) {
                Write-Host '==> Installing official Bitwarden CLI via WinGet...' -ForegroundColor Cyan
                $wgArgs = @('install', '--exact', '--id', 'Bitwarden.CLI', '--accept-package-agreements', '--accept-source-agreements')
                if (Test-IsElevatedProcess) { $wgArgs += @('--scope', 'machine') }
                & $wingetCmd.Source @wgArgs
                $bwExe = Resolve-BitwardenCli
            }
        }
        if (-not $bwExe) {
            throw "Bitwarden CLI ('bw.exe' / 'bw.cmd') not found. Install via 'winget install -e --id Bitwarden.CLI' or pass -AutoInstallBwCli."
        }

        $desiredServer = if ([string]::IsNullOrWhiteSpace($ServerUrl)) { 'https://vault.seaow.com' } else { $ServerUrl.Trim().TrimEnd('/') }
        $ambientSession = Resolve-AmbientBwSession
        if (-not [string]::IsNullOrWhiteSpace($ambientSession)) { $env:BW_SESSION = $ambientSession }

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
                & $bwExe config server $desiredServer | Out-Null
            }
            if (Test-IsInteractiveConsole) {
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
                throw "Bitwarden CLI ($bwExe) is unauthenticated on $desiredServer. Run 'bw login' interactively first."
            }
        }

        if (-not [string]::IsNullOrWhiteSpace($bwSession) -and $statusObj.status -eq 'unlocked') {
            $env:BW_SESSION = $bwSession
        } elseif ($statusObj.status -eq 'unlocked' -and -not [string]::IsNullOrWhiteSpace($ambientSession)) {
            $bwSession = $ambientSession
            $env:BW_SESSION = $bwSession
        } elseif ($statusObj.status -ne 'unlocked') {
            if (Test-IsInteractiveConsole) {
                $unlockToken = (& $bwExe unlock --raw)
                if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($unlockToken)) {
                    throw 'Bitwarden vault unlock cancelled or failed.'
                }
                $bwSession = ($unlockToken | Select-Object -Last 1).ToString().Trim()
                $unlockToken = $null
                $env:BW_SESSION = $bwSession
            } else {
                throw "Bitwarden vault on $desiredServer is locked and console input is non-interactive."
            }
        }

        $null = & $bwExe sync 2>$null

        $lookupQuery = if (-not [string]::IsNullOrWhiteSpace($env:MYGIGA_BW_MINISIGN_ITEM)) {
            $env:MYGIGA_BW_MINISIGN_ITEM.Trim()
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
            $searchTerms = @($lookupQuery, 'Seaow Music Signing Keys', 'MyGiga Signing Keys', 'mygiga', 'minisign') | Select-Object -Unique
            foreach ($term in $searchTerms) {
                if ([string]::IsNullOrWhiteSpace($term)) { continue }
                $listJson = & $bwExe list items --search $term 2>$null
                if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($listJson)) {
                    $candidates = @(foreach ($el in ($listJson | ConvertFrom-Json)) { if ($null -ne $el) { $el } })
                    if ($candidates.Count -gt 0) {
                        $exact = $candidates | Where-Object { $_.name -and $_.name.Equals($term, [System.StringComparison]::OrdinalIgnoreCase) } | Select-Object -First 1
                        $bwItem = if ($exact) { $exact } else { $candidates[0] }
                        break
                    }
                }
            }
        }

        if ($null -eq $bwItem) {
            throw 'No matching Minisign item found in Bitwarden vault. Pass -ItemName "<item-name-or-uuid>" explicitly.'
        }

        $tgzPassphrase = $null
        $namedKeyRaw = Extract-BwCustomField $bwItem @(
            $KeyField, 'minisign_key', 'secret_key', 'private_key', 'seckey',
            'TAURI_SIGNING_PRIVATE_KEY', 'SEAOW_MINISIGN_KEY', 'signing_key', 'key'
        )
        $secretKeyText = Extract-MinisignSecretFromText $namedKeyRaw

        if ([string]::IsNullOrWhiteSpace($secretKeyText) -and -not [string]::IsNullOrWhiteSpace($bwItem.notes)) {
            $secretKeyText = Extract-MinisignSecretFromText ([string]$bwItem.notes)
        }

        $allAttachments = @(foreach ($a in $bwItem.attachments) { if ($null -ne $a) { $a } })
        if ([string]::IsNullOrWhiteSpace($secretKeyText) -and $allAttachments.Count -gt 0) {
            foreach ($tgzAtt in @($allAttachments | Where-Object { $_.fileName -match '(?i)\.(tgz|tar\.gz)$' })) {
                $bundle = Extract-MinisignBundleFromTgzInMemory $bwExe $bwItem.id $tgzAtt.id
                if ($null -ne $bundle -and -not [string]::IsNullOrWhiteSpace($bundle.SecretKey)) {
                    $secretKeyText = [string]$bundle.SecretKey
                    if (-not [string]::IsNullOrEmpty($bundle.Passphrase)) { $tgzPassphrase = [string]$bundle.Passphrase }
                    break
                }
            }
        }

        if ([string]::IsNullOrWhiteSpace($secretKeyText)) {
            throw "Bitwarden item '$($bwItem.name)' does not contain a valid Minisign secret key."
        }

        $passphraseText = Extract-BwCustomField $bwItem @(
            $PassphraseField, 'passphrase', 'password', 'minisign_password',
            'TAURI_SIGNING_PRIVATE_KEY_PASSWORD', 'SEAOW_MINISIGN_PASSWORD'
        )
        if ([string]::IsNullOrEmpty($passphraseText) -and -not [string]::IsNullOrEmpty($tgzPassphrase)) {
            $passphraseText = $tgzPassphrase
        }
        $tgzPassphrase = $null
        if ([string]::IsNullOrWhiteSpace($passphraseText) -and $null -ne $bwItem.login -and -not [string]::IsNullOrWhiteSpace($bwItem.login.password)) {
            $passphraseText = [string]$bwItem.login.password
        }
    }

    if (-not [string]::IsNullOrEmpty($passphraseText)) {
        $env:MYGIGA_EPHEMERAL_PASSPHRASE = $passphraseText
    } else {
        Remove-Item Env:MYGIGA_EPHEMERAL_PASSPHRASE -ErrorAction SilentlyContinue
    }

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

        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $sigPath -PathType Leaf) -or ((Get-Item -LiteralPath $sigPath).Length -le 0)) {
            throw "Minisign signing failed for $targetFile"
        }

        Write-Host "==> Verifying detached signature $sigLeaf against built-in trust anchor..." -ForegroundColor Cyan
        & $setupExe --verify-minisig $targetFile | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "Cryptographic signature verification failed for $targetFile"
        }
    }

    $digestNames = @(
        'MyGiga.exe',
        'MyGiga.exe.minisig',
        'MyGiga-Setup.exe',
        'MyGiga-Setup.exe.minisig'
    )
    $shaLines = foreach ($name in $digestNames) {
        $fullPath = Join-Path $resolvedDist $name
        $hash = (Get-FileHash -LiteralPath $fullPath -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $name"
    }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllLines((Join-Path $resolvedDist 'SHA256SUMS'), $shaLines, $utf8NoBom)

    Write-Host "==> MyGiga v$Version release signed and verified in ${resolvedDist}." -ForegroundColor Green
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
