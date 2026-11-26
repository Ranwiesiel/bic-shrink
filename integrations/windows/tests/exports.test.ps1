# Offline PE export-table test for the release surrogate DLL.
# Windows PowerShell 5.1 only; parses the export directory directly, no dumpbin.
$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..\..\..'))
# Cargo emits underscores for crate `bic-win-shell`; the manifest's
# `bic-win-shell.dll` is the packaged/installed name produced by Task 6.
$dllPath = Join-Path $repoRoot 'target\release\bic_win_shell.dll'
if (-not (Test-Path -LiteralPath $dllPath -PathType Leaf)) {
    $packagedName = Join-Path $repoRoot 'target\release\bic-win-shell.dll'
    if (Test-Path -LiteralPath $packagedName -PathType Leaf) { $dllPath = $packagedName }
}

$failures = New-Object 'System.Collections.Generic.List[string]'
function Add-Failure {
    param([string]$Message)
    $script:failures.Add($Message)
}

function Read-U16 {
    param([byte[]]$Bytes, [int]$Offset)
    if ($Offset -lt 0 -or $Offset + 2 -gt $Bytes.Length) { throw "U16 read out of bounds at $Offset" }
    return [System.BitConverter]::ToUInt16($Bytes, $Offset)
}

function Read-U32 {
    param([byte[]]$Bytes, [int]$Offset)
    if ($Offset -lt 0 -or $Offset + 4 -gt $Bytes.Length) { throw "U32 read out of bounds at $Offset" }
    return [System.BitConverter]::ToUInt32($Bytes, $Offset)
}

function Get-RvaOffset {
    param([byte[]]$Bytes, [object[]]$Sections, [long]$Rva)
    foreach ($section in $Sections) {
        $span = [Math]::Max($section.VirtualSize, $section.RawSize)
        if ($Rva -ge $section.VirtualAddress -and $Rva -lt ($section.VirtualAddress + $span)) {
            $offset = [long]$section.RawPtr + ($Rva - $section.VirtualAddress)
            if ($offset -lt 0 -or $offset -ge $Bytes.Length) { throw "RVA 0x$('{0:X}' -f $Rva) maps outside the file" }
            return [int]$offset
        }
    }
    throw "RVA 0x$('{0:X}' -f $Rva) is not inside any section"
}

function Read-CString {
    param([byte[]]$Bytes, [int]$Offset)
    $buffer = New-Object 'System.Collections.Generic.List[byte]'
    $cursor = $Offset
    while ($cursor -lt $Bytes.Length -and $Bytes[$cursor] -ne 0) {
        [void]$buffer.Add($Bytes[$cursor])
        $cursor++
    }
    if ($cursor -ge $Bytes.Length) { throw "unterminated export name at $Offset" }
    return [System.Text.Encoding]::ASCII.GetString($buffer.ToArray())
}

try {
    if (-not (Test-Path -LiteralPath $dllPath -PathType Leaf)) {
        throw "release DLL not found at $dllPath (build it with cargo build --release -p bic-win-shell)"
    }
    $bytes = [System.IO.File]::ReadAllBytes($dllPath)
    if ($bytes.Length -lt 64 -or $bytes[0] -ne 0x4D -or $bytes[1] -ne 0x5A) {
        throw "not a PE image: missing MZ header in $dllPath"
    }

    $pe = [int](Read-U32 $bytes 0x3C)
    if ($pe + 24 -gt $bytes.Length -or $bytes[$pe] -ne 0x50 -or $bytes[$pe + 1] -ne 0x45) {
        throw "missing PE signature at 0x$('{0:X}' -f $pe)"
    }
    $sectionCount = [int](Read-U16 $bytes ($pe + 6))
    $optionalSize = [int](Read-U16 $bytes ($pe + 20))
    $optional = $pe + 24
    $magic = [int](Read-U16 $bytes $optional)
    if ($magic -eq 0x20B) {
        $dataDirectories = $optional + 112  # PE32+
    } elseif ($magic -eq 0x10B) {
        $dataDirectories = $optional + 96   # PE32
    } else {
        throw "unsupported optional header magic 0x$('{0:X}' -f $magic)"
    }

    $exportRva = [long](Read-U32 $bytes $dataDirectories)
    $exportSize = [long](Read-U32 $bytes ($dataDirectories + 4))
    if ($exportRva -eq 0 -or $exportSize -eq 0) {
        throw 'PE image has no export directory'
    }

    $sections = @()
    $sectionTable = $optional + $optionalSize
    for ($i = 0; $i -lt $sectionCount; $i++) {
        $base = $sectionTable + ($i * 40)
        $sections += [pscustomobject]@{
            VirtualSize   = [long](Read-U32 $bytes ($base + 8))
            VirtualAddress = [long](Read-U32 $bytes ($base + 12))
            RawSize        = [long](Read-U32 $bytes ($base + 16))
            RawPtr         = [long](Read-U32 $bytes ($base + 20))
        }
    }

    $exportOffset = Get-RvaOffset $bytes $sections $exportRva
    $nameCount = [int](Read-U32 $bytes ($exportOffset + 24))
    $namesRva = [long](Read-U32 $bytes ($exportOffset + 32))
    $namesOffset = Get-RvaOffset $bytes $sections $namesRva
    $names = New-Object 'System.Collections.Generic.List[string]'
    for ($i = 0; $i -lt $nameCount; $i++) {
        $nameRva = [long](Read-U32 $bytes ($namesOffset + ($i * 4)))
        $nameOffset = Get-RvaOffset $bytes $sections $nameRva
        [void]$names.Add((Read-CString $bytes $nameOffset))
    }

    foreach ($required in @('DllGetClassObject', 'DllCanUnloadNow')) {
        if ($names -cnotcontains $required) {
            Add-Failure "FAIL [exports]: required export <$required> is absent; found: $($names -join ', ')"
        }
    }
    if ($failures.Count -eq 0) {
        Write-Host "PASS: PE export table contains DllGetClassObject and DllCanUnloadNow ($nameCount named exports)"
    }
} catch {
    Add-Failure "FAIL [exception]: $_"
}

if ($failures.Count -gt 0) {
    foreach ($failure in $failures) { Write-Host $failure }
    exit 1
}
exit 0
