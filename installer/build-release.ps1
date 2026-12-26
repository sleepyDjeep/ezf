<#
.SYNOPSIS
Builds the EZF release exe and the Windows installer, signs them when asked,
and writes the SHA-256 checksum.

.DESCRIPTION
Runs "cargo build --release -p ezf", compiles installer\EZF.iss with Inno Setup,
and writes <OutputDir>\EZF-Setup-<version>.exe.sha256. Output goes to dist
unless -OutputDir is given.

With -Sign, the script signs target\release\ezf.exe, then compiles the
installer with Inno Setup's SignTool (ISCC /DSignedBuild and /Sezf=...) so
Setup, the uninstaller, and Setup's temporary self-copies are signed too.
Files are signed with SHA-256 and an RFC 3161 timestamp. At the end both exe
files must have a valid, timestamped signature or the script fails.

A code-signing certificate is needed for -Sign. Use -Thumbprint for a
certificate in the CurrentUser "My" store, or -PfxPath and -PfxPassword for a
PFX file. If a PFX path is set, it wins over the thumbprint. The values can
also come from the environment: EZF_SIGN_CERT_THUMBPRINT, EZF_SIGN_PFX, and
EZF_SIGN_PFX_PASSWORD.

.PARAMETER Sign
Sign the release exe, Setup, and the uninstaller with Authenticode.

.PARAMETER Thumbprint
SHA-1 thumbprint of the code-signing certificate.
Default: EZF_SIGN_CERT_THUMBPRINT.

.PARAMETER PfxPath
Path to a PFX/P12 file. Default: EZF_SIGN_PFX.

.PARAMETER PfxPassword
Password for the PFX file. Default: EZF_SIGN_PFX_PASSWORD.

.PARAMETER TimestampUrl
RFC 3161 timestamp server. Default: http://timestamp.digicert.com.

.PARAMETER Iscc
Path to ISCC.exe. Default: Inno Setup 6 in %LOCALAPPDATA%\Programs, Program
Files, or PATH.

.PARAMETER OutputDir
Folder for the setup file and checksum. Default: dist.

.EXAMPLE
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build-release.ps1

.EXAMPLE
$env:EZF_SIGN_CERT_THUMBPRINT = "0123456789ABCDEF0123456789ABCDEF01234567"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\build-release.ps1 -Sign
#>
[CmdletBinding()]
param(
    [switch]$Sign,
    [string]$Thumbprint = $env:EZF_SIGN_CERT_THUMBPRINT,
    [string]$PfxPath = $env:EZF_SIGN_PFX,
    [string]$PfxPassword = $env:EZF_SIGN_PFX_PASSWORD,
    [string]$TimestampUrl = 'http://timestamp.digicert.com',
    [string]$Iscc,
    [string]$OutputDir
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\release\ezf.exe'
$iss = Join-Path $PSScriptRoot 'EZF.iss'
$signScript = Join-Path $PSScriptRoot 'sign.ps1'

function Find-Iscc {
    param([string]$Explicit)
    $candidates = @()
    if (-not [string]::IsNullOrWhiteSpace($Explicit)) { $candidates += $Explicit }
    if (-not [string]::IsNullOrWhiteSpace($env:LOCALAPPDATA)) {
        $candidates += (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    }
    foreach ($programFiles in @(${env:ProgramFiles(x86)}, $env:ProgramFiles)) {
        if (-not [string]::IsNullOrWhiteSpace($programFiles)) {
            $candidates += (Join-Path $programFiles 'Inno Setup 6\ISCC.exe')
        }
    }
    $onPath = @(Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue)
    foreach ($command in $onPath) {
        if ($command.Source) { $candidates += $command.Source }
    }
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }
    throw 'ISCC.exe was not found. Install Inno Setup 6.3 or later, or pass -Iscc <path to ISCC.exe>.'
}

if ($Sign) {
    # An explicit -Thumbprint wins over PFX values that come from the environment.
    if ($PSBoundParameters.ContainsKey('Thumbprint') -and
        -not $PSBoundParameters.ContainsKey('PfxPath') -and
        -not $PSBoundParameters.ContainsKey('PfxPassword')) {
        $PfxPath = ''
        $PfxPassword = ''
    }
    if (-not [string]::IsNullOrWhiteSpace($PfxPath)) {
        if (-not (Test-Path -LiteralPath $PfxPath -PathType Leaf)) {
            throw "PFX file not found: $PfxPath"
        }
        $PfxPath = (Resolve-Path -LiteralPath $PfxPath).ProviderPath
    } elseif (-not [string]::IsNullOrWhiteSpace($Thumbprint)) {
        $Thumbprint = ($Thumbprint -replace '\s', '').ToUpperInvariant()
    } else {
        throw 'Signing needs a certificate. Set EZF_SIGN_CERT_THUMBPRINT, or EZF_SIGN_PFX and EZF_SIGN_PFX_PASSWORD, or pass -Thumbprint or -PfxPath.'
    }
    # sign.ps1 also runs as a child process of ISCC, so pass the certificate
    # settings through the environment. The PFX password is kept out of the
    # Inno Setup SignTool command line; signtool receives it with /p.
    $env:EZF_SIGN_CERT_THUMBPRINT = $Thumbprint
    $env:EZF_SIGN_PFX = $PfxPath
    $env:EZF_SIGN_PFX_PASSWORD = $PfxPassword
}

$isccPath = Find-Iscc -Explicit $Iscc
if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $outDir = Join-Path $root 'dist'
} else {
    $outDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)
}
if (-not (Test-Path -LiteralPath $outDir -PathType Container)) {
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
}

