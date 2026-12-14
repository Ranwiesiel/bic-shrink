# Trusts the certificate that signed the bundled MSIX before sparse registration.
# Windows PowerShell 5.1 compatible; run elevated by the Inno Setup installer.
# No private key is handled here: the signer's public certificate is read from
# the package itself, so a dev package built on any machine is self-contained.

param(
    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$Package,

    [string]$ExpectedSubject = 'CN=Ronggo'
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $Package -PathType Leaf)) {
    throw "trust-dev-cert.ps1: package '$Package' does not exist."
}

# The signature status can be NotTrusted on a fresh device; the signer
# certificate is still available and is all that needs to be trusted.
$signature = Get-AuthenticodeSignature -LiteralPath $Package
$cert = $signature.SignerCertificate
if ($null -eq $cert) {
    throw "trust-dev-cert.ps1: '$Package' has no signer certificate."
}
if (-not [string]::Equals($cert.Subject, $ExpectedSubject, [StringComparison]::OrdinalIgnoreCase)) {
    throw "trust-dev-cert.ps1: signer '$($cert.Subject)' does not match dev subject '$ExpectedSubject'."
}

# Prefer the machine-wide store (the installer runs elevated), but fall back to
# the per-user store when the caller is not elevated.
$trusted = $false
foreach ($location in @('LocalMachine', 'CurrentUser')) {
    try {
        $store = New-Object System.Security.Cryptography.X509Certificates.X509Store(
            'TrustedPeople', $location)
        $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
        try {
            $existing = @($store.Certificates | Where-Object { $_.Thumbprint -ceq $cert.Thumbprint })
            if ($existing.Count -eq 0) {
                $store.Add($cert)
            }
        } finally {
            $store.Close()
        }
        Write-Host "trust-dev-cert.ps1: trusted $($cert.Subject) ($($cert.Thumbprint)) in $location\TrustedPeople"
        $trusted = $true
        break
    } catch {
        Write-Warning "trust-dev-cert.ps1: cannot write $location\TrustedPeople: $($_.Exception.Message)"
    }
}

if (-not $trusted) {
    throw "trust-dev-cert.ps1: could not trust the signer in either certificate store."
}
exit 0
