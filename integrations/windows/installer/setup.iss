; Inno Setup 6 script for the M3b sparse-package installer (R1).
; Consumes only a prebuilt ..\staging\ directory prepared by the build host:
; no repository source file is copied or modified by this installer.
; Build: iscc.exe installer\setup.iss  (iscc.exe is absent on this host, R13).
#define AppName "Built-in Compress"
#define AppId "BuiltInCompress"
; AppVersion comes from Cargo.toml via `cargo xtask release-version`; do not
; edit version.iss by hand.
#include "version.iss"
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
ArchitecturesInstallIn64BitMode=x64compatible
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
Source: {#Staging}\bic.exe; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\bic_win_shell.dll; DestDir: {app}; DestName: bic-win-shell.dll; Flags: ignoreversion
Source: {#Staging}\bic_win_shell.dll; DestDir: {app}; DestName: bic-win-shell-dev.dll; Flags: ignoreversion
Source: {#PackageDir}\BuiltInCompress.msix; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\AppxManifest.xml; DestDir: {app}; Flags: ignoreversion
; Preserve the manifest's Assets\ directory casing exactly (sparse package logo).
Source: {#Staging}\Assets\storelogo.png; DestDir: {app}\Assets; Flags: ignoreversion
Source: {#Staging}\Assets\Square150x150Logo.png; DestDir: {app}\Assets; Flags: ignoreversion
Source: {#Staging}\Assets\Square44x44Logo.png; DestDir: {app}\Assets; Flags: ignoreversion
; Staged copies of the registration and installer scripts.
Source: {#Staging}\register.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\unregister.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\register-sparse.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\unregister-sparse.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\trust-package-signer.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\install-menu.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\uninstall-menu.ps1; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\expected-signer.txt; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\THIRD-PARTY-NOTICES.txt; DestDir: {app}; Flags: ignoreversion
Source: {#Staging}\LICENSE; DestDir: {app}; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Built-in Compress"; Filename: "{app}\bic-gui.exe"

[Run]
; Cleanup previous registration, then trust the signer and install the menu.
; Trust is gated by consent; install-menu always runs so a declined consent
; falls back to the legacy registry menu (keeping the product usable).
; -KeepCertificate: an upgrade must not remove trust the user already granted;
; only a real uninstall removes the pinned certificate.
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\uninstall-menu.ps1"" -InstallDir ""{app}"" -PackageName BuiltInCompress -ExpectedSignerFile ""{app}\expected-signer.txt"" -NoExplorerRestart -KeepCertificate"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Removing previous Built-in Compress registration"
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\trust-package-signer.ps1"" -Package ""{app}\BuiltInCompress.msix"" -ExpectedSignerFile ""{app}\expected-signer.txt"""; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Trusting package signing certificate"; Check: TrustConsent
; install-menu.ps1 restarts Explorer: open Explorer windows close.
; A silent install has no consent page and no one to dismiss a dialog, so it
; runs with -Quiet (fallback explanation goes to the log) instead.
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\install-menu.ps1"" -InstallDir ""{app}"" -Package ""{app}\BuiltInCompress.msix"" -ExpectedSignerFile ""{app}\expected-signer.txt"" -Quiet"; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Installing Built-in Compress menu"; Check: IsSilentInstall
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\install-menu.ps1"" -InstallDir ""{app}"" -Package ""{app}\BuiltInCompress.msix"" -ExpectedSignerFile ""{app}\expected-signer.txt"""; WorkingDir: "{app}"; Flags: runhidden; StatusMsg: "Installing Built-in Compress menu"; Check: IsInteractiveInstall

[UninstallRun]
; Uninstall reverses package registration, legacy keys, and pinned certificate trust.
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\uninstall-menu.ps1"" -InstallDir ""{app}"" -PackageName BuiltInCompress -ExpectedSignerFile ""{app}\expected-signer.txt"""; WorkingDir: "{app}"; Flags: runhidden

[Code]
var
  TrustPage: TInputOptionWizardPage;

procedure InitializeWizard;
begin
  TrustPage := CreateInputOptionPage(wpSelectDir,
    'Publisher certificate',
    'Self-signed publisher',
    'This installer will trust a self-signed certificate for Built-in Compress on this PC.' + #13#10 +
    'Subject: CN=Ronggo' + #13#10 +
    'Thumbprint: 834A05506F3367EBA20B3096AD9DA5DB6374CA58' + #13#10 + #13#10 +
    'Installing also restarts Explorer so the new menu appears; open Explorer windows will close.',
    False, False);
  TrustPage.Add('Trust the Built-in Compress signing certificate on this PC');
  // Pre-checked by product decision: the certificate is pinned by thumbprint
  // and the user can still clear the box.
  TrustPage.Values[0] := True;
end;

function TrustConsent: Boolean;
begin
  Result := TrustPage.Values[0];
end;

function IsSilentInstall: Boolean;
begin
  Result := WizardSilent();
end;

function IsInteractiveInstall: Boolean;
begin
  Result := not WizardSilent();
end;
