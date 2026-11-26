# Removes exactly the Built-in Compress sparse package; no other package is touched.
# Windows PowerShell 5.1 compatible; no modules and no source-tree mutation.
# -PackageName must be BuiltInCompress for this installer; -Preview emits the
# exact command and performs no removal.
param(
    [ValidateNotNullOrEmpty()]
    [ValidateSet('BuiltInCompress')]
    [string]$PackageName = 'BuiltInCompress',

    [switch]$Preview
)

$ErrorActionPreference = 'Stop'

# Defense in depth: even if the ValidateSet attribute were removed by a future
# caller, this script must never remove an unrelated user package.
if (-not [string]::Equals($PackageName, 'BuiltInCompress', [System.StringComparison]::Ordinal)) {
    throw "unregister-sparse.ps1: refusing to unregister '$PackageName'; only BuiltInCompress is allowed."
}

function Quote-Literal {
    param([Parameter(Mandatory = $true)][string]$Value)
    return "'" + $Value.Replace("'", "''") + "'"
}

$previewCommand = 'Remove-AppxPackage -Package ' + (Quote-Literal $PackageName)

if (-not $Preview) {
    Remove-AppxPackage -Package $PackageName
    exit 0
}

Write-Output $previewCommand
exit 0
