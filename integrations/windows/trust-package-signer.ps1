# Pins and optionally trusts a release signing certificate by subject + SHA-1 thumbprint.
# Windows PowerShell 5.1 compatible; no modules and no secret handling.
#
# Preview: prints subject, thumbprint and trusted=yes|no and exits by verdict.
# Live: opens ONLY LocalMachine\TrustedPeople (read-write) and adds the pinned
# certificate only when the thumbprint is absent. Never opens any other machine certificate store.
param(
    [string]$Package,
    [string]$CertificatePath,
    [Parameter(Mandatory = $true)]
    [string]$ExpectedSignerFile,
    [switch]$Preview
)

$ErrorActionPreference = 'Stop'

function Get-ExpectedSigner {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "trust-package-signer.ps1: expected signer file not found: $Path (expected-signer.txt)"
    }
    $lines = @(Get-Content -LiteralPath $Path -ErrorAction Stop | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    $subject = $null
    $thumbprint = $null
    foreach ($line in $lines) {
        if ($line -match '^subject=(.+)$') { $subject = $Matches[1] }
        elseif ($line -match '^sha1=([0-9A-Fa-f]{40})$') { $thumbprint = $Matches[1].ToUpperInvariant() }
    }
    if ([string]::IsNullOrEmpty($subject) -or [string]::IsNullOrEmpty($thumbprint)) {
        throw "trust-package-signer.ps1: could not parse subject= and sha1= from expected signer file: $Path (expected-signer.txt)"
    }
    return @{ Subject = $subject; Thumbprint = $thumbprint }
}

function Get-SignerCertificate {
    param([string]$CertPath, [string]$PackagePath)
    if (-not [string]::IsNullOrEmpty($CertPath)) {
        if (-not (Test-Path -LiteralPath $CertPath -PathType Leaf)) {
            throw "trust-package-signer.ps1: certificate file not found: $CertPath"
        }
        return New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($CertPath)
    }
    if ([string]::IsNullOrEmpty($PackagePath)) {
        throw 'trust-package-signer.ps1: provide -CertificatePath or -Package.'
    }
    if (-not (Test-Path -LiteralPath $PackagePath -PathType Leaf)) {
        throw "trust-package-signer.ps1: package not found: $PackagePath"
    }
    $sig = Get-AuthenticodeSignature -LiteralPath $PackagePath
    if ($null -eq $sig -or $null -eq $sig.SignerCertificate) {
        throw "trust-package-signer.ps1: no signer certificate found on package: $PackagePath"
    }
    return $sig.SignerCertificate
}

function Get-BasicConstraints {
    param([System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert)
    foreach ($ext in $Cert.Extensions) {
        if ($ext.Oid.Value -eq '2.5.29.19') {
            if ($ext -is [System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension]) {
                return $ext
            }
            # Fallback: re-parse
            $bc = New-Object System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension($ext, $ext.Critical)
            return $bc
        }
    }
    return $null
}

function Get-CodeSigningEkus {
    param([System.Security.Cryptography.X509Certificates.X509Certificate2]$Cert)
    $ekus = @()
    foreach ($ext in $Cert.Extensions) {
        if ($ext.Oid.Value -eq '2.5.29.37') {
            $ekuExt = $ext
            if (-not ($ekuExt -is [System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension])) {
                $ekuExt = New-Object System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension($ext, $ext.Critical)
            }
            foreach ($oid in $ekuExt.EnhancedKeyUsages) {
                $ekus += $oid.Value
            }
        }
    }
    # Emit items normally; caller normalizes with @() so 0/1/N EKUs stay flat.
    return $ekus
}

$expected = Get-ExpectedSigner -Path $ExpectedSignerFile
$cert = Get-SignerCertificate -CertPath $CertificatePath -PackagePath $Package

$subject = $cert.Subject
$thumbprint = $null
if ($null -ne $cert.Thumbprint) {
    $thumbprint = [string]$cert.Thumbprint.ToUpperInvariant()
}
$trusted = $true
$reason = $null

if ([string]::IsNullOrEmpty($subject) -or [string]::IsNullOrEmpty($thumbprint)) {
    $trusted = $false
    $reason = 'trust-package-signer.ps1: certificate is missing subject or thumbprint.'
} elseif (-not [string]::Equals($subject, $expected.Subject, [System.StringComparison]::OrdinalIgnoreCase)) {
    $trusted = $false
    $reason = ("trust-package-signer.ps1: subject mismatch: expected <{0}> actual <{1}>" -f $expected.Subject, $subject)
} elseif (-not [string]::Equals($thumbprint, $expected.Thumbprint, [System.StringComparison]::OrdinalIgnoreCase)) {
    $trusted = $false
    $reason = ("trust-package-signer.ps1: thumbprint mismatch: expected <{0}> actual <{1}>" -f $expected.Thumbprint, $thumbprint)
} elseif (-not [string]::Equals($cert.Issuer, $subject, [System.StringComparison]::OrdinalIgnoreCase)) {
    $trusted = $false
    $reason = ("trust-package-signer.ps1: issuer mismatch: expected self-issued <{0}> actual issuer <{1}>" -f $subject, $cert.Issuer)
} else {
    $ekus = @(Get-CodeSigningEkus -Cert $cert)
    $codeSigningOid = '1.3.6.1.5.5.7.3.3'
    $hasCodeSigning = $false
    $hasOtherEku = $false
    foreach ($eku in $ekus) {
        if ([string]::Equals([string]$eku, $codeSigningOid, [System.StringComparison]::OrdinalIgnoreCase)) {
            $hasCodeSigning = $true
        } else {
            $hasOtherEku = $true
        }
    }
    if (-not $hasCodeSigning -or $hasOtherEku -or $ekus.Count -ne 1) {
        $trusted = $false
        $reason = ("trust-package-signer.ps1: EKU mismatch: expected only {0}, actual <{1}>" -f $codeSigningOid, ($ekus -join ','))
    } else {
        $bc = Get-BasicConstraints -Cert $cert
        if ($null -eq $bc) {
            $trusted = $false
            $reason = 'trust-package-signer.ps1: BasicConstraints extension missing; expected CA:false.'
        } elseif ($bc.CertificateAuthority) {
            $trusted = $false
            $reason = 'trust-package-signer.ps1: BasicConstraints indicates CA:true; expected CA:false.'
        }
    }
}

$trustedText = if ($trusted) { 'yes' } else { 'no' }
Write-Output ("subject={0}" -f $subject)
Write-Output ("thumbprint={0}" -f $thumbprint)
Write-Output ("trusted={0}" -f $trustedText)

if (-not $trusted) {
    if ([string]::IsNullOrEmpty($reason)) { $reason = 'trust-package-signer.ps1: signer is not trusted.' }
    [Console]::Error.WriteLine($reason)
    exit 1
}

if ($Preview) {
    exit 0
}

$store = New-Object System.Security.Cryptography.X509Certificates.X509Store('TrustedPeople', 'LocalMachine')
$store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
try {
    $existing = @($store.Certificates | Where-Object { [string]::Equals($_.Thumbprint, $thumbprint, [System.StringComparison]::OrdinalIgnoreCase) })
    if ($existing.Count -eq 0) {
        $store.Add($cert)
        Write-Output ("added thumbprint {0} to LocalMachine\TrustedPeople" -f $thumbprint)
    } else {
        Write-Output ("thumbprint {0} already present in LocalMachine\TrustedPeople" -f $thumbprint)
    }
} finally {
    $store.Close()
}

exit 0
