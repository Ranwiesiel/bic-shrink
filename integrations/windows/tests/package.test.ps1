# Offline structural test for dev signing, sparse registration and the Inno Setup installer.
# Windows PowerShell 5.1 only; no modules, no live HKCR/HKLM writes, no package
# registration, no elevated operations and no signing tools are required.
$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$windowsDir = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..'))
$failures = New-Object 'System.Collections.Generic.List[string]'
$tempRoot = $null

function Add-Failure {
    param([string]$Message)
    $script:failures.Add($Message)
}

function Assert-Contains {
    param([string]$Text, [string]$Expected, [string]$Label)
    if ($Text.IndexOf($Expected, [System.StringComparison]::Ordinal) -lt 0) {
        Add-Failure "FAIL [$Label]: missing exact substring <$Expected>"
    }
}

function Assert-Absent {
    # Case-sensitive: the Assets\ casing is part of the manifest contract.
    param([string]$Text, [string]$Forbidden, [string]$Label)
    if ($Text.IndexOf($Forbidden, [System.StringComparison]::Ordinal) -ge 0) {
        Add-Failure "FAIL [$Label]: forbidden substring <$Forbidden> is present"
    }
}

# Live cmdlets must never be called from a -Preview invocation. These shadows
# abort the test if the scripts accidentally fall through to a live call.
function Add-AppxPackage {
    param([string]$Path, [string]$ExternalLocation)
    throw 'LIVE CALL: Add-AppxPackage'
}
function Remove-AppxPackage {
    param([string]$Package)
    throw 'LIVE CALL: Remove-AppxPackage'
}

function Read-Source {
    param([string]$RelativePath, [bool]$Required = $true)
    $path = Join-Path $windowsDir $RelativePath
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        if ($Required) { Add-Failure "FAIL [file]: missing $RelativePath" }
        return $null
    }
    return [System.IO.File]::ReadAllText($path)
}

