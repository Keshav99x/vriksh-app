; Makes Vriksh-Setup.exe with Inno Setup: iscc /DVersion=0.31.0 /DProgram=target\release\Vriksh.exe scripts\installer.iss
; It is for one Windows user and needs no administrator, so the folder can be written and Vriksh can still update itself.
; Chats and settings are in %LOCALAPPDATA%\Vriksh, also for the copy from the ZIP file. Setup never touches them.

[Setup]
AppId={{6F1C2B0E-5E0B-4C8C-9E1D-7A9F2D3B8C41}
AppName=Vriksh
AppVersion={#Version}
AppVerName=Vriksh
AppPublisher=Keshav99x
AppPublisherURL=https://github.com/Keshav99x/vriksh-app
AppUpdatesURL=https://github.com/Keshav99x/vriksh-app/releases
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Vriksh
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
SourceDir=..
OutputDir=out
OutputBaseFilename=Vriksh-Setup
SetupIconFile=assets\logo\vriksh.ico
UninstallDisplayIcon={app}\Vriksh.exe
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
; Vriksh itself says whether it is open, see below. It is never closed from outside, because an agent may be working.
CloseApplications=no

[Tasks]
Name: desktop; Description: "Put an icon on the desktop"

[Files]
; A version that is newer than this one stays.
Source: "{#Program}"; DestDir: "{app}"; DestName: "Vriksh.exe"; Flags: replacesameversion
Source: "LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "PRIVACY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "THIRD-PARTY.md"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; An older version that waits there must not take the place of this one.
Type: files; Name: "{app}\update\Vriksh.sha256"
Type: files; Name: "{app}\update\Vriksh.exe"

[Icons]
Name: "{userprograms}\Vriksh"; Filename: "{app}\Vriksh.exe"
Name: "{userdesktop}\Vriksh"; Filename: "{app}\Vriksh.exe"; Tasks: desktop

[Run]
Filename: "{app}\Vriksh.exe"; Description: "Open Vriksh"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}\update"

[Code]
{ Vriksh holds this file as long as it runs, also without a window and also the copy from the ZIP file. }
function IsOpen: Boolean;
var
  Held: TFileStream;
  Name: String;
begin
  Result := False;
  Name := ExpandConstant('{localappdata}\Vriksh\open.lock');
  if not FileExists(Name) then
    exit;
  try
    Held := TFileStream.Create(Name, fmOpenReadWrite or fmShareExclusive);
    Held.Free;
  except
    Result := True;
  end;
end;

function Closed(What: String): Boolean;
begin
  Result := True;
  while Result and IsOpen do
    Result := SuppressibleMsgBox('Vriksh is open. Let your agents finish, then quit Vriksh and click Retry. It may only be an icon beside the clock: right-click that and choose Quit.' + #13#10#13#10 + What,
      mbInformation, MB_RETRYCANCEL, IDCANCEL) = IDRETRY;
end;

function InitializeSetup: Boolean;
begin
  Result := Closed('Your chats and settings stay as they are.');
end;

function InitializeUninstall: Boolean;
begin
  Result := Closed('Your chats and settings stay on this PC.');
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{localappdata}\Vriksh')) then
    SuppressibleMsgBox('Vriksh was removed. Your chats and settings are still here, in case you want them again:' + #13#10#13#10 + ExpandConstant('{localappdata}\Vriksh') + #13#10#13#10 +
      'Delete that folder if you do not need them. It also holds the sign-ins of agents that you added.', mbInformation, MB_OK, IDOK);
end;
