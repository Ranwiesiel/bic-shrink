# Offline structural test for register.ps1 and unregister.ps1 (Windows PowerShell 5.1, no modules).
# It drives the -RegFile seam only: no live HKCR/HKLM writes are performed.
$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$registerScript = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..\register.ps1'))

# Install path deliberately contains a space and non-BMP Unicode.
$install = 'D:\Bic 🚀'
$exePath = Join-Path $install 'bic-gui.exe'
$regFile = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-registration-{0}.reg' -f [guid]::NewGuid().ToString('N'))
$unregRegFile = $null

$failures = New-Object 'System.Collections.Generic.List[string]'
$createdDir = $false
$createdExe = $false

function Assert-Contains {
    param([string]$Text, [string]$Expected, [string]$Label)
    if ($Text.IndexOf($Expected, [System.StringComparison]::Ordinal) -lt 0) {
        $script:failures.Add("FAIL [$Label]: missing exact substring <$Expected>")
    }
}

function Assert-Count {
    param([string]$Text, [string]$Expected, [int]$Wanted, [string]$Label)
    $actual = [regex]::Matches($Text, [regex]::Escape($Expected)).Count
    if ($actual -ne $Wanted) {
        $script:failures.Add("FAIL [$Label]: expected $Wanted occurrence(s) of <$Expected>, found $actual")
    }
}

