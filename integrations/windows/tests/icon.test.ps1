param(
    [string]$Binary = 'target\release\bic-gui.exe'
)

$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$iconPath = [System.IO.Path]::GetFullPath((Join-Path $scriptDir '..\assets\bic.ico'))
$binaryPath = [System.IO.Path]::GetFullPath($Binary)

function Write-Fail {
    param([string]$Message)
    Write-Host "FAIL: $Message"
}

try {
    Add-Type -AssemblyName System.Drawing
} catch {
    Write-Fail "could not load System.Drawing: $_"
    exit 1
}

try {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class BicIconResourceNative
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr LoadLibraryEx(string lpFileName, IntPtr hFile, uint dwFlags);

    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool FreeLibrary(IntPtr hModule);

    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr LoadImage(IntPtr hInst, IntPtr name, uint type, int cx, int cy, uint flags);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool DestroyIcon(IntPtr hIcon);
}
'@
} catch {
    Write-Fail "could not compile P/Invoke helpers: $_"
    exit 1
}

# Check 1: the committed ICO asset must exist and expose a 32x32 frame.
if (-not (Test-Path -LiteralPath $iconPath -PathType Leaf)) {
    Write-Fail "ICO asset not found at $iconPath"
    exit 1
}
try {
    $icon = [System.Drawing.Icon]::new($iconPath)
    $width = $icon.Width
    $height = $icon.Height
    $icon.Dispose()
} catch {
    Write-Fail "ICO at $iconPath could not be loaded: $_"
    exit 1
}
if ($width -ne 32) {
    Write-Fail "expected a 32x32 icon frame in $iconPath, got $($width)x$($height)"
    exit 1
}

# Check 2: the executable can be opened as a data file (LOAD_LIBRARY_AS_DATAFILE).
$module = [BicIconResourceNative]::LoadLibraryEx($binaryPath, [IntPtr]::Zero, 0x00000002)
if ($module -eq [IntPtr]::Zero) {
    $err = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
    Write-Fail "LoadLibraryEx(LOAD_LIBRARY_AS_DATAFILE) failed for $binaryPath (Win32 error $err)"
    exit 1
}

# Check 3: resource 101 resolves as an icon (MAKEINTRESOURCE(101), IMAGE_ICON).
$hicon = [BicIconResourceNative]::LoadImage($module, [IntPtr]101, 1, 0, 0, 0)
$resolved = ($hicon -ne [IntPtr]::Zero)
if (-not $resolved) {
    $err = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
    Write-Fail "LoadImage could not resolve icon resource 101 in $binaryPath (Win32 error $err)"
}
if ($hicon -ne [IntPtr]::Zero) {
    [void][BicIconResourceNative]::DestroyIcon($hicon)
}
[void][BicIconResourceNative]::FreeLibrary($module)
if (-not $resolved) {
    exit 1
}

Write-Host "PASS: $iconPath loads at 32x32 and resource 101 resolves from $binaryPath"
exit 0
