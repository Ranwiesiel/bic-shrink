# Registers the legacy "Built-in Compress" shell menu for bic-gui.exe.
# Windows PowerShell 5.1 compatible; no modules and no external dependencies.
param(
    [Parameter(Mandatory = $true)]
    [string]$InstallDir,

    # When supplied, emit a UTF-16LE .reg file and touch no registry at all.
    [ValidateNotNullOrEmpty()]
    [string]$RegFile
)

$ErrorActionPreference = 'Stop'

$exePath = Join-Path $InstallDir 'bic-gui.exe'
if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
    throw "register.ps1: '$exePath' does not exist; -InstallDir must contain bic-gui.exe."
}

function Escape-RegValue {
    param([Parameter(Mandatory = $true)][string]$Value)
    return $Value.Replace('\', '\\').Replace('"', '\"')
}

# Logical values (single backslashes, real quotes) are used for live registry
# writes; Escape-RegValue is applied only when rendering a .reg file.
$quotedExe = '"' + $exePath + '"'
$one = '"%1"'
$defaultName = '(Default)'

$parentPath = 'SOFTWARE\Classes\*\shell\BuiltInCompress'
$childrenRoot = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell'

# Ordered payload: parent first, then the four CommandStore children.
$keys = @(
    [pscustomobject]@{
        Path   = $parentPath
        Values = @(
            [pscustomobject]@{ Name = 'MUIVerb'; Value = 'Built-in Compress' }
            [pscustomobject]@{ Name = 'Icon'; Value = ($exePath + ',-101') }
            [pscustomobject]@{ Name = 'SubCommands'; Value = 'Bic500kb;Bic1mb;Bic2mb;BicCustom' }
            [pscustomobject]@{ Name = 'MultiSelectModel'; Value = 'Player' }
            [pscustomobject]@{ Name = 'AppliesTo'; Value = 'System.FileExtension:=.pdf OR System.FileExtension:=.jpg OR System.FileExtension:=.jpeg OR System.FileExtension:=.png OR System.FileExtension:=.webp' }
        )
    }
    [pscustomobject]@{
        Path   = ($childrenRoot + '\Bic500kb')
        Values = @(
            [pscustomobject]@{ Name = 'MUIVerb'; Value = 'To 500 KB' }
            [pscustomobject]@{ Name = $defaultName; Value = ($quotedExe + ' --preset 500k -- ' + $one) }
        )
    }
    [pscustomobject]@{
        Path   = ($childrenRoot + '\Bic1mb')
        Values = @(
            [pscustomobject]@{ Name = 'MUIVerb'; Value = 'To 1 MB' }
            [pscustomobject]@{ Name = $defaultName; Value = ($quotedExe + ' --preset 1m -- ' + $one) }
        )
    }
    [pscustomobject]@{
        Path   = ($childrenRoot + '\Bic2mb')
        Values = @(
            [pscustomobject]@{ Name = 'MUIVerb'; Value = 'To 2 MB' }
            [pscustomobject]@{ Name = $defaultName; Value = ($quotedExe + ' --preset 2m -- ' + $one) }
        )
    }
    [pscustomobject]@{
        Path   = ($childrenRoot + '\BicCustom')
        Values = @(
            [pscustomobject]@{ Name = 'MUIVerb'; Value = 'Custom…' }
            [pscustomobject]@{ Name = $defaultName; Value = ($quotedExe + ' ' + $one) }
        )
    }
)

if ($PSBoundParameters.ContainsKey('RegFile')) {
    # Offline seam: emit the exact same payload as a Windows Registry Editor 5.00 file.
    $lines = New-Object 'System.Collections.Generic.List[string]'
    $lines.Add('Windows Registry Editor Version 5.00')
    foreach ($key in $keys) {
        $lines.Add('')
        $lines.Add('[HKEY_LOCAL_MACHINE\' + $key.Path + ']')
        foreach ($value in $key.Values) {
            $escaped = Escape-RegValue $value.Value
            if ($value.Name -eq $defaultName) {
                $lines.Add('@="' + $escaped + '"')
            } else {
                $lines.Add('"' + $value.Name + '"="' + $escaped + '"')
            }
        }
    }
    Set-Content -LiteralPath $RegFile -Value $lines.ToArray() -Encoding Unicode
} else {
    # Live registration writes only the keys and values above under HKLM.
    foreach ($key in $keys) {
        $fullPath = 'HKLM:\' + $key.Path
        [void](New-Item -Path $fullPath -Force)
        foreach ($value in $key.Values) {
            $name = if ($value.Name -eq $defaultName) { '(default)' } else { $value.Name }
            [void](New-ItemProperty -LiteralPath $fullPath -Name $name -Value $value.Value -PropertyType String -Force)
        }
    }
}

exit 0
