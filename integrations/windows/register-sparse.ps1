# Registers the signed sparse MSIX package for Built-in Compress.
# Windows PowerShell 5.1 compatible; no modules and no source-tree mutation.
#
# -Manifest is the signed .msix package path (passed to Add-AppxPackage -Path);
# -ExternalLocation is the install directory holding bic-gui.exe and the DLL.
# -Preview emits the exact command and performs no registration.
param(
    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$Manifest,

    [Parameter(Mandatory = $true)]
    [ValidateNotNullOrEmpty()]
    [string]$ExternalLocation,

    [switch]$Preview
)

$ErrorActionPreference = 'Stop'

if (-not (Test-Path -LiteralPath $Manifest -PathType Leaf)) {
    throw "register-sparse.ps1: package '$Manifest' does not exist."
}
if (-not (Test-Path -LiteralPath $ExternalLocation -PathType Container)) {
    throw "register-sparse.ps1: external location '$ExternalLocation' does not exist."
}

function Quote-Literal {
    param([Parameter(Mandatory = $true)][string]$Value)
    return "'" + $Value.Replace("'", "''") + "'"
}

$previewCommand = 'Add-AppxPackage -Path ' + (Quote-Literal $Manifest) +
                  ' -ExternalLocation ' + (Quote-Literal $ExternalLocation)

if (-not $Preview) {
    Add-AppxPackage -Path $Manifest -ExternalLocation $ExternalLocation
    exit 0
}

Write-Output $previewCommand
exit 0
