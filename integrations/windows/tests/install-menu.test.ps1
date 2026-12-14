# Offline test for install-menu.ps1 / uninstall-menu.ps1.
# Windows PowerShell 5.1 only; no modules. Must not perform live registry,
# package, or certificate writes.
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
    if ($Text.IndexOf($Expected, [System.StringComparison]::OrdinalIgnoreCase) -lt 0) {
        Add-Failure "FAIL [$Label]: missing expected substring <$Expected> in output:`n$Text"
    }
}

function Assert-NotContains {
    param([string]$Text, [string]$Forbidden, [string]$Label)
    if ($Text.IndexOf($Forbidden, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
        Add-Failure "FAIL [$Label]: forbidden substring <$Forbidden> present in output:`n$Text"
    }
}

# NOTE: LIVE CALL shadows are injected inside the child-process wrapper below
# (Add-AppxPackage, Remove-AppxPackage, Stop-Process, New-Item,
# New-ItemProperty, Remove-Item, Remove-ItemProperty) so -Preview is proven inert.

function Invoke-ScriptWithShadows {
    param(
        [string]$ScriptPath,
        [string[]]$Arguments
    )
    # Run in a child process so script exit does not terminate the test host.
    # The wrapper defines the same LIVE CALL shadows before invoking the target.
    $wrapper = Join-Path $script:tempRoot ('wrapper-' + [guid]::NewGuid().ToString('N') + '.ps1')
    $shadowBlock = "function Add-AppxPackage { param([string]`$Path,[string]`$ExternalLocation) throw 'LIVE CALL: Add-AppxPackage' }`r`n" +
        "function Remove-AppxPackage { param([string]`$Package) throw 'LIVE CALL: Remove-AppxPackage' }`r`n" +
        "function Stop-Process { [CmdletBinding()] param([Parameter(ValueFromRemainingArguments=`$true)]`$Rest) throw 'LIVE CALL: Stop-Process' }`r`n" +
        "function New-Item { [CmdletBinding()] param([Parameter(ValueFromRemainingArguments=`$true)]`$Rest) throw 'LIVE CALL: New-Item' }`r`n" +
        "function New-ItemProperty { [CmdletBinding()] param([Parameter(ValueFromRemainingArguments=`$true)]`$Rest) throw 'LIVE CALL: New-ItemProperty' }`r`n" +
        "function Remove-Item { [CmdletBinding()] param([Parameter(ValueFromRemainingArguments=`$true)]`$Rest) throw 'LIVE CALL: Remove-Item' }`r`n" +
        "function Remove-ItemProperty { [CmdletBinding()] param([Parameter(ValueFromRemainingArguments=`$true)]`$Rest) throw 'LIVE CALL: Remove-ItemProperty' }`r`n"
    $argTokens = @()
    foreach ($a in $Arguments) {
        if ($a -match '^-[A-Za-z][A-Za-z0-9]*$') {
            $argTokens += $a
        } else {
            $argTokens += "'" + $a.Replace("'", "''") + "'"
        }
    }
    $argList = $argTokens -join ' '
    $content = $shadowBlock + "& '" + $ScriptPath.Replace("'", "''") + "' " + $argList + "`r`nexit `$LASTEXITCODE`r`n"
    [System.IO.File]::WriteAllText($wrapper, $content, [System.Text.Encoding]::Unicode)
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = (& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $wrapper 2>&1 | ForEach-Object { $_.ToString() }) -join "`n"
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prev
    }
    return @{ Output = $output; ExitCode = $code }
}

