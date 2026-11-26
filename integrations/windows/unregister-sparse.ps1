# Removes exactly the Built-in Compress sparse package; no other package is touched.
# Windows PowerShell 5.1 compatible; no modules and no source-tree mutation.
# -PackageName must be BuiltInCompress for this installer; -Preview emits the
# exact command and performs no removal.
param(
    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$PackageName,

    [switch]$Preview
)

$ErrorActionPreference = 'Stop'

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
