# Installs / upgrades the Built-in Compress shell integration.
# Windows PowerShell 5.1 compatible; no modules and no source-tree mutation.
#
# Order: stop bic-gui; register sparse package (upgrade/downgrade aware);
# on any failure fall back to legacy register.ps1. Writes MenuMode under
# HKLM\SOFTWARE\BuiltInCompress. -Preview prints the plan and exits before any
# live call.
param(
    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$InstallDir,

    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$Package,

    [string]$ExpectedSignerFile,

    [switch]$Preview,
    [switch]$NoExplorerRestart,
    [switch]$SimulateRegistrationFailure,
    # Silent installer runs: log the fallback explanation instead of showing
    # a modal dialog that nobody can dismiss.
    [switch]$Quiet
)

$ErrorActionPreference = 'Stop'

function Write-Plan {
    param([string]$Message)
    Write-Output $Message
}

function Get-ExpectedSignerThumbprint {
    param([string]$Path)
    # Presence/parse guard: fail clearly naming the missing file.
    if ([string]::IsNullOrEmpty($Path) -or -not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "install-menu.ps1: expected signer file not found: $Path (expected-signer.txt)"
    }
    $lines = @(Get-Content -LiteralPath $Path -ErrorAction Stop | ForEach-Object { $_.Trim() } | Where-Object { $_ -ne '' })
    $thumbprint = $null
    foreach ($line in $lines) {
        if ($line -match '^sha1=([0-9A-Fa-f]{40})$') { $thumbprint = $Matches[1].ToUpperInvariant() }
    }
    if ([string]::IsNullOrEmpty($thumbprint)) {
        throw "install-menu.ps1: could not parse sha1= from expected signer file: $Path (expected-signer.txt)"
    }
    return $thumbprint
}

function Get-PackageVersionFromManifest {
    param([string]$Dir)
    $manifestPath = Join-Path $Dir 'AppxManifest.xml'
    if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) {
        return $null
    }
    try {
        [xml]$xml = Get-Content -LiteralPath $manifestPath -Raw -ErrorAction Stop
        $ns = New-Object System.Xml.XmlNamespaceManager($xml.NameTable)
        $ns.AddNamespace('ns', 'http://schemas.microsoft.com/appx/manifest/foundation/windows10')
        $node = $xml.SelectSingleNode('/ns:Package/ns:Identity', $ns)
        if ($null -ne $node) {
            $v = $node.GetAttribute('Version')
            if (-not [string]::IsNullOrEmpty($v)) { return [Version]$v }
        }
    } catch {
        return $null
    }
    return $null
}

function Set-MenuMode {
    param([string]$Mode)
    $keyPath = 'HKLM:\SOFTWARE\BuiltInCompress'
    if (-not (Test-Path -LiteralPath $keyPath)) {
        [void](New-Item -Path $keyPath -Force)
    }
    [void](New-ItemProperty -LiteralPath $keyPath -Name 'MenuMode' -Value $Mode -PropertyType String -Force)
}

# Validate expected signer file up front (clear message naming the missing file).
# This runs even in -Preview so misconfiguration is caught early.
$null = Get-ExpectedSignerThumbprint -Path $ExpectedSignerFile

$registerSparse = Join-Path $InstallDir 'register-sparse.ps1'
$registerLegacy = Join-Path $InstallDir 'register.ps1'

if ($Preview) {
    Write-Plan 'install: stop bic-gui'
    if ($SimulateRegistrationFailure) {
        Write-Plan ("install: package (skipped: simulated registration failure) - register-sparse.ps1 -Manifest '" + $Package + "' -ExternalLocation '" + $InstallDir + "'")
        Write-Plan ("install: legacy-fallback (chosen) - register.ps1 -InstallDir '" + $InstallDir + "'")
    } else {
        Write-Plan ("install: package - register-sparse.ps1 -Manifest '" + $Package + "' -ExternalLocation '" + $InstallDir + "'")
        Write-Plan ("install: legacy-fallback (available if package registration fails) - register.ps1 -InstallDir '" + $InstallDir + "'")
    }
    Write-Plan 'install: menu-mode sparse|legacy under HKLM:\SOFTWARE\BuiltInCompress'
    if (-not $NoExplorerRestart) {
        Write-Plan 'install: restart-explorer once'
    } else {
        Write-Plan 'install: restart-explorer skipped (-NoExplorerRestart)'
    }
    exit 0
}

