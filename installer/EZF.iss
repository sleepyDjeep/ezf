; EZF installer script for Inno Setup 6.3 or later.
;
; Build the release exe first, then compile this script with ISCC:
;   cargo build --release -p ezf
;   ISCC.exe installer\EZF.iss
; The setup program is written to dist\EZF-Setup-<version>.exe. The version
; comes from the release exe, which takes it from the workspace Cargo.toml.
;
; The install is per user: no administrator prompt, files go to
; %LOCALAPPDATA%\Programs\EZF, and the uninstall entry goes to HKCU.
; Uninstall removes the program, its shortcuts, and the HKCU Run value named
; EZF. It does not touch user data in %APPDATA%\EZF.

#define MyAppName "EZF"
#define MyAppVersion GetFileVersionString("..\target\release\ezf.exe")
#define MyAppPublisher "EZF"
#define MyAppExeName "ezf.exe"

[Setup]
; Keep this AppId: a newer EZF-Setup then replaces an older install.
AppId={{8F4B2C1E-6A3D-4E7B-9C2F-5A1D8E3B7C64}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Same mutex as crates/ezf/src/single.rs. The [Code] section closes a running
; EZF first; this directive is the fallback when EZF does not exit in time.
AppMutex=Local\EZF_SingleInstance_v1
OutputDir=..\dist
OutputBaseFilename=EZF-Setup-{#MyAppVersion}
SetupIconFile=..\crates\ezf\assets\logo.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
VersionInfoVersion={#MyAppVersion}.0
VersionInfoDescription={#MyAppName} Setup
VersionInfoProductName={#MyAppName}
; Signed builds: installer\build-release.ps1 -Sign passes /DSignedBuild and
; defines the "ezf" SignTool (ISCC /Sezf=...). Inno Setup then signs Setup,
; the uninstaller, and Setup's temporary copies. Unsigned builds skip these lines.
#ifdef SignedBuild
SignTool=ezf
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
; The desktop shortcut is optional and not selected by default.
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; "Start with Windows" writes HKCU Run\EZF through the 64-bit registry view.
; The key and value names belong to crates/ezf-core/src/startup.rs (RUN_KEY,
; VALUE_NAME). Remove the value here so no startup entry is left pointing at
; the deleted exe.
Filename: "{sys}\reg.exe"; Parameters: "delete ""HKCU\Software\Microsoft\Windows\CurrentVersion\Run"" /v EZF /f /reg:64"; Flags: runhidden; RunOnceId: "RemoveRunValue"

[Code]
{ EZF normally runs minimized in the taskbar and holds the per-session mutex
  from crates/ezf/src/single.rs. Setup and the uninstaller close a running EZF
  before they touch the program files. If EZF does not exit in time, the
  AppMutex directive above shows Inno Setup's "EZF is currently running"
  message (or stops a silent run). }
const
  EzfMutex = 'Local\EZF_SingleInstance_v1';
  EzfWindowTitle = 'EZF';
  WmClose = $0010;
  EzfCloseWaitSteps = 150; { 15 seconds in 100 ms steps }

function CloseRunningEzf(): Boolean;
var
  Wnd: HWND;
  Steps: Integer;
begin
  Wnd := 0;
  Steps := 0;
  while CheckForMutexes(EzfMutex) do
  begin
    if Wnd = 0 then
    begin
      Wnd := FindWindowByWindowName(EzfWindowTitle);
      if Wnd <> 0 then
        PostMessage(Wnd, WmClose, 0, 0);
    end;
    if Steps >= EzfCloseWaitSteps then
    begin
      Result := False;
      Exit;
    end;
    Sleep(100);
    Steps := Steps + 1;
  end;
  Result := True;
end;

function InitializeSetup(): Boolean;
begin
  CloseRunningEzf();
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  { Runs after the uninstall confirmation and before the AppMutex check. }
  if CurUninstallStep = usAppMutexCheck then
    CloseRunningEzf();
end;
