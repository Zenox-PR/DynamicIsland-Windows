; Installateur par utilisateur : aucun droit administrateur. Compilé par
; scripts/package.ps1, qui fournit AppVersion, SourceDir et OutputDir.
#define AppName "Galet"
#define AppExe "galet.exe"
#define WindowClass "Galet.Native"
#define FormerWindowClass "DynamicIsland.Native.Prototype"

[Setup]
AppId={{6F0E3C52-9B7A-4E0F-9E43-2D7C1B5A8E91}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Zenox-PR
AppPublisherURL=https://github.com/Zenox-PR/DynamicIsland-Windows
VersionInfoVersion={#AppVersion}
DefaultDirName={autopf}\{#AppName}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=yes
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=Galet-{#AppVersion}-installation
SetupIconFile=..\crates\island-app\assets\galet.ico
WizardSmallImageFile=..\crates\island-app\assets\galet-wizard.bmp
; A copy installed as Dynamic Island moves to the new folder instead of keeping it.
UsePreviousAppDir=no
UsePreviousGroup=no
UsePreviousTasks=no
UninstallDisplayIcon={app}\{#AppExe}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
; What the same application left behind under its former name.
Type: filesandordirs; Name: "{autopf}\Dynamic Island"
Type: files; Name: "{autoprograms}\Dynamic Island.lnk"
Type: files; Name: "{autodesktop}\Dynamic Island.lnk"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
const
  WM_CLOSE_MESSAGE = $0010;
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunValue = 'Galet';

{ Demande à une fenêtre ouverte de quitter proprement, et attend au plus cinq secondes. }
procedure CloseWindowOfClass(ClassName: String);
var
  Window: HWND;
  Attempt: Integer;
begin
  Window := FindWindowByClassName(ClassName);
  if Window = 0 then
    Exit;
  PostMessage(Window, WM_CLOSE_MESSAGE, 0, 0);
  for Attempt := 1 to 50 do
  begin
    Sleep(100);
    if FindWindowByClassName(ClassName) = 0 then
      Break;
  end;
  { La fenêtre disparaît juste avant la fin du processus. }
  Sleep(500);
end;

procedure CloseRunningIsland;
begin
  CloseWindowOfClass('{#WindowClass}');
  CloseWindowOfClass('{#FormerWindowClass}');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  CloseRunningIsland;
  Result := '';
end;

function InitializeUninstall: Boolean;
begin
  CloseRunningIsland;
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Command, Data: String;
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;
  { Le démarrage avec Windows n'est retiré que s'il vise cette installation. }
  if RegQueryStringValue(HKCU, RunKey, RunValue, Command) then
    if Pos(Lowercase(ExpandConstant('{app}\')), Lowercase(Command)) > 0 then
      RegDeleteValue(HKCU, RunKey, RunValue);
  Data := ExpandConstant('{localappdata}\Galet');
  if DirExists(Data) then
    if SuppressibleMsgBox('Supprimer aussi vos réglages, raccourcis et la liste des fichiers gardés ?'
      + #13#10 + Data + #13#10 + 'Vos fichiers eux-mêmes ne sont pas touchés.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(Data, True, True, True);
end;
