# Packs and signs the sparse MSIX package for Built-in Compress.
# Windows PowerShell 5.1 compatible; no modules and no source-tree mutation.
#
# MakeAppx pack /o /nv /d <staging-dir> /p <out.msix>
# SignTool sign /fd SHA256 /a /f <pfx> /p <password> <out.msix>
#
# The signing password is read only from an environment variable and is never
# printed, echoed, or written to a file by this script. MakeAppx.exe and
# SignTool.exe are Windows SDK tools (R13): they are not present on the
# development host, so this script is a build-host/VM gate.
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('dev', 'release')]
    [string]$Mode,

    [ValidateNotNullOrEmpty()]
    [string]$Manifest,

    # Directory holding AppxManifest.xml, Assets\ and the staged binaries.
    [ValidateNotNullOrEmpty()]
    [string]$SourceDir,

    [ValidateNotNullOrEmpty()]
    [string]$Output,

    [string]$PfxPath,
    [string]$PasswordEnvVar = 'BIC_PFX_PASSWORD',
    [string]$MakeAppxPath,
    [string]$SignToolPath
)

$ErrorActionPreference = 'Stop'

# Defaults address the staged layout documented in README.md; callers on a
# build host may pass the three paths explicitly.
$stagingDir = Join-Path $PSScriptRoot 'staging'
if ([string]::IsNullOrEmpty($Manifest)) { $Manifest = Join-Path $stagingDir 'AppxManifest.xml' }
if ([string]::IsNullOrEmpty($SourceDir)) { $SourceDir = $stagingDir }
if ([string]::IsNullOrEmpty($Output)) { $Output = Join-Path $stagingDir 'BuiltInCompress.msix' }

if (-not (Test-Path -LiteralPath $Manifest -PathType Leaf)) {
    throw "sign.ps1: stamped manifest '$Manifest' does not exist."
}
if (-not (Test-Path -LiteralPath $SourceDir -PathType Container)) {
    throw "sign.ps1: staging directory '$SourceDir' does not exist."
}

$manifestXml = New-Object System.Xml.XmlDocument
$manifestXml.Load($Manifest)
$identity = $manifestXml.SelectSingleNode("//*[local-name()='Identity']")
if ($null -eq $identity) {
    throw 'sign.ps1: manifest has no Identity element.'
}
$publisher = $identity.GetAttribute('Publisher')
if ([string]::IsNullOrEmpty($publisher)) {
    throw 'sign.ps1: manifest Identity has no Publisher attribute.'
}

# Read the secret once. Release mode refuses to proceed without it; dev mode
# generates an ephemeral value in-process. Nothing here writes it to output.
$pfxSecret = [Environment]::GetEnvironmentVariable($PasswordEnvVar)

if ($Mode -eq 'release' -and [string]::IsNullOrEmpty($PfxPath)) {
    throw 'sign.ps1: release mode requires -PfxPath.'
}
if ($Mode -eq 'release' -and [string]::IsNullOrEmpty($pfxSecret)) {
    throw 'sign.ps1: release mode requires the signing secret in its environment variable.'
}

if ($Mode -eq 'dev') {
    # Dev certificate Subject is exactly CN=Ronggo (R2). Reuse it when present.
    $existing = @(Get-ChildItem -Path 'Cert:\CurrentUser\My' | Where-Object { $_.Subject -ceq 'CN=Ronggo' })
    if ($existing.Count -gt 0) {
        $cert = $existing[0]
    } else {
        $cert = New-SelfSignedCertificate -Type Custom `
            -Subject 'CN=Ronggo' `
            -KeyUsage DigitalSignature `
            -FriendlyName 'Built-in Compress dev (CN=Ronggo)' `
            -CertStoreLocation 'Cert:\CurrentUser\My' `
            -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    }

    if ([string]::IsNullOrEmpty($pfxSecret)) {
        $pfxSecret = [guid]::NewGuid().ToString('N')
        [void][Environment]::SetEnvironmentVariable($PasswordEnvVar, $pfxSecret, 'Process')
    }
    if ([string]::IsNullOrEmpty($PfxPath)) {
        $pfxFile = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-dev-{0}.pfx' -f [guid]::NewGuid().ToString('N'))
    } else {
        $pfxFile = $PfxPath
    }
    $secureSecret = ConvertTo-SecureString -String $pfxSecret -Force -AsPlainText
    Export-PfxCertificate -Cert $cert -FilePath $pfxFile -Password $secureSecret | Out-Null
} else {
    # The release certificate is deferred (R2): it is supplied by the operator
    # as a PFX path plus a secret env var. SmartScreen reputation requires a
    # public CA/EV certificate and is a documented release gate, never bypassed.
    $pfxFile = $PfxPath
    $cert = New-Object -TypeName 'System.Security.Cryptography.X509Certificates.X509Certificate2' -ArgumentList $pfxFile, $pfxSecret
}

# Bind the certificate to the stamped identity, exactly (R2).
if (-not [string]::Equals($cert.Subject, $publisher, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw ("sign.ps1: certificate Subject <{0}> does not match manifest Publisher <{1}>; restamp with --publisher and rebuild the GUI identity." -f $cert.Subject, $publisher)
}

if ([string]::IsNullOrEmpty($MakeAppxPath)) {
    $makeAppxCommand = Get-Command -Name 'MakeAppx.exe' -ErrorAction SilentlyContinue
    if ($null -eq $makeAppxCommand) {
        throw 'sign.ps1: MakeAppx.exe not found; install the Windows SDK (R13).'
    }
    $makeAppx = $makeAppxCommand.Source
} else {
    $makeAppx = $MakeAppxPath
}
if ([string]::IsNullOrEmpty($SignToolPath)) {
    $signToolCommand = Get-Command -Name 'SignTool.exe' -ErrorAction SilentlyContinue
    if ($null -eq $signToolCommand) {
        throw 'sign.ps1: SignTool.exe not found; install the Windows SDK (R13).'
    }
    $signTool = $signToolCommand.Source
} else {
    $signTool = $SignToolPath
}

& $makeAppx 'pack' '/o' '/nv' '/d' $SourceDir '/p' $Output
if ($LASTEXITCODE -ne 0) {
    throw "sign.ps1: MakeAppx pack failed with exit code $LASTEXITCODE."
}

& $signTool 'sign' '/fd' 'SHA256' '/a' '/f' $pfxFile '/p' $pfxSecret $Output
if ($LASTEXITCODE -ne 0) {
    throw "sign.ps1: SignTool sign failed with exit code $LASTEXITCODE."
}

if ($Mode -eq 'dev') {
    # Trust the dev certificate for this user only. Per-machine provisioning is
    # a release follow-up (§6); no machine store is touched here.
    $cerFile = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-dev-{0}.cer' -f [guid]::NewGuid().ToString('N'))
    Export-Certificate -Cert $cert -FilePath $cerFile | Out-Null
    Import-Certificate -FilePath $cerFile -CertStoreLocation 'Cert:\CurrentUser\TrustedPeople' | Out-Null
    Remove-Item -LiteralPath $cerFile -Force
}

Write-Host "sign.ps1: wrote signed $Mode package to $Output"
exit 0
