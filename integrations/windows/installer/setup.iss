; Inno Setup 6 script for the M3b sparse-package installer (R1).
; Consumes only a prebuilt ..\staging\ directory prepared by the build host:
; no repository source file is copied or modified by this installer.
; Build: iscc.exe installer\setup.iss  (iscc.exe is absent on this host, R13).
#define AppName "Built-in Compress"
#define AppId "BuiltInCompress"
#define AppVersion "0.1.0"
#define Staging "..\staging"
; sign.ps1 writes the signed package to a sibling of staging so MakeAppx cannot
; pack a previous run's .msix into the next one.
#define PackageDir "..\output"

[Setup]
AppName={#AppName}
AppId={#AppId}
AppVersion={#AppVersion}
DefaultDirName={autopf}\Built-in Compress
DefaultGroupName={#AppName}
PrivilegesRequired=admin
OutputDir=..\output
OutputBaseFilename=BuiltInCompress-setup
Compression=lzma
SolidCompression=yes
WizardStyle=modern
UninstallDisplayName={#AppName} (sparse package)

[Files]
; Cargo emits bic_win_shell.dll, but the stamped manifest pins hyphenated names.
; Stage the copy-rename via DestName; this never touches a source file.
Source: {#Staging}\bic-gui.exe; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\bic_win_shell.dll; DestDir: {app}; DestName: bic-win-shell-0.1.0-dev1.dll; Flags: ignoreversion
Source: {#Staging}\bic_win_shell.dll; DestDir: {app}; DestName: bic-win-shell.dll; Flags: ignoreversion
Source: {#PackageDir}\BuiltInCompress.msix; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\AppxManifest.xml; DestDir: {app}; Flags: ignoreversion
; Preserve the manifest's Assets\ directory casing exactly (sparse package logo).
Source: {#Staging}\Assets\storelogo.png; DestDir: {app}\Assets; Flags: ignoreversion
Source: {#Staging}\Assets\Square150x150Logo.png; DestDir: {app}\Assets; Flags: ignoreversion
Source: {#Staging}\Assets\Square44x44Logo.png; DestDir: {app}\Assets; Flags: ignoreversion
; Staged copies of the registration scripts (M3a rollback path included).
Source: {#Staging}\register.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\unregister.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\register-sparse.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\unregister-sparse.ps1; DestDir: {app}; Flags: ignoreversion
; Trust the dev signer before Add-AppxPackage runs on a fresh device.
Source: {#Staging}\trust-dev-cert.ps1; DestDir: {app}; Flags: ignoreversion

[Run]
; R3: elevated install removes the legacy M3a verbs, then registers sparse.
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\unregister.ps1"" -InstallDir ""{app}"""; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Removing legacy menu verbs"
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\trust-dev-cert.ps1"" -Package ""{app}\BuiltInCompress.msix"""; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Trusting dev signing certificate"
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\register-sparse.ps1"" -Manifest ""{app}\BuiltInCompress.msix"" -ExternalLocation ""{app}"""; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Registering sparse package"

[UninstallRun]
; Uninstall reverses both registrations and leaves no package or legacy verb.
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\unregister-sparse.ps1"" -PackageName BuiltInCompress"; WorkingDir: "{app}"; Flags: runhidden
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\unregister.ps1"" -InstallDir ""{app}"""; WorkingDir: "{app}"; Flags: runhidden
