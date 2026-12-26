; Build: cargo build --release, then ISCC.exe installer\setup.iss. The result goes to dist\.
#define Version ReadIni(SourcePath + "..\Cargo.toml", "package", "version")
#define Exe "monitor-volume.exe"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"

[Setup]
AppId={{7B0E3C52-5D0A-4C0E-9E57-3A1F6C2D8B41}
AppName=MonitorVolume
AppVersion={#Version}
AppVerName=MonitorVolume {#Version}
VersionInfoVersion={#Version}
; Only for the current user, so it does not ask for an administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\MonitorVolume
DisableProgramGroupPage=yes
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; [Code] closes the program itself, for the uninstaller too.
CloseApplications=no
SetupIconFile=icon.ico
UninstallDisplayIcon={app}\icon.ico
WizardStyle=modern
OutputDir=..\dist
OutputBaseFilename=MonitorVolume-Setup-{#Version}

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Files]
Source: "..\target\x86_64-pc-windows-gnullvm\release\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "icon.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\MonitorVolume"; Filename: "{app}\{#Exe}"; IconFilename: "{app}\icon.ico"

[Registry]
; The panel turns this on. If it is on already, point it at the installed copy.
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "MonitorVolume"; ValueData: """{app}\{#Exe}"""; Check: StartsWithWindows
; What the program writes, removed with it.
Root: HKCU; Subkey: "{#RunKey}"; ValueType: none; ValueName: "MonitorVolume"; Flags: dontcreatekey uninsdeletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: none; ValueName: "MonitorVolume"; Flags: dontcreatekey uninsdeletevalue
Root: HKCU; Subkey: "Software\MonitorVolume"; ValueType: none; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,MonitorVolume}"; Flags: nowait postinstall skipifsilent

[Code]
function StartsWithWindows: Boolean;
begin
  Result := RegValueExists(HKCU, '{#RunKey}', 'MonitorVolume');
end;

{ The program can take a few seconds to end after its window closes. }
procedure WaitUntilFree(FileName: String);
var
  Tries: Integer;
begin
  for Tries := 1 to 100 do begin
    if not FileExists(FileName) then exit;
    try
      TFileStream.Create(FileName, fmOpenReadWrite or fmShareExclusive).Free;
      exit;
    except
      Sleep(100);
    end;
  end;
end;

procedure CloseWindowOf(ClassName: String);
var
  Window: HWND;
  Tries: Integer;
begin
  Window := FindWindowByClassName(ClassName);
  if Window <> 0 then begin
    PostMessage(Window, $0010 { WM_CLOSE }, 0, 0);
    for Tries := 1 to 30 do begin
      if FindWindowByClassName(ClassName) = 0 then break;
      Sleep(100);
    end;
  end;
end;

procedure CloseProgram;
begin
  CloseWindowOf('MonitorVolumeOsd');
  CloseWindowOf('MonitorVolumePanel');
  WaitUntilFree(ExpandConstant('{app}\{#Exe}'));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  CloseProgram;
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then CloseProgram;
end;