try {
    $tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-install-menu-test-' + [guid]::NewGuid().ToString('N'))
    [void][System.IO.Directory]::CreateDirectory($tempRoot)

    $installScript = Join-Path $windowsDir 'install-menu.ps1'
    $uninstallScript = Join-Path $windowsDir 'uninstall-menu.ps1'

    foreach ($s in @($installScript, $uninstallScript)) {
        if (-not (Test-Path -LiteralPath $s -PathType Leaf)) {
            Add-Failure "FAIL [missing]: $(Split-Path -Leaf $s) does not exist at $s"
        }
    }

    # Fake install dir with a bic-gui.exe and a fake package / expected signer.
    $fakeInstall = Join-Path $tempRoot 'install'
    [void][System.IO.Directory]::CreateDirectory($fakeInstall)
    [System.IO.File]::WriteAllText((Join-Path $fakeInstall 'bic-gui.exe'), '', [System.Text.Encoding]::ASCII)
    $fakePackage = Join-Path $tempRoot 'BuiltInCompress.msix'
    [System.IO.File]::WriteAllBytes($fakePackage, [byte[]]@())
    $expectedSigner = Join-Path $windowsDir 'expected-signer.txt'

    if ((Test-Path -LiteralPath $installScript -PathType Leaf) -and (Test-Path -LiteralPath $uninstallScript -PathType Leaf)) {
        # Case 1: install-menu.ps1 -Preview with a fake install dir prints the plan and exits 0.
        $r1 = Invoke-ScriptWithShadows -ScriptPath $installScript -Arguments @('-InstallDir', $fakeInstall, '-Package', $fakePackage, '-ExpectedSignerFile', $expectedSigner, '-Preview')
        if ($r1.ExitCode -ne 0) { Add-Failure "FAIL [install preview exit]: expected 0, got $($r1.ExitCode). Output:`n$($r1.Output)" }
        Assert-Contains $r1.Output 'install: stop bic-gui' 'install preview stop'
        Assert-Contains $r1.Output 'install: package' 'install preview package'
        Assert-Contains $r1.Output 'install: legacy-fallback' 'install preview legacy-fallback'
        Assert-NotContains $r1.Output 'LIVE CALL' 'install preview no live call'

        # Case 2: install-menu.ps1 -Preview -SimulateRegistrationFailure prints legacy-fallback as chosen path and exits 0.
        $r2 = Invoke-ScriptWithShadows -ScriptPath $installScript -Arguments @('-InstallDir', $fakeInstall, '-Package', $fakePackage, '-ExpectedSignerFile', $expectedSigner, '-Preview', '-SimulateRegistrationFailure')
        if ($r2.ExitCode -ne 0) { Add-Failure "FAIL [install simulate exit]: expected 0, got $($r2.ExitCode). Output:`n$($r2.Output)" }
        Assert-Contains $r2.Output 'install: legacy-fallback' 'install simulate legacy-fallback'
        Assert-NotContains $r2.Output 'LIVE CALL' 'install simulate no live call'

        # Case 3: uninstall-menu.ps1 -Preview with no package present prints no-package and legacy-keys and exits 0.
        # Use a package name that is guaranteed not to be registered on this host.
        $r3 = Invoke-ScriptWithShadows -ScriptPath $uninstallScript -Arguments @('-InstallDir', $fakeInstall, '-PackageName', 'BuiltInCompress__NoSuchPackage__', '-ExpectedSignerFile', $expectedSigner, '-Preview')
        if ($r3.ExitCode -ne 0) { Add-Failure "FAIL [uninstall preview exit]: expected 0, got $($r3.ExitCode). Output:`n$($r3.Output)" }
        Assert-Contains $r3.Output 'uninstall: no-package' 'uninstall preview no-package'
        Assert-Contains $r3.Output 'uninstall: legacy-keys' 'uninstall preview legacy-keys'
        Assert-NotContains $r3.Output 'LIVE CALL' 'uninstall preview no live call'

        # Case 3b: -KeepCertificate keeps trust during the installer's upgrade cleanup.
        $r3b = Invoke-ScriptWithShadows -ScriptPath $uninstallScript -Arguments @('-InstallDir', $fakeInstall, '-PackageName', 'BuiltInCompress__NoSuchPackage__', '-ExpectedSignerFile', $expectedSigner, '-Preview', '-KeepCertificate')
        if ($r3b.ExitCode -ne 0) { Add-Failure "FAIL [uninstall keep-cert exit]: expected 0, got $($r3b.ExitCode). Output:`n$($r3b.Output)" }
        Assert-Contains $r3b.Output 'uninstall: cert-keep' 'uninstall preview keep certificate'
        Assert-NotContains $r3b.Output 'cert-thumbprint' 'uninstall preview keep certificate skips removal'

        # Case 3c: a missing signer file warns and skips certificate removal
        # instead of aborting the uninstall; the rest of the cleanup continues.
        $missingSigner = Join-Path $tempRoot 'missing-expected-signer.txt'
        $r3c = Invoke-ScriptWithShadows -ScriptPath $uninstallScript -Arguments @('-InstallDir', $fakeInstall, '-PackageName', 'BuiltInCompress__NoSuchPackage__', '-ExpectedSignerFile', $missingSigner, '-NoExplorerRestart')
        Assert-Contains $r3c.Output 'uninstall: cert-skip (expected signer unavailable)' 'uninstall missing signer warns'
        Assert-Contains $r3c.Output 'HKLM:\SOFTWARE\BuiltInCompress' 'uninstall missing signer continues past parse'
        if ($r3c.ExitCode -ne 1) { Add-Failure "FAIL [uninstall missing signer exit]: expected 1 (warning), got $($r3c.ExitCode). Output:`n$($r3c.Output)" }

        # Case 4: install-menu.ps1 without -ExpectedSignerFile exits non-zero naming the missing file.
        $r4 = Invoke-ScriptWithShadows -ScriptPath $installScript -Arguments @('-InstallDir', $fakeInstall, '-Package', $fakePackage, '-Preview')
        if ($r4.ExitCode -eq 0) { Add-Failure "FAIL [install missing signer exit]: expected non-zero, got 0. Output:`n$($r4.Output)" }
        Assert-Contains $r4.Output 'expected-signer' 'install missing signer names file'

        # Case 5: install-menu.ps1 never trusts a dev certificate. (uninstall-menu.ps1
        # only names trust-dev-cert.ps1 to delete the 0.x leftover.)
        $installText = [System.IO.File]::ReadAllText($installScript)
        if ($installText.IndexOf('trust-dev-cert', [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            Add-Failure "FAIL [no trust-dev-cert]: install-menu.ps1 contains 'trust-dev-cert'"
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
Write-Host 'PASS: install-menu/uninstall-menu preview plan, fallback, missing-signer guard, no trust-dev-cert'
exit 0
