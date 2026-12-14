# Creates the release signing certificate for Built-in Compress.
# Windows PowerShell 5.1 compatible; no modules.
#
# Security: reads the PFX password only from an environment variable, never
# prints or returns it, refuses when the variable is empty, and refuses to
# write the PFX inside the repository.
param(
    [string]$Subject = 'CN=Ronggo',
    [Parameter(Mandatory = $true)]
    [string]$PfxPath,
    [string]$PasswordEnvVar = 'BIC_PFX_PASSWORD',
    [string]$ExpectedSignerOut,
    [int]$Years = 10
)

$ErrorActionPreference = 'Stop'

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$pfxFull = [System.IO.Path]::GetFullPath($PfxPath)
$repoPrefix = $repoRoot.TrimEnd([char]'\', [char]'/') + [System.IO.Path]::DirectorySeparatorChar
if ($pfxFull.StartsWith($repoPrefix, [System.StringComparison]::OrdinalIgnoreCase) -or
    [string]::Equals($pfxFull, $repoRoot.TrimEnd([char]'\', [char]'/'), [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "new-release-cert.ps1: -PfxPath must be outside the repository."
}

$pfxSecret = [Environment]::GetEnvironmentVariable($PasswordEnvVar)
if ([string]::IsNullOrEmpty($pfxSecret)) {
    throw "new-release-cert.ps1: the PFX password environment variable is empty or not set."
}

$pfxDir = [System.IO.Path]::GetDirectoryName($pfxFull)
if (-not [string]::IsNullOrEmpty($pfxDir) -and -not (Test-Path -LiteralPath $pfxDir -PathType Container)) {
    [void](New-Item -ItemType Directory -Path $pfxDir -Force)
}

$cert = $null
try {
    $cert = New-SelfSignedCertificate -Type Custom `
        -Subject $Subject `
        -KeyAlgorithm RSA `
        -KeyLength 3072 `
        -HashAlgorithm SHA256 `
        -KeyUsage DigitalSignature `
        -CertStoreLocation 'Cert:\CurrentUser\My' `
        -NotAfter (Get-Date).AddYears($Years) `
        -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')

    $secureSecret = ConvertTo-SecureString -String $pfxSecret -Force -AsPlainText
    Export-PfxCertificate -Cert $cert -FilePath $pfxFull -Password $secureSecret | Out-Null

    if (-not [string]::IsNullOrEmpty($ExpectedSignerOut)) {
        $outDir = [System.IO.Path]::GetDirectoryName([System.IO.Path]::GetFullPath($ExpectedSignerOut))
        if (-not [string]::IsNullOrEmpty($outDir) -and -not (Test-Path -LiteralPath $outDir -PathType Container)) {
            [void](New-Item -ItemType Directory -Path $outDir -Force)
        }
        $content = "subject=$($cert.Subject)`r`nsha1=$($cert.Thumbprint.ToUpperInvariant())`r`n"
        [System.IO.File]::WriteAllText($ExpectedSignerOut, $content, [System.Text.Encoding]::ASCII)
    }

    Write-Output ("subject={0}" -f $cert.Subject)
    Write-Output ("thumbprint={0}" -f $cert.Thumbprint.ToUpperInvariant())
} finally {
    # Remove the private key from the personal store regardless of export outcome.
    if ($null -ne $cert) {
        try {
            $certPath = Join-Path 'Cert:\CurrentUser\My' $cert.Thumbprint
            if (Test-Path -LiteralPath $certPath) {
                Remove-Item -LiteralPath $certPath -Force
            }
        } catch {
            [Console]::Error.WriteLine("new-release-cert.ps1: warning: could not remove private key from Cert:\CurrentUser\My: $($_.Exception.Message)")
        }
    }
}
