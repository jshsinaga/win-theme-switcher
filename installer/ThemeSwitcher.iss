; Inno Setup 6 script for Theme Switcher.
;
; Built by scripts\package.ps1 (which passes /DAppVersion=<version> and /DSourceDir=<dir>).
; Per-user install: no administrator rights, no UAC, files under
; %LOCALAPPDATA%\Programs\Theme Switcher, registered in Settings > Apps (HKCU uninstall key).
;
; The "Start Theme Switcher when I sign in" task (checked by default) writes the same HKCU Run
; value the app itself uses (com.wintheme.switcher = "<exe>" --hidden). The app reads the real
; Windows state on start, so its Settings switch shows it correctly and stays in control.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\target\x86_64-pc-windows-msvc\release"
#endif

#define AppName "Theme Switcher"
#define AppExeName "win-theme-switcher.exe"
#define AppPublisher "The Shop"
#define AppURL "https://github.com/jshsinaga/win-theme-switcher"
#define AppCopyright "Copyright (c) 2026 The Shop"
; Write this from both [Registry] and [Code] so an in-app change is cleaned up too.
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"
#define RunValueName "com.wintheme.switcher"
#define AppDataDir "{userappdata}\win-theme-switcher"

[Setup]
; Stable AppId: upgrades and uninstalls find the previous install through it. Never change it.
AppId={{768C7B74-B8B5-4569-83E6-DDA3E3A74F48}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}/issues
AppUpdatesURL={#AppURL}/releases
AppCopyright={#AppCopyright}
VersionInfoVersion={#AppVersion}
VersionInfoProductVersion={#AppVersion}
VersionInfoTextVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoCompany={#AppPublisher}
VersionInfoDescription=Setup for {#AppName}
VersionInfoCopyright={#AppCopyright}
DefaultDirName={localappdata}\Programs\Theme Switcher
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
AllowNoIcons=yes
; Per-user install, never elevated.
PrivilegesRequired=lowest
; 64-bit Windows 10/11 (and Windows 11 on ARM running the x64 build under emulation).
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; The app stays in the tray when its window closes, so Inno's Restart Manager cannot close it.
; [Code] (PrepareToInstall) and [UninstallRun] stop it with taskkill instead.
CloseApplications=no
RestartApplications=no
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName}
LicenseFile=..\LICENSE
OutputDir=..\target\dist
OutputBaseFilename=ThemeSwitcher-Setup-{#AppVersion}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
UsePreviousAppDir=yes
UsePreviousTasks=yes
UsePreviousSetupType=yes
UsePreviousLanguage=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "autostart"; Description: "Start Theme Switcher when I sign in"; GroupDescription: "Startup:"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; Comment: "Switch Windows between Light and Dark mode"
Name: "{userdesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "{#RunValueName}"; ValueData: """{app}\{#AppExeName}"" --hidden"; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Stop the tray app before its files are removed. Harmless if it is not running.
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM {#AppExeName}"; Flags: runhidden; RunOnceId: "StopThemeSwitcher"

[Code]
var
  RemoveUserData: Boolean;

function InitializeUninstall(): Boolean;
begin
  Result := True;
  RemoveUserData := False;
  // Silent uninstalls run during upgrades: keep the user's settings and log then.
  if not UninstallSilent then
    RemoveUserData := MsgBox(
      'Also remove your Theme Switcher settings and log?' + #13#10 +
      ExpandConstant('{#AppDataDir}'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    // Remove the Run value even if the user enabled start-with-Windows inside the app after
    // installation (then the [Registry] entry's uninsdeletevalue flag never saw it).
    RegDeleteValue(HKCU, '{#RunKey}', '{#RunValueName}');
    if RemoveUserData then
      DelTree(ExpandConstant('{#AppDataDir}'), True, True, True);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  // Upgrade over a running copy: the window is hidden and the app lives in the tray, so stop it
  // first (taskkill returns non-zero when it is not running; that is fine).
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExeName}', '', SW_HIDE,
    ewWaitUntilTerminated, ResultCode);
  Result := '';
end;
