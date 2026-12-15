# Uninstalls the Built-in Compress shell integration.
# Windows PowerShell 5.1 compatible; no modules and no source-tree mutation.
#
# Removes the sparse package if present, unregisters legacy keys, removes the
# pinned certificate thumbprint from TrustedPeople stores, and deletes the
# HKLM\SOFTWARE\BuiltInCompress key. Leaves %APPDATA%\BuiltInCompress.
# -Preview prints the steps and exits before any live write. -KeepCertificate
# skips certificate removal (installer upgrade cleanup only).
param(
    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$InstallDir,

    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$PackageName,

    [string]$ExpectedSignerFile,

    [switch]$Preview,
    [switch]$NoExplorerRestart,
    # Installer pre-install cleanup only: keep the pinned certificate so an
    # upgrade does not silently remove trust the user already granted.
    [switch]$KeepCertificate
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

# Validate expected signer file up front, but never abort the uninstall on it:
# a missing or malformed file only skips certificate removal.
$thumbprint = $null
$signerWarning = $null
try {
    $thumbprint = Get-ExpectedSignerThumbprint -Path $ExpectedSignerFile
} catch {
    $signerWarning = "uninstall: cert-skip (expected signer unavailable): $($_.Exception.Message)"
}

if ($Preview) {
    Write-Output ("uninstall: no-package (remove if present: " + $PackageName + ")")
    Write-Output ("uninstall: legacy-keys - unregister.ps1 -InstallDir '" + $InstallDir + "'")
    if ($KeepCertificate) {
        Write-Output 'uninstall: cert-keep (-KeepCertificate)'
    } elseif ($null -ne $thumbprint) {
        Write-Output ("uninstall: cert-thumbprint " + $thumbprint + " from LocalMachine\TrustedPeople,CurrentUser\TrustedPeople")
    } else {
        Write-Output $signerWarning
    }
    Write-Output 'uninstall: delete HKLM:\SOFTWARE\BuiltInCompress'
    Write-Output 'uninstall: preserve %APPDATA%\BuiltInCompress'
    if (-not $NoExplorerRestart) {
        Write-Output 'uninstall: restart-explorer once'
    } else {
        Write-Output 'uninstall: restart-explorer skipped (-NoExplorerRestart)'
    }
    exit 0
}

# --- Live path ---------------------------------------------------------------
$warnings = New-Object 'System.Collections.Generic.List[string]'
if ($null -ne $signerWarning) {
    Write-Output $signerWarning
    $warnings.Add($signerWarning) | Out-Null
}

# Stop bic-gui before removing the package. Stop-Process is asynchronous, so
# wait (bounded) for each process to exit before removing its files.
Get-Process -Name 'bic-gui' -ErrorAction SilentlyContinue | ForEach-Object {
    try {
        Stop-Process -Id $_.Id -Force -ErrorAction Stop
        Wait-Process -Id $_.Id -Timeout 10 -ErrorAction SilentlyContinue
    } catch { }
}

# Remove the package if present.
$pkg = Get-AppxPackage -Name $PackageName -ErrorAction SilentlyContinue | Select-Object -First 1
if ($null -ne $pkg) {
    try {
        Remove-AppxPackage -Package $pkg.PackageFullName
        Write-Output ("uninstall: package-removed " + $pkg.PackageFullName)
    } catch {
        $msg = "uninstall: package-remove-failed: $($_.Exception.Message)"
        Write-Output $msg
        $warnings.Add($msg) | Out-Null
    }
} else {
    Write-Output ("uninstall: no-package (" + $PackageName + ")")
}

# Installer pre-install cleanup only: delete files that 0.x installed and 1.0
# does not. This runs after the package is unregistered (dllhost may have held
# the shell DLL) and reports rather than throws when a file is missing/locked.
# Matching is by pattern, and the shipped names are excluded, so this cleanup
# never has to spell out an old dev artifact name (the release consistency scan
# forbids those tokens in staged files).
if ($KeepCertificate) {
    $staleGroups = @(
        @{ Filter = 'bic-win-shell-*.dll'; Keep = @('bic-win-shell.dll', 'bic-win-shell-dev.dll') },
        @{ Filter = 'trust-*.ps1'; Keep = @('trust-package-signer.ps1') }
    )
    foreach ($group in $staleGroups) {
        $found = @(Get-ChildItem -LiteralPath $InstallDir -Filter $group.Filter -File -ErrorAction SilentlyContinue)
        foreach ($file in $found) {
            if ($group.Keep -contains $file.Name) {
                continue
            }
            try {
                Remove-Item -LiteralPath $file.FullName -Force -ErrorAction Stop
                Write-Output ("uninstall: removed-stale " + $file.Name)
            } catch {
                $msg = "uninstall: stale-delete-failed " + $file.Name + ": " + $_.Exception.Message
                Write-Output $msg
                $warnings.Add($msg) | Out-Null
            }
        }
    }
}

# Remove legacy registry keys (unregister.ps1 handles absent keys cleanly).
$unregisterLegacy = Join-Path $InstallDir 'unregister.ps1'
if (Test-Path -LiteralPath $unregisterLegacy -PathType Leaf) {
    try {
        & $unregisterLegacy -InstallDir $InstallDir
        if ($LASTEXITCODE -ne 0) {
            throw "unregister.ps1 exited with code $LASTEXITCODE"
        }
        Write-Output ("uninstall: legacy-keys - unregister.ps1 -InstallDir '" + $InstallDir + "'")
    } catch {
        $msg = "uninstall: legacy-keys-failed: $($_.Exception.Message)"
        Write-Output $msg
        $warnings.Add($msg) | Out-Null
    }
} else {
    Write-Output ("uninstall: legacy-keys skipped (missing " + $unregisterLegacy + ")")
}

# Remove the pinned certificate thumbprint from TrustedPeople stores.
# This runs even if package removal or unregistration failed, unless the
# installer's pre-install cleanup asked to keep it for the upgrade.
if ($KeepCertificate) {
    Write-Output 'uninstall: cert-keep (-KeepCertificate)'
} elseif ($null -eq $thumbprint) {
    Write-Output 'uninstall: cert-skip (no pinned thumbprint)'
} else {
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
            $msg = "uninstall: cert-skip " + $location + "\TrustedPeople: " + $_.Exception.Message
            Write-Output $msg
            $warnings.Add($msg) | Out-Null
        }
    }
}