try {
    # register.ps1 validates that <InstallDir>\bic-gui.exe exists. Create a
    # throwaway stub at the exact literal path used by the assertions.
    if (-not (Test-Path -LiteralPath $install -PathType Container)) {
        [void](New-Item -Path $install -ItemType Directory -Force)
        $createdDir = $true
    }
    if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
        [System.IO.File]::WriteAllBytes($exePath, [byte[]]@())
        $createdExe = $true
    }

    $global:LASTEXITCODE = 0
    & $registerScript -InstallDir $install -RegFile $regFile
    if ($LASTEXITCODE -ne 0) {
        $script:failures.Add("FAIL [exit code]: register.ps1 exited with $LASTEXITCODE")
    }
    if (-not (Test-Path -LiteralPath $regFile -PathType Leaf)) {
        throw "register.ps1 did not create the .reg file at $regFile"
    }

    $content = Get-Content -LiteralPath $regFile -Encoding Unicode -Raw

    # Header must be first.
    if (-not $content.StartsWith('Windows Registry Editor Version 5.00', [System.StringComparison]::Ordinal)) {
        $script:failures.Add('FAIL [header]: .reg does not start with "Windows Registry Editor Version 5.00"')
    }

    $parentLines = @(
        '[HKEY_LOCAL_MACHINE\SOFTWARE\Classes\*\shell\BuiltInCompress]'
        '"MUIVerb"="Built-in Compress"'
        '"Icon"="D:\\Bic 🚀\\bic-gui.exe,-101"'
        '"SubCommands"="Bic500kb;Bic1mb;Bic2mb;BicCustom"'
        '"MultiSelectModel"="Player"'
        '"AppliesTo"="System.FileExtension:=.pdf OR System.FileExtension:=.jpg OR System.FileExtension:=.jpeg OR System.FileExtension:=.png OR System.FileExtension:=.webp"'
    )
    foreach ($line in $parentLines) {
        Assert-Contains $content $line 'parent payload'
        Assert-Count $content $line 1 'parent payload multiplicity'
    }

    $childKeys = @('Bic500kb', 'Bic1mb', 'Bic2mb', 'BicCustom')
    $childCommands = @(
        '@="\"D:\\Bic 🚀\\bic-gui.exe\" --preset 500k -- \"%1\""'
        '@="\"D:\\Bic 🚀\\bic-gui.exe\" --preset 1m -- \"%1\""'
        '@="\"D:\\Bic 🚀\\bic-gui.exe\" --preset 2m -- \"%1\""'
        '@="\"D:\\Bic 🚀\\bic-gui.exe\" \"%1\""'
    )
    $childLabels = @(
        '"MUIVerb"="To 500 KB"'
        '"MUIVerb"="To 1 MB"'
        '"MUIVerb"="To 2 MB"'
        '"MUIVerb"="Custom…"'
    )

    Assert-Count $content '[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\' 4 'child key count'
    Assert-Count $content '"MUIVerb"=' 5 'total MUIVerb count'

    for ($i = 0; $i -lt $childKeys.Count; $i++) {
        $keyLine = '[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\' + $childKeys[$i] + ']'
        Assert-Contains $content $keyLine "child key $($childKeys[$i])"
        Assert-Count $content $keyLine 1 "child key $($childKeys[$i]) multiplicity"
        Assert-Contains $content $childCommands[$i] "child command $($childKeys[$i])"
        Assert-Count $content $childCommands[$i] 1 "child command $($childKeys[$i]) multiplicity"
        Assert-Contains $content $childLabels[$i] "child label $($childKeys[$i])"
        Assert-Count $content $childLabels[$i] 1 "child label $($childKeys[$i]) multiplicity"
    }

    # Value order is part of the contract.
    $orderedLines = @('Windows Registry Editor Version 5.00') + $parentLines
    for ($i = 0; $i -lt $childKeys.Count; $i++) {
        $orderedLines += '[HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\' + $childKeys[$i] + ']'
        $orderedLines += $childLabels[$i]
        $orderedLines += $childCommands[$i]
    }
    $cursor = 0
    foreach ($line in $orderedLines) {
        $at = $content.IndexOf($line, $cursor, [System.StringComparison]::Ordinal)
        if ($at -lt 0) {
            $script:failures.Add("FAIL [order]: <$line> is missing or out of order")
            $cursor = 0
        } else {
            $cursor = $at + $line.Length
        }
    }

    # Commands anchor on %1 only; no COM, package or file-copy machinery.
    if ($content.Contains('%*')) {
        $script:failures.Add('FAIL [argv]: command strings must use %1, never %*')
    }
    foreach ($token in @('CLSID', 'Appx', 'DllGetClassObject', 'copy', 'robocopy')) {
        if ($content.IndexOf($token, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
            $script:failures.Add("FAIL [forbidden token]: .reg content contains '$token'")
        }
    }

    # Unregistration: removal-only payload naming exactly the five M3a keys.
    # The install directory deliberately has no bic-gui.exe (already uninstalled).
    $unregisterScript = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..\unregister.ps1'))
    $uninstalledInstall = 'D:\already-uninstalled'
    $uninstalledExe = Join-Path $uninstalledInstall 'bic-gui.exe'
    if (Test-Path -LiteralPath $uninstalledExe -PathType Leaf) {
        $script:failures.Add("FAIL [unreg precondition]: '$uninstalledExe' exists; this path must be already uninstalled")
    }
    $unregRegFile = Join-Path ([System.IO.Path]::GetTempPath()) ('bic-unregistration-{0}.reg' -f [guid]::NewGuid().ToString('N'))

    $global:LASTEXITCODE = 0
    & $unregisterScript -InstallDir $uninstalledInstall -RegFile $unregRegFile
    if ($LASTEXITCODE -ne 0) {
        $script:failures.Add("FAIL [exit code]: unregister.ps1 exited with $LASTEXITCODE")
    }
    if (-not (Test-Path -LiteralPath $unregRegFile -PathType Leaf)) {
        throw "unregister.ps1 did not create the .reg file at $unregRegFile"
    }

    $unregContent = Get-Content -LiteralPath $unregRegFile -Encoding Unicode -Raw
    if (-not $unregContent.StartsWith('Windows Registry Editor Version 5.00', [System.StringComparison]::Ordinal)) {
        $script:failures.Add('FAIL [unreg header]: .reg does not start with "Windows Registry Editor Version 5.00"')
    }

    $removalStubs = @(
        '[-HKEY_LOCAL_MACHINE\SOFTWARE\Classes\*\shell\BuiltInCompress]'
        '[-HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic500kb]'
        '[-HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic1mb]'
        '[-HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\Bic2mb]'
        '[-HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell\BicCustom]'
    )
    foreach ($stub in $removalStubs) {
        Assert-Contains $unregContent $stub 'removal stub'
        Assert-Count $unregContent $stub 1 'removal stub multiplicity'
    }

    $unregLines = $unregContent -split '\r?\n'
    $bracketLines = @($unregLines | Where-Object { $_.StartsWith('[', [System.StringComparison]::Ordinal) })
    if ($bracketLines.Count -ne 5) {
        $script:failures.Add("FAIL [unreg key header count]: expected exactly 5 lines beginning with '[', found $($bracketLines.Count)")
    }
    foreach ($line in $bracketLines) {
        if ($removalStubs -cnotcontains $line) {
            $script:failures.Add("FAIL [unreg extra key header]: unexpected line <$line>")
        }
    }
    foreach ($line in $unregLines) {
        if ($line.StartsWith('[HKEY', [System.StringComparison]::Ordinal)) {
            $script:failures.Add("FAIL [unreg re-addition]: line begins with [HKEY <$line>")
        }
    }

    # Every non-blank line must be the header or one of the five stubs, so a
    # stray value line cannot pass the header/key-only assertions above.
    $allowedUnregLines = @('Windows Registry Editor Version 5.00') + $removalStubs
    foreach ($line in $unregLines) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        if ($allowedUnregLines -cnotcontains $line) {
            $script:failures.Add("FAIL [unreg stray line]: unexpected non-blank line <$line>")
        }
    }

    # Header first, then the five removals in the contracted order.
    $unregCursor = 0
    foreach ($line in (@('Windows Registry Editor Version 5.00') + $removalStubs)) {
        $at = $unregContent.IndexOf($line, $unregCursor, [System.StringComparison]::Ordinal)
        if ($at -lt 0) {
            $script:failures.Add("FAIL [unreg order]: <$line> is missing or out of order")
            $unregCursor = 0
        } else {
            $unregCursor = $at + $line.Length
        }
    }
} catch {
    $script:failures.Add("FAIL [exception]: $_")
} finally {
    if (Test-Path -LiteralPath $regFile -PathType Leaf) {
        Remove-Item -LiteralPath $regFile -Force
    }
    if ($unregRegFile -and (Test-Path -LiteralPath $unregRegFile -PathType Leaf)) {
        Remove-Item -LiteralPath $unregRegFile -Force
    }
    if ($createdExe -and (Test-Path -LiteralPath $exePath -PathType Leaf)) {
        Remove-Item -LiteralPath $exePath -Force
    }
    if ($createdDir -and (Test-Path -LiteralPath $install -PathType Container)) {
        Remove-Item -LiteralPath $install -Force
    }
}

if ($failures.Count -gt 0) {
    foreach ($failure in $failures) {
        Write-Host $failure
    }
    exit 1
}

Write-Host 'PASS: register.ps1 and unregister.ps1 emit the exact expected payloads via -RegFile'
exit 0
