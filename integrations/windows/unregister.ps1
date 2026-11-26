# Unregisters the legacy "Built-in Compress" shell menu created by register.ps1.
# Windows PowerShell 5.1 compatible; no modules and no external dependencies.
param(
    [Parameter(Mandatory = $true)]
    [string]$InstallDir,

    # When supplied, emit a UTF-16LE .reg file and touch no registry at all.
    [ValidateNotNullOrEmpty()]
    [string]$RegFile
)

$ErrorActionPreference = 'Stop'

# -InstallDir is mandatory for symmetry with register.ps1, but is deliberately
# not validated: cleanup must work after an uninstall removed bic-gui.exe.

$parentPath = 'SOFTWARE\Classes\*\shell\BuiltInCompress'
$childrenRoot = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell'

# Exactly the five keys created by register.ps1; no sibling or parent key.
$keys = @(
    $parentPath
    ($childrenRoot + '\Bic500kb')
    ($childrenRoot + '\Bic1mb')
    ($childrenRoot + '\Bic2mb')
    ($childrenRoot + '\BicCustom')
)

function Test-PathNotFoundError {
    param([Parameter(Mandatory = $true)][System.Management.Automation.ErrorRecord]$Record)

    $ex = $Record.Exception
    while ($null -ne $ex) {
        if ($ex -is [System.Management.Automation.ItemNotFoundException]) {
            return $true
        }
        $ex = $ex.InnerException
    }

    # Canonical PowerShell message for a missing provider path. Any other
    # failure (access denied, locked key, bad provider) must be rethrown.
    $message = $Record.Exception.Message
    return ($message.IndexOf('Cannot find path', [System.StringComparison]::OrdinalIgnoreCase) -ge 0)
}

if ($PSBoundParameters.ContainsKey('RegFile')) {
    # Offline seam: five deletion stubs only, never a [HKEY...] re-addition.
    $lines = New-Object 'System.Collections.Generic.List[string]'
    $lines.Add('Windows Registry Editor Version 5.00')
    foreach ($key in $keys) {
        $lines.Add('[-HKEY_LOCAL_MACHINE\' + $key + ']')
    }
    Set-Content -LiteralPath $RegFile -Value $lines.ToArray() -Encoding Unicode
} else {
    # -LiteralPath is essential: the '*' in BuiltInCompress's parent segment is
    # a literal key name, and -Path would expand it to every sibling under shell.
    foreach ($key in $keys) {
        $fullPath = 'HKLM:\' + $key
        try {
            Remove-Item -LiteralPath $fullPath -Recurse -Force -ErrorAction Stop
        } catch {
            if (-not (Test-PathNotFoundError $_)) {
                throw
            }
            # Absent key is already the desired end state; continue with the rest.
        }
    }
}

exit 0
