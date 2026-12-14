# Uninstalls the Built-in Compress shell integration.
# Windows PowerShell 5.1 compatible; no modules and no source-tree mutation.
#
# Removes the sparse package if present, unregisters legacy keys, removes the
# pinned certificate thumbprint from TrustedPeople stores, and deletes the
# HKLM\SOFTWARE\BuiltInCompress key. Leaves %APPDATA%\BuiltInCompress.
# -Preview prints the steps and exits before any live write.
param(
    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$InstallDir,

    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$PackageName,

    [string]$ExpectedSignerFile,

    [switch]$Preview
)

$ErrorActionPreference = 'Stop'

function Get-ExpectedSignerThumbprint {
    param([string]$Path)
    if ([string]::IsNullOrEmpty($Path) -or -not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "uninstall-menu.ps1: expected signer file not found: $Path (expected-signer.txt)"
    }
    $lines = @(Get-Content -LiteralPath $Path -ErrorAction Stop | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    $thumbprint = $null
    foreach ($line in $lines) {
        if ($line -match '^sha1=([0-9A-Fa-f]{40})$') { $thumbprint = $Matches[1].ToUpperInvariant() }
    }
    if ([string]::IsNullOrEmpty($thumbprint)) {
        throw "uninstall-menu.ps1: could not parse sha1= from expected signer file: $Path (expected-signer.txt)"
    }
    return $thumbprint
}

# Validate expected signer file up front (clear message naming the missing file).
$thumbprint = Get-ExpectedSignerThumbprint -Path $ExpectedSignerFile

$pkg = Get-AppxPackage -Name $PackageName -ErrorAction SilentlyContinue | Select-Object -First 1

if ($Preview) {
    if ($null -eq $pkg) {
        Write-Output ("uninstall: no-package (" + $PackageName + ")")
    } else {
        Write-Output ("uninstall: package Remove-AppxPackage -Package '" + $pkg.PackageFullName + "'")
    }
    Write-Output ("uninstall: legacy-keys - unregister.ps1 -InstallDir '" + $InstallDir + "'")
    Write-Output ("uninstall: cert-thumbprint " + $thumbprint + " from LocalMachine\TrustedPeople,CurrentUser\TrustedPeople")
    Write-Output 'uninstall: delete HKLM:\SOFTWARE\BuiltInCompress'
    Write-Output 'uninstall: preserve %APPDATA%\BuiltInCompress'
    exit 0
}

# --- Live path ---------------------------------------------------------------
# Remove the package if present.
if ($null -ne $pkg) {
    Remove-AppxPackage -Package $pkg.PackageFullName
    Write-Output ("uninstall: package-removed " + $pkg.PackageFullName)
} else {
    Write-Output ("uninstall: no-package (" + $PackageName + ")")
}

# Remove legacy registry keys (unregister.ps1 handles absent keys cleanly).
$unregisterLegacy = Join-Path $InstallDir 'unregister.ps1'
if (Test-Path -LiteralPath $unregisterLegacy -PathType Leaf) {
    & $unregisterLegacy -InstallDir $InstallDir
    if ($LASTEXITCODE -ne 0) {
        throw "uninstall-menu.ps1: unregister.ps1 failed with code $LASTEXITCODE"
    }
} else {
    # Fallback: try to remove keys directly is not our job; unregister.ps1 is the
    # single source of truth. Report and continue.
    Write-Output ("uninstall: legacy-keys skipped (missing " + $unregisterLegacy + ")")
}
Write-Output ("uninstall: legacy-keys - unregister.ps1 -InstallDir '" + $InstallDir + "'")

# Remove the pinned certificate thumbprint from TrustedPeople stores.
foreach ($location in @('LocalMachine', 'CurrentUser')) {
    try {
        $store = New-Object System.Security.Cryptography.X509Certificates.X509Store('TrustedPeople', $location)
        $store.Open([System.Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
        try {
            $matches = @($store.Certificates | Where-Object { [string]::Equals($_.Thumbprint, $thumbprint, [System.StringComparison]::OrdinalIgnoreCase) })
            foreach ($m in $matches) {
                $store.Remove($m)
                Write-Output ("uninstall: removed thumbprint " + $thumbprint + " from " + $location + "\TrustedPeople")
            }
            if ($matches.Count -eq 0) {
                Write-Output ("uninstall: no-cert " + $thumbprint + " in " + $location + "\TrustedPeople")
            }
        } finally {
            $store.Close()
        }
    } catch {
        # Missing store/access is non-fatal during uninstall; report and continue.
        Write-Output ("uninstall: cert-skip " + $location + "\TrustedPeople: " + $_.Exception.Message)
    }
}

# Delete HKLM\SOFTWARE\BuiltInCompress; leave %APPDATA%\BuiltInCompress.
$settingsKey = 'HKLM:\SOFTWARE\BuiltInCompress'
if (Test-Path -LiteralPath $settingsKey) {
    Remove-Item -LiteralPath $settingsKey -Recurse -Force -ErrorAction Stop
    Write-Output 'uninstall: deleted HKLM:\SOFTWARE\BuiltInCompress'
} else {
    Write-Output 'uninstall: no-settings-key HKLM:\SOFTWARE\BuiltInCompress'
}

exit 0
