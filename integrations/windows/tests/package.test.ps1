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
    foreach ($relative in @(
        'sign.ps1',
        'register-sparse.ps1',
        'unregister-sparse.ps1',
        'new-release-cert.ps1',
        'trust-package-signer.ps1',
        'install-menu.ps1',
        'uninstall-menu.ps1',
        'tests\package.test.ps1',
        'tests\trust-signer.test.ps1',
        'tests\install-menu.test.ps1'
    )) {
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
        Assert-Contains $sign 'Remove-Item -LiteralPath $pfxFile -Force' 'sign generated dev pfx cleanup'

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

    # --- 2b. sign.ps1 -Preview: defaults, sibling output, containment guard ---
    # -Preview resolves defaults and prints tool commands without a cert, a
    # store import, or an SDK tool invocation, so it is safe on this host.
    $signScript = Join-Path $windowsDir 'sign.ps1'
    $previewStaging = Join-Path $windowsDir 'staging'
    $previewDefaultOutput = Join-Path (Join-Path (Split-Path -Parent $previewStaging) 'output') 'BuiltInCompress.msix'
    $previewOutput = ''
    try {
        $previewOutput = (@(& $signScript -Mode dev -Preview 2>&1) | ForEach-Object { $_.ToString() }) -join "`n"
    } catch {
        Add-Failure "FAIL [sign preview invocation]: $_"
    }
    Assert-Contains $previewOutput ("MakeAppx pack /o /nv /d '{0}' /p '{1}'" -f $previewStaging, $previewDefaultOutput) 'sign default pack command uses sibling output'
    Assert-Contains $previewOutput "SignTool sign /fd SHA256 /a" 'sign preview sign command'
    Assert-Absent $previewOutput "$previewStaging\" 'sign preview does not write into staging'

    $insideSource = Join-Path $previewStaging 'BuiltInCompress.msix'
    $guardThrew = $false
    try {
        [void](@(& $signScript -Mode dev -Output $insideSource -Preview 2>&1))
    } catch {
        $guardThrew = $true
    }
    if (-not $guardThrew) {
        Add-Failure 'FAIL [sign output guard]: -Output inside -SourceDir was accepted'
    }

    # --- 2c. Release signer trust: pinning script and expected identity -------
    $trustSigner = Read-Source 'trust-package-signer.ps1'
    if ($null -ne $trustSigner) {
        Assert-Contains $trustSigner 'LocalMachine\TrustedPeople' 'trust signer TrustedPeople store'
        Assert-Contains $trustSigner 'Thumbprint' 'trust signer thumbprint pin'
        Assert-Absent $trustSigner 'AuthRoot' 'trust signer must not touch AuthRoot'
        Assert-Absent $trustSigner 'Cert:\Root' 'trust signer must not touch Root store'
    }
    $expectedSignerPath = Join-Path $windowsDir 'expected-signer.txt'
    if (-not (Test-Path -LiteralPath $expectedSignerPath -PathType Leaf)) {
        Add-Failure 'FAIL [expected-signer]: integrations/windows/expected-signer.txt does not exist'
    } else {
        $expectedSignerLines = @([System.IO.File]::ReadAllLines($expectedSignerPath))
        $line1 = if ($expectedSignerLines.Count -gt 0) { $expectedSignerLines[0].TrimEnd("`r", "`n") } else { '' }
        $line2 = if ($expectedSignerLines.Count -gt 1) { $expectedSignerLines[1].TrimEnd("`r", "`n") } else { '' }
        if ($line1 -notmatch '^subject=CN=Ronggo$') {
            Add-Failure "FAIL [expected-signer subject]: line 1 <$line1> does not match ^subject=CN=Ronggo$"
        }
        if ($line2 -notmatch '^sha1=[0-9A-Fa-f]{40}$') {
            Add-Failure "FAIL [expected-signer thumbprint]: line 2 <$line2> does not match ^sha1=[0-9A-Fa-f]{40}$"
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
        Assert-Contains $unregister "[ValidateSet('BuiltInCompress')]" 'unregister ValidateSet'
        Assert-Contains $unregister "[string]::Equals(`$PackageName, 'BuiltInCompress'" 'unregister hard guard'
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

    # -PackageName defaults to BuiltInCompress and an arbitrary name is refused.
    $unregisterDefaultOutput = ''
    try {
        $unregisterDefaultOutput = (@(& $unregisterScript -Preview 2>&1) | ForEach-Object { $_.ToString() }) -join "`n"
    } catch {
        Add-Failure "FAIL [unregister default preview invocation]: $_"
    }
    Assert-Contains $unregisterDefaultOutput $expectedRemove 'preview default Remove-AppxPackage command'
    Assert-Absent $unregisterDefaultOutput 'LIVE CALL' 'no live call in default preview'

    $badNameRejected = $false
    try {
        [void](@(& $unregisterScript -PackageName 'SomeOtherPackage' -Preview 2>&1))
    } catch {
        $badNameRejected = $true
    }
    if (-not $badNameRejected) {
        Add-Failure 'FAIL [unregister package guard]: arbitrary package name was accepted'
    }

    # --- 4. setup.iss: M3a transition, rename staging, Assets casing ----------
    $iss = Read-Source 'installer\setup.iss'
    if ($null -ne $iss) {
        Assert-Contains $iss '#include "version.iss"' 'installer version include'
        Assert-Contains $iss 'Source: {#Staging}\register.ps1; DestDir: {app};' 'installer stages register.ps1'
        Assert-Contains $iss 'Source: {#Staging}\register-sparse.ps1; DestDir: {app};' 'installer stages register-sparse.ps1'
        Assert-Contains $iss 'Source: {#Staging}\unregister-sparse.ps1; DestDir: {app};' 'installer stages unregister-sparse.ps1'
        Assert-Contains $iss 'Source: {#Staging}\install-menu.ps1; DestDir: {app};' 'installer stages install-menu.ps1'
        Assert-Contains $iss 'Source: {#Staging}\uninstall-menu.ps1; DestDir: {app};' 'installer stages uninstall-menu.ps1'
        Assert-Contains $iss 'Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\trust-package-signer.ps1"" -Package ""{app}\BuiltInCompress.msix"" -ExpectedSignerFile ""{app}\expected-signer.txt"""; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Trusting package signing certificate"; Check: TrustConsent' 'installer Run trusts signer gated by consent'
        Assert-Contains $iss 'Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\install-menu.ps1""' 'installer Run invokes install-menu'
        Assert-Contains $iss 'Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\uninstall-menu.ps1""' 'installer Run/UninstallRun invokes uninstall-menu'
        $installMenuRunLine = ($iss -split "`n" | Where-Object { $_ -match 'install-menu\.ps1' -and $_ -match 'StatusMsg: "Installing Built-in Compress menu"' } | Select-Object -First 1)
        if ($null -eq $installMenuRunLine) {
            Add-Failure 'FAIL [install-menu run line]: could not find install-menu.ps1 Run line'
        } elseif ($installMenuRunLine.IndexOf('Check: TrustConsent', [System.StringComparison]::Ordinal) -ge 0) {
            Add-Failure 'FAIL [install-menu consent gate]: install-menu Run line must not be gated by TrustConsent'
        }
        $trustRunLine = ($iss -split "`n" | Where-Object { $_ -match 'trust-package-signer\.ps1' -and $_ -match 'StatusMsg: "Trusting package signing certificate"' } | Select-Object -First 1)
        if ($null -eq $trustRunLine) {
            Add-Failure 'FAIL [trust run line]: could not find trust-package-signer.ps1 Run line'
        } elseif ($trustRunLine.IndexOf('Check: TrustConsent', [System.StringComparison]::Ordinal) -lt 0) {
            Add-Failure 'FAIL [trust consent gate]: trust-package-signer.ps1 Run line must be gated by TrustConsent'
        }
        Assert-Contains $iss 'trust-package-signer.ps1' 'installer signer trust script'
        Assert-Contains $iss 'expected-signer.txt' 'installer expected signer file'
        Assert-Contains $iss 'THIRD-PARTY-NOTICES.txt' 'installer third-party notices'
        Assert-Contains $iss 'Source: {#Staging}\LICENSE; DestDir: {app};' 'installer stages LICENSE'
        Assert-Contains $iss 'TrustConsent' 'installer trust consent gate'
        Assert-Contains $iss 'TrustPage.Values[0] := True' 'installer consent defaults checked'
        Assert-Contains $iss 'bic.exe' 'installer bic.exe staged'
        Assert-Contains $iss 'PrivilegesRequired=admin' 'installer elevation'
        # Cargo emits underscores; the manifest pins hyphens. Installer renames.
        Assert-Contains $iss 'bic_win_shell.dll' 'installer cargo DLL name'
        Assert-Contains $iss 'DestName: bic-win-shell.dll' 'installer version-free release DLL DestName'
        Assert-Contains $iss 'DestName: bic-win-shell-dev.dll' 'installer version-free dev DLL DestName'
        Assert-Absent $iss 'Source: {#Staging}\bic-win-shell-0.1.0-dev1.dll' 'installer stale versioned DLL name'
        # 0.x leftovers are deleted by the post-unregister cleanup in
        # uninstall-menu.ps1, not by [InstallDelete] during the file copy.
        Assert-Absent $iss '[InstallDelete]' 'installer no early file delete'
        Assert-Contains $iss 'DestName:' 'installer staged copy-rename'
        Assert-Contains $iss 'AppxManifest.xml' 'installer staged manifest'
        Assert-Contains $iss '{#PackageDir}\BuiltInCompress.msix' 'installer signed package from sibling output'
        # Manifest references Assets\... with a backslash: preserve exact casing.
        Assert-Contains $iss 'Assets\' 'installer Assets directory casing'
        Assert-Absent $iss 'assets\' 'installer lowercase assets path'
        Assert-Absent $iss 'trust-dev-cert' 'installer no trust-dev-cert'
        Assert-Contains $iss '-NoExplorerRestart -KeepCertificate' 'installer cleanup keeps certificate and skips explorer restart'
        # Silent installs run install-menu.ps1 with -Quiet; interactive ones
        # keep the visible fallback dialog.
        Assert-Contains $iss 'StatusMsg: "Installing Built-in Compress menu"; Check: IsSilentInstall' 'installer silent install path'
        Assert-Contains $iss '-ExpectedSignerFile ""{app}\expected-signer.txt"" -Quiet"; WorkingDir: "{app}"; Flags: runhidden' 'installer silent install passes -Quiet'
        Assert-Contains $iss 'StatusMsg: "Installing Built-in Compress menu"; Check: IsInteractiveInstall' 'installer interactive install path'
        Assert-Contains $iss 'Result := WizardSilent();' 'installer silent detection'
    }

    $uninstallMenu = Read-Source 'uninstall-menu.ps1'
    if ($null -ne $uninstallMenu) {
        Assert-Contains $uninstallMenu "Filter = 'bic-win-shell-*.dll'" 'cleanup removes stale versioned DLL by pattern'
        Assert-Contains $uninstallMenu "Filter = 'trust-*.ps1'" 'cleanup removes old dev trust script by pattern'
        Assert-Absent $uninstallMenu 'bic-win-shell-0.1.0-dev1.dll' 'cleanup does not spell out the stale DLL name'
        Assert-Absent $uninstallMenu 'trust-dev-cert' 'cleanup does not spell out the dev trust script name'
        Assert-Contains $uninstallMenu 'if ($KeepCertificate)' 'cleanup gated to install-time cleanup'

        # No source-tree mutation or external copy commands: staged artifacts only.
        foreach ($forbidden in @('robocopy', 'xcopy', 'Copy-Item', 'Set-Content', 'Set-Item', 'Move-Item', 'Rename-Item', 'reg add')) {
            Assert-Absent $iss $forbidden 'installer source mutation'
        }
        Assert-Absent $iss 'Source: ..\..\' 'installer must use staged artifacts only'
        Assert-Absent $iss 'Source: integrations' 'installer must use staged artifacts only'
    }

    # --- 4b. Stamped manifest pins the x64 package architecture --------------
    # The payload is x64-only, so an architecture-neutral identity would let the
    # sparse package register on an arm64 device whose shell DLL cannot load.
    $stampedManifest = Join-Path $tempRoot 'AppxManifest.xml'
    Push-Location ([System.IO.Path]::GetFullPath((Join-Path $scriptDir '..\..\..')))
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
    $previousEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $stampOutput = (& cargo xtask stamp-manifest --mode dev --out $stampedManifest 2>&1 | ForEach-Object { $_.ToString() }) -join "`n"
    $ErrorActionPreference = $previousEap
    Pop-Location
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $stampedManifest -PathType Leaf)) {
        Add-Failure "FAIL [stamp-manifest architecture check]: exit $LASTEXITCODE`n$stampOutput"
    } else {
        $stampedText = [System.IO.File]::ReadAllText($stampedManifest)
        Assert-Contains $stampedText 'ProcessorArchitecture="x64"' 'stamped manifest architecture'
        Assert-Absent $stampedText 'ProcessorArchitecture="neutral"' 'stamped manifest neutral architecture'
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
        Assert-Contains $readme 'stamp-msix-identity' 'README GUI identity stamping gate'
        Assert-Contains $readme '-MakeAppxPath' 'README MakeAppx tool override'
        Assert-Contains $readme '-SignToolPath' 'README SignTool tool override'
        Assert-Contains $readme 'output\BuiltInCompress.msix' 'README sibling package output'

        # The release override must point at the generated identity resource,
        # never at the Appx manifest stamped for MakeAppx.
        $overrideLine = @($readme -split '\r?\n' | Where-Object { $_ -match 'BIC_APP_MANIFEST\s*=' } | Select-Object -First 1) -join ''
        if ($overrideLine -match 'AppxManifest\.xml') {
            Add-Failure 'FAIL [README identity override]: BIC_APP_MANIFEST points at the Appx manifest'
        }
        if ($overrideLine -notmatch 'identity\\app\.manifest') {
            Add-Failure 'FAIL [README identity override]: BIC_APP_MANIFEST does not point at the stamped identity resource'
        }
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