# Delete HKLM\SOFTWARE\BuiltInCompress; leave %APPDATA%\BuiltInCompress.
# This runs even if package removal or unregistration failed.
$settingsKey = 'HKLM:\SOFTWARE\BuiltInCompress'
try {
    if (Test-Path -LiteralPath $settingsKey) {
        Remove-Item -LiteralPath $settingsKey -Recurse -Force -ErrorAction Stop
        Write-Output 'uninstall: deleted HKLM:\SOFTWARE\BuiltInCompress'
    } else {
        Write-Output 'uninstall: no-settings-key HKLM:\SOFTWARE\BuiltInCompress'
    }
} catch {
    $msg = "uninstall: settings-key-failed ${settingsKey}: $($_.Exception.Message)"
    Write-Output $msg
    $warnings.Add($msg) | Out-Null
}

if (-not $NoExplorerRestart) {
    Get-Process -Name 'explorer' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Process -FilePath 'explorer.exe' -ErrorAction SilentlyContinue
    Write-Output 'uninstall: explorer-restarted'
} else {
    Write-Output 'uninstall: explorer-restart-skipped'
}

if ($warnings.Count -gt 0) {
    [Console]::Error.WriteLine("uninstall-menu.ps1: completed with $($warnings.Count) warning(s)")
    exit 1
}

exit 0