try {
    # --- 1. Every new PowerShell file parses cleanly under PS 5.1 -------------
    foreach ($relative in @('sign.ps1', 'register-sparse.ps1', 'unregister-sparse.ps1', 'tests\package.test.ps1')) {
        $path = Join-Path $windowsDir $relative
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
            Add-Failure "FAIL [parse]: $relative does not exist"
            continue
        }
        $tokens = $null
        $parseErrors = $null
        [void][System.Management.Automation.Language.Parser]::ParseFile($path, [ref]$tokens, [ref]$parseErrors)
        if ($null -eq $parseErrors -or $parseErrors.Count -ne 0) {
            $first = if ($parseErrors -and $parseErrors.Count -gt 0) { $parseErrors[0].Message } else { 'unknown' }
            Add-Failure "FAIL [parse]: $relative has parse errors: $first"
        }
    }

    # --- 2. sign.ps1: subject match, no secret logging, required tool commands -
    $sign = Read-Source 'sign.ps1'
    if ($null -ne $sign) {
        Assert-Contains $sign '$cert.Subject' 'sign subject check'
        Assert-Contains $sign '$publisher' 'sign manifest publisher'
        Assert-Contains $sign 'OrdinalIgnoreCase' 'sign exact subject comparison'
        Assert-Contains $sign 'throw' 'sign subject mismatch throws'
        Assert-Contains $sign 'CN=Ronggo' 'sign dev certificate subject'
        Assert-Contains $sign 'New-SelfSignedCertificate' 'sign dev cert creation'
        Assert-Contains $sign 'MakeAppx pack /o /nv' 'sign MakeAppx invocation'
        Assert-Contains $sign 'SignTool sign /fd SHA256 /a' 'sign SignTool invocation'
        Assert-Contains $sign 'Cert:\CurrentUser\TrustedPeople' 'sign dev cert trust store'
        Assert-Contains $sign 'BIC_PFX_PASSWORD' 'sign password env var'
        Assert-Contains $sign 'SmartScreen' 'sign SmartScreen limitation'
        Assert-Contains $sign 'release certificate' 'sign release certificate gate'

        # No output/error statement may mention the secret value, its real
        # variable ($pfxSecret), or its env var ($env:... / BIC_PFX_PASSWORD).
        $secretPattern = '(?i)\$pfxSecret|\$pfxPassword|\$password|\$env:|BIC_PFX_PASSWORD|PasswordEnvVar'
        $outputLines = @($sign -split '\r?\n' | Where-Object {
            $_ -match '(?i)\bWrite-Host\b|\bWrite-Output\b|\bWrite-Warning\b|\bWrite-Verbose\b|\bWrite-Error\b|\bWrite-Information\b|\bthrow\b|\[Console\]::Write'
        })
        foreach ($line in $outputLines) {
            if ($line -match $secretPattern) {
                Add-Failure "FAIL [secret logging]: output/error statement mentions the secret: <$line>"
            }
        }
        # Second, case-sensitive literal gate for the common echo forms.
        foreach ($echo in @(
            'Write-Host $password',
            'Write-Host $pfxPassword',
            'Write-Host $pfxSecret',
            'Write-Output $password',
            'Write-Output $pfxPassword',
            'Write-Output $pfxSecret',
            'Write-Host $env:',
            'Write-Output $env:'
        )) {
            Assert-Absent $sign $echo 'sign secret echo'
        }
    }

    # --- 3. Sparse registration scripts: preview is exact and inert ----------
    $register = Read-Source 'register-sparse.ps1'
    if ($null -ne $register) {
        Assert-Contains $register 'Add-AppxPackage' 'register live cmdlet'
        Assert-Contains $register 'if (-not $Preview)' 'register preview gate'
        Assert-Contains $register 'ExternalLocation' 'register external location'
    }
    $unregister = Read-Source 'unregister-sparse.ps1'
    if ($null -ne $unregister) {
        Assert-Contains $unregister 'Remove-AppxPackage' 'unregister live cmdlet'
        Assert-Contains $unregister 'if (-not $Preview)' 'unregister preview gate'
        Assert-Contains $unregister 'BuiltInCompress' 'unregister package name'
    }

    $tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-package-test-' + [guid]::NewGuid().ToString('N'))
    [void](New-Item -ItemType Directory -Path $tempRoot -Force)
    # Deliberately include a space and a non-BMP character to exercise quoting.
    $external = Join-Path $tempRoot 'Bic 🚀 x64'
    [void](New-Item -ItemType Directory -Path $external -Force)
    $package = Join-Path $tempRoot 'BuiltInCompress.msix'
    [System.IO.File]::WriteAllBytes($package, [byte[]]@())

    $registerScript = Join-Path $windowsDir 'register-sparse.ps1'
    $unregisterScript = Join-Path $windowsDir 'unregister-sparse.ps1'

    $expectedAdd = "Add-AppxPackage -Path '$package' -ExternalLocation '$external'"
    $expectedRemove = "Remove-AppxPackage -Package 'BuiltInCompress'"

    $registerOutput = ''
    $unregisterOutput = ''
    try {
        $registerOutput = (@(& $registerScript -Manifest $package -ExternalLocation $external -Preview 2>&1) | ForEach-Object { $_.ToString() }) -join "`n"
    } catch {
        Add-Failure "FAIL [register preview invocation]: $_"
    }
    try {
        $unregisterOutput = (@(& $unregisterScript -PackageName 'BuiltInCompress' -Preview 2>&1) | ForEach-Object { $_.ToString() }) -join "`n"
    } catch {
        Add-Failure "FAIL [unregister preview invocation]: $_"
    }

    Assert-Contains $registerOutput $expectedAdd 'preview Add-AppxPackage command'
    Assert-Contains $unregisterOutput $expectedRemove 'preview Remove-AppxPackage command'
    Assert-Absent $registerOutput 'LIVE CALL' 'no live Add-AppxPackage in preview'
    Assert-Absent $unregisterOutput 'LIVE CALL' 'no live Remove-AppxPackage in preview'

    # --- 4. setup.iss: M3a transition, rename staging, Assets casing ----------
    $iss = Read-Source 'installer\setup.iss'
    if ($null -ne $iss) {
        Assert-Contains $iss 'unregister.ps1' 'installer M3a unregister invocation'
        Assert-Contains $iss 'register-sparse.ps1' 'installer sparse registration'
        Assert-Contains $iss 'unregister-sparse.ps1' 'installer sparse removal'
        Assert-Contains $iss 'PrivilegesRequired=admin' 'installer elevation'
        # Cargo emits underscores; the manifest pins hyphens. Installer renames.
        Assert-Contains $iss 'bic_win_shell.dll' 'installer cargo DLL name'
        Assert-Contains $iss 'bic-win-shell-0.1.0-dev1.dll' 'installer dev DLL DestName'
        Assert-Contains $iss 'bic-win-shell.dll' 'installer release DLL DestName'
        Assert-Contains $iss 'DestName:' 'installer staged copy-rename'
        Assert-Contains $iss 'AppxManifest.xml' 'installer staged manifest'
        # Manifest references Assets\... with a backslash: preserve exact casing.
        Assert-Contains $iss 'Assets\' 'installer Assets directory casing'
        Assert-Absent $iss 'assets\' 'installer lowercase assets path'

        # No source-tree mutation or external copy commands: staged artifacts only.
        foreach ($forbidden in @('robocopy', 'xcopy', 'Copy-Item', 'Set-Content', 'Set-Item', 'Move-Item', 'Rename-Item', 'reg add')) {
            Assert-Absent $iss $forbidden 'installer source mutation'
        }
        Assert-Absent $iss 'Source: ..\..\' 'installer must use staged artifacts only'
        Assert-Absent $iss 'Source: integrations' 'installer must use staged artifacts only'
    }

    # --- 5. README documents operator recovery and release gates -------------
    $readme = Read-Source 'README.md'
    if ($null -ne $readme) {
        Assert-Contains $readme 'Stop-Process -Name explorer -Force' 'README Explorer restart'
        Assert-Contains $readme 'taskkill /f /im dllhost.exe' 'README dllhost recovery'
        Assert-Contains $readme 'MakeAppx.exe' 'README MakeAppx prerequisite'
        Assert-Contains $readme 'SignTool.exe' 'README SignTool prerequisite'
        Assert-Contains $readme 'iscc.exe' 'README Inno prerequisite'
        Assert-Contains $readme 'SmartScreen' 'README SmartScreen limitation'
        Assert-Contains $readme 'BIC_APP_MANIFEST' 'README identity override'
        Assert-Contains $readme '--publisher' 'README release stamping gate'
    }
} catch {
    Add-Failure "FAIL [exception]: $_"
} finally {
    if ($tempRoot -and (Test-Path -LiteralPath $tempRoot -PathType Container)) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}

if ($failures.Count -gt 0) {
    foreach ($failure in $failures) { Write-Host $failure }
    exit 1
}
Write-Host 'PASS: package scripts parse, preview commands are exact and inert, installer uses staged artifacts only'
exit 0