Push-Location -LiteralPath $root
try {
    Write-Host 'Building ezf.exe (cargo build --release -p ezf)'
    & cargo build --release -p ezf
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE."
    }
} finally {
    Pop-Location
}
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw "Release exe not found: $exe"
}

if ($Sign) {
    & $signScript -Path $exe -TimestampUrl $TimestampUrl
}

$isccArgs = @()
if ($Sign) {
    $isccArgs += '/DSignedBuild'
    # ISCC /Sezf defines the "ezf" SignTool used by SignTool=ezf in EZF.iss.
    # Inno Setup replaces $f with the file to sign and $q with a double quote.
    $signCommand = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `$q$signScript`$q -Path `$f -TimestampUrl `$q$TimestampUrl`$q"
    $isccArgs += "/Sezf=$signCommand"
}
$isccArgs += "/O$outDir"
$isccArgs += $iss
Write-Host "Compiling installer with $isccPath"
& $isccPath @isccArgs
if ($LASTEXITCODE -ne 0) {
    throw "ISCC failed with exit code $LASTEXITCODE."
}

$version = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($exe).ProductVersion
if ([string]::IsNullOrWhiteSpace($version)) {
    throw "Could not read the product version from $exe."
}
$version = $version.Trim()
$setup = Join-Path $outDir "EZF-Setup-$version.exe"
if (-not (Test-Path -LiteralPath $setup -PathType Leaf)) {
    throw "Setup output not found: $setup"
}

if ($Sign) {
    foreach ($signedFile in @($exe, $setup)) {
        $signature = Get-AuthenticodeSignature -LiteralPath $signedFile
        if ($signature.Status -ne 'Valid' -or $null -eq $signature.TimeStamperCertificate) {
            $details = "status $($signature.Status)"
            if (-not [string]::IsNullOrWhiteSpace($signature.StatusMessage)) {
                $details += " ($($signature.StatusMessage))"
            }
            if ($null -eq $signature.TimeStamperCertificate) {
                $details += ', no timestamp'
            }
            throw "Signature check failed for $signedFile : $details. Make sure the certificate chain is trusted on this PC, then build again."
        }
    }
} else {
    Write-Warning 'This build is not code signed. Windows SmartScreen may warn when users run the setup file.'
}

$hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
$checksumFile = "$setup.sha256"
$checksumLine = "$hash *$(Split-Path -Leaf $setup)"
[System.IO.File]::WriteAllText($checksumFile, $checksumLine + "`n", [System.Text.Encoding]::ASCII)

Write-Host ''
Write-Host "Setup:     $setup"
Write-Host "Size:      $((Get-Item -LiteralPath $setup).Length) bytes"
Write-Host "SHA-256:   $hash"
Write-Host "Checksum:  $checksumFile"
if ($Sign) {
    Write-Host 'Signature: valid and timestamped'
} else {
    Write-Host 'Signature: none (unsigned build)'
}