# --- Live path ---------------------------------------------------------------
# Stop bic-gui processes. Stop-Process is asynchronous, so wait (bounded) for
# each process to exit before touching the package or its files.
Get-Process -Name 'bic-gui' -ErrorAction SilentlyContinue | ForEach-Object {
    try {
        Stop-Process -Id $_.Id -Force -ErrorAction Stop
        Wait-Process -Id $_.Id -Timeout 10 -ErrorAction SilentlyContinue
    } catch { }
}

$mode = 'legacy'
$registered = $false
$registrationError = $null

if (-not $SimulateRegistrationFailure) {
    try {
        $installed = Get-AppxPackage -Name 'BuiltInCompress' -ErrorAction SilentlyContinue | Select-Object -First 1
        $newVersion = Get-PackageVersionFromManifest -Dir $InstallDir
        $doDowngrade = $false
        if ($null -ne $installed -and $null -ne $installed.Version -and $null -ne $newVersion) {
            try {
                $installedVersion = [Version]$installed.Version
                # §4.3: lower OR equal deregisters first; only a strictly
                # higher installed version takes the in-place add path.
                if ($installedVersion -ge $newVersion) { $doDowngrade = $true }
            } catch {
                # If version parsing fails, prefer the safe in-place add attempt.
                $doDowngrade = $false
            }
        }

        if ($doDowngrade) {
            Remove-AppxPackage -Package $installed.PackageFullName
        }

        & $registerSparse -Manifest $Package -ExternalLocation $InstallDir
        if ($LASTEXITCODE -ne 0) {
            throw "register-sparse.ps1 exited with code $LASTEXITCODE"
        }
        $mode = 'sparse'
        $registered = $true
    } catch {
        $registered = $false
        $registrationError = $_.Exception.Message
    }
}

if (-not $registered) {
    # Legacy fallback on any failure (or simulated failure).
    & $registerLegacy -InstallDir $InstallDir
    if ($LASTEXITCODE -ne 0) {
        throw "install-menu.ps1: legacy fallback register.ps1 failed with code $LASTEXITCODE"
    }
    $mode = 'legacy'

    # The interactive installer runs this script with runhidden, so stdout is
    # not visible: explain the fallback in a dialog the user can actually see.
    # A silent install has nobody to dismiss it, so it logs instead.
    $detail = if ($registrationError) {
        $registrationError
    } elseif ($SimulateRegistrationFailure) {
        'registration was simulated to fail'
    } else {
        'registration failed'
    }
    $explanation = "The modern Built-in Compress menu could not be registered, so the legacy menu was installed instead. You will find it under 'Show more options' (Shift+F10 or right-click > Show more options). Details: $detail"
    if ($Quiet) {
        Write-Output ("install: legacy-fallback - " + $explanation)
    } else {
        try {
            Add-Type -AssemblyName System.Windows.Forms -ErrorAction Stop
            [void][System.Windows.Forms.MessageBox]::Show(
                $explanation,
                'Built-in Compress',
                [System.Windows.Forms.MessageBoxButtons]::OK,
                [System.Windows.Forms.MessageBoxIcon]::Information)
        } catch {
            Write-Output ("install: legacy-fallback message failed: " + $_.Exception.Message)
        }
    }
}

Set-MenuMode -Mode $mode
Write-Output ("install: menu-mode={0}" -f $mode)

if (-not $NoExplorerRestart) {
    # Restart Explorer once so the shell picks up the new registration.
    Get-Process -Name 'explorer' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Process -FilePath 'explorer.exe' -ErrorAction SilentlyContinue
    Write-Output 'install: explorer-restarted'
} else {
    Write-Output 'install: explorer-restart-skipped'
}

exit 0
