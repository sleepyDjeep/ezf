<#
.SYNOPSIS
Signs EZF files with an Authenticode certificate and a trusted timestamp.

.DESCRIPTION
Signs each file with SHA-256 and an RFC 3161 timestamp (DigiCert by default).
Use a code-signing certificate in the CurrentUser "My" certificate store by
thumbprint, or a PFX file.

The certificate comes from the parameters or from these environment variables:
  EZF_SIGN_CERT_THUMBPRINT  SHA-1 thumbprint of a certificate in CurrentUser "My"
  EZF_SIGN_PFX              Path to a PFX/P12 file with the certificate and key
  EZF_SIGN_PFX_PASSWORD     Password for the PFX file

If a PFX path is set, it wins over the thumbprint. installer\build-release.ps1
sets these variables and calls this script through Inno Setup's SignTool
directive for Setup and the uninstaller.

A PFX password is passed to signtool with /p, so other processes on this PC
can see it while signtool runs. A certificate in the CurrentUser store keeps
the key in the store instead.

.PARAMETER Path
One or more files to sign.

.PARAMETER Thumbprint
SHA-1 thumbprint of the code-signing certificate.
Default: EZF_SIGN_CERT_THUMBPRINT.

.PARAMETER PfxPath
Path to a PFX/P12 file. Default: EZF_SIGN_PFX.

.PARAMETER PfxPassword
Password for the PFX file. Default: EZF_SIGN_PFX_PASSWORD.

.PARAMETER TimestampUrl
RFC 3161 timestamp server. Default: http://timestamp.digicert.com.

.EXAMPLE
powershell -NoProfile -ExecutionPolicy Bypass -File installer\sign.ps1 -Path target\release\ezf.exe -Thumbprint 0123456789ABCDEF0123456789ABCDEF01234567
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string[]]$Path,

    [string]$Thumbprint = $env:EZF_SIGN_CERT_THUMBPRINT,
    [string]$PfxPath = $env:EZF_SIGN_PFX,
    [string]$PfxPassword = $env:EZF_SIGN_PFX_PASSWORD,
    [string]$TimestampUrl = 'http://timestamp.digicert.com'
)

Set-StrictMode -Version 2.0
$ErrorActionPreference = 'Stop'

function Get-SignTool {
    $candidates = @()
    $kitsRoot = ${env:ProgramFiles(x86)}
    if (-not [string]::IsNullOrWhiteSpace($kitsRoot)) {
        $kitsBin = Join-Path $kitsRoot 'Windows Kits\10\bin'
        if (Test-Path -LiteralPath $kitsBin -PathType Container) {
            $versions = @(Get-ChildItem -LiteralPath $kitsBin -Directory |
                Where-Object { $_.Name -match '^\d+(\.\d+)+$' } |
                Sort-Object { [version]$_.Name } -Descending)
            foreach ($version in $versions) {
                $candidates += (Join-Path $version.FullName 'x64\signtool.exe')
            }
        }
    }
    $onPath = @(Get-Command 'signtool.exe' -ErrorAction SilentlyContinue)
    foreach ($command in $onPath) {
        if ($command.Source) { $candidates += $command.Source }
    }
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
    }
    throw 'signtool.exe was not found. Install the Windows SDK to sign EZF releases.'
}

$usePfx = -not [string]::IsNullOrWhiteSpace($PfxPath)
$useThumbprint = -not [string]::IsNullOrWhiteSpace($Thumbprint)
if (-not $usePfx -and -not $useThumbprint) {
    throw 'No signing certificate. Set EZF_SIGN_CERT_THUMBPRINT, or EZF_SIGN_PFX and EZF_SIGN_PFX_PASSWORD, or pass -Thumbprint or -PfxPath.'
}

$signTool = Get-SignTool
if ($usePfx) {
    if (-not (Test-Path -LiteralPath $PfxPath -PathType Leaf)) {
        throw "PFX file not found: $PfxPath"
    }
    $pfxFullPath = (Resolve-Path -LiteralPath $PfxPath).ProviderPath
} else {
    $Thumbprint = ($Thumbprint -replace '\s', '').ToUpperInvariant()
}

foreach ($item in $Path) {
    if (-not (Test-Path -LiteralPath $item -PathType Leaf)) {
        throw "File not found: $item"
    }
    $file = (Resolve-Path -LiteralPath $item).ProviderPath

    $arguments = @('sign', '/fd', 'sha256', '/tr', $TimestampUrl, '/td', 'sha256', '/d', 'EZF')
    if ($usePfx) {
        $arguments += @('/f', $pfxFullPath)
        if (-not [string]::IsNullOrEmpty($PfxPassword)) {
            $arguments += @('/p', $PfxPassword)
        }
    } else {
        $arguments += @('/sha1', $Thumbprint)
    }
    $arguments += $file

    Write-Host "Signing $file"
    & $signTool @arguments
    if ($LASTEXITCODE -ne 0) {
        throw "signtool sign failed for $file (exit code $LASTEXITCODE)."
    }

    $signature = Get-AuthenticodeSignature -LiteralPath $file
    if ($null -eq $signature.SignerCertificate) {
        throw "No Authenticode signature is attached to $file after signing."
    }
    if ($signature.Status -ne 'Valid') {
        Write-Warning "Signature check for $file : $($signature.Status). $($signature.StatusMessage)"
    }
    if ($null -eq $signature.TimeStamperCertificate) {
        Write-Warning "No timestamp is attached to the signature on $file."
    }
    Write-Host "Signed $file"
}
