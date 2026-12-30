; Build: cargo build --release, then ISCC.exe installer\setup.iss. The result goes to dist\.
#define Version ReadIni(SourcePath + "..\Cargo.toml", "package", "version")
#define Exe "glint.exe"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"

[Setup]
AppId={{0C91B181-829D-4C8F-9C9D-929B813907C8}
AppName=Glint
AppVersion={#Version}
AppVerName=Glint {#Version}
VersionInfoVersion={#Version}
; Only for the current user, so it does not ask for an administrator.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Glint
DisableProgramGroupPage=yes
MinVersion=10.0
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; [Code] closes the program itself, for the uninstaller too.
CloseApplications=no
SetupIconFile=icon.ico
; Makes Windows load the icons again, in case an update changed them.
ChangesAssociations=yes
UninstallDisplayIcon={app}\icon.ico
WizardStyle=modern
OutputDir=..\dist
OutputBaseFilename=Glint-Setup-{#Version}

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Files]
Source: "..\target\x86_64-pc-windows-gnullvm\release\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "icon.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Glint"; Filename: "{app}\{#Exe}"; IconFilename: "{app}\icon.ico"

[Registry]
; The panel turns this on. If it is on already, point it at the installed copy.
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "Glint"; ValueData: """{app}\{#Exe}"""; Check: StartsWithWindows
; What the program writes, removed with it.
Root: HKCU; Subkey: "{#RunKey}"; ValueType: none; ValueName: "Glint"; Flags: dontcreatekey uninsdeletevalue
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: none; ValueName: "Glint"; Flags: dontcreatekey uninsdeletevalue
Root: HKCU; Subkey: "Software\Glint"; ValueType: none; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,Glint}"; Flags: nowait postinstall skipifsilent
; An update from the panel is silent, and opens the program and its panel again.
Filename: "{app}\{#Exe}"; Parameters: "--panel"; Flags: nowait; Check: IsUpdate

[Code]
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:UPDATE|0}') = '1';
end;

function StartsWithWindows: Boolean;
begin
  Result := RegValueExists(HKCU, '{#RunKey}', 'Glint');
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
  CloseWindowOf('GlintOsd');
  CloseWindowOf('GlintPanel');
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
