; Kitesurf's installer. Build it with package.cmd; it needs Inno Setup 6.7 or later.

#define AppName "Kitesurf"
#define AppExe "Kitesurf.exe"
; Never changes, or an update would install a second Kitesurf.
#define AppGuid "0B8E5CBC-C401-4E7B-9766-587555599581"
#define BuiltExe AddBackslash(SourcePath) + "..\target\release\kitesurf.exe"
; package.cmd passes the version in Cargo.toml.
#ifndef AppVersion
  #error Build this with package.cmd
#endif

[Setup]
AppId={{{#AppGuid}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=kayfgit
AppPublisherURL=https://github.com/kayfgit/kitesurf
VersionInfoVersion={#AppVersion}
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}
; For this user only, in %LOCALAPPDATA%\Programs, so it doesn't ask for administrator rights.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DisableDirPage=no
UsePreviousAppDir=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
MinVersion=10.0.17763
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\Kitesurf.ico
; Pure black, like the app.
WizardStyle=modern dark hidebevels
WizardBackColor=black
; Made by blackout.ps1.
WizardStyleFile=..\target\blackout.vsf
WizardSmallImageFile=kite.png
WizardImageFile=side.png
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=KitesurfSetup-{#AppVersion}
; What's chosen during an update comes from how things are now; see StartsWithWindows.
UsePreviousTasks=no

[Messages]
; The second page is the last one, so its button installs.
FinishedHeadingLabel=Kitesurf is installed
FinishedLabel=Press Alt+W, or the shortcut you chose, and type what you want.
SelectTasksLabel2=Choose what you want, then click Install.

[Tasks]
Name: "startup"; Description: "Start {#AppName} with Windows"; Check: StartsWithWindows
Name: "startuptoo"; Description: "Start {#AppName} with Windows"; Flags: unchecked; Check: not StartsWithWindows
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#BuiltExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "License.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; The same value as "Start with Windows" in the app writes (src\win\startup.rs). It goes when Kitesurf does.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"" --startup"; Flags: uninsdeletevalue; Tasks: startup or startuptoo
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#AppName}"; Flags: deletevalue uninsdeletevalue; Tasks: not (startup or startuptoo)

[UninstallDelete]
; The settings, the last requests, the notes and the logs. An update doesn't uninstall first, so they stay then.
Type: files; Name: "{userappdata}\{#AppName}\kitesurf.ini"
Type: files; Name: "{userappdata}\{#AppName}\memory.json"
Type: files; Name: "{userappdata}\{#AppName}\notes.txt"
Type: filesandordirs; Name: "{userappdata}\{#AppName}\logs"
Type: dirifempty; Name: "{userappdata}\{#AppName}"

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
const
  WM_CLOSE = $0010;
  // As in src\main.rs and src\win\shell.rs.
  RunningMutex = 'Kitesurf-SingleInstance';
  ShellClass = 'KitesurfShell';
  StillRunning = 'Kitesurf is still running. Right-click its icon by the clock, pick Exit, and try again.';
  NoClaudeCode = 'Kitesurf works through Claude Code, which isn''t on this PC yet. Get it at claude.com/claude-code, then sign in once with "claude auth login" in a terminal.';

// How it is now for an update, and yes for a first install.
function StartsWithWindows(): Boolean;
begin
  Result := RegValueExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', '{#AppName}')
    or not RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1');
end;

// Asks a running Kitesurf to exit like its own menu does, and gives it 10 seconds.
function CloseKitesurf(): Boolean;
var
  Window: HWND;
  Tries: Integer;
begin
  Window := FindWindowByClassName(ShellClass);
  if Window <> 0 then
    PostMessage(Window, WM_CLOSE, 0, 0);
  Tries := 0;
  while CheckForMutexes(RunningMutex) and (Tries < 100) do
  begin
    Sleep(100);
    Tries := Tries + 1;
  end;
  Result := not CheckForMutexes(RunningMutex);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if CloseKitesurf() then
    Result := ''
  else
    Result := StillRunning;
end;

function InitializeUninstall(): Boolean;
begin
  Result := CloseKitesurf();
  if not Result then
    SuppressibleMsgBox(StillRunning, mbError, MB_OK, IDOK);
end;

// Where the app looks for it too (find_claude in src\brain.rs).
function HasClaudeCode(): Boolean;
begin
  Result := (FileSearch('claude.exe', GetEnv('PATH')) <> '')
    or FileExists(AddBackslash(GetEnv('USERPROFILE')) + '.local\bin\claude.exe');
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  // Otherwise the folder starts out selected, in Windows' blue.
  if CurPageID = wpSelectDir then
    WizardForm.ActiveControl := WizardForm.NextButton;
  if CurPageID = wpSelectTasks then
    WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall);
  if (CurPageID = wpFinished) and not HasClaudeCode() then
  begin
    WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10#13#10 + NoClaudeCode;
    WizardForm.AdjustLabelHeight(WizardForm.FinishedLabel);
    WizardForm.RunList.Top := WizardForm.FinishedLabel.Top + WizardForm.FinishedLabel.Height + ScaleY(8);
  end;
end;
