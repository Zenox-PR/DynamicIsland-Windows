; Installateur par utilisateur : aucun droit administrateur. Compilé par
; scripts/package.ps1, qui fournit AppVersion, SourceDir et OutputDir.
#define AppName "Dynamic Island"
#define AppExe "dynamic-island.exe"
#define WindowClass "DynamicIsland.Native.Prototype"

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
OutputBaseFilename=DynamicIsland-{#AppVersion}-installation
SetupIconFile=..\crates\island-app\assets\dynamic-island.ico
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

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
const
  WM_CLOSE_MESSAGE = $0010;
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunValue = 'DynamicIsland';

{ Demande à une île ouverte de quitter proprement, et attend au plus cinq secondes. }
procedure CloseRunningIsland;
var
  Window: HWND;
  Attempt: Integer;
begin
  Window := FindWindowByClassName('{#WindowClass}');
  if Window = 0 then
    Exit;
  PostMessage(Window, WM_CLOSE_MESSAGE, 0, 0);
  for Attempt := 1 to 50 do
  begin
    Sleep(100);
    if FindWindowByClassName('{#WindowClass}') = 0 then
      Break;
  end;
  { La fenêtre disparaît juste avant la fin du processus. }
  Sleep(500);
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
  Data := ExpandConstant('{localappdata}\DynamicIsland');
  if DirExists(Data) then
    if SuppressibleMsgBox('Supprimer aussi vos réglages, raccourcis et la liste des fichiers gardés ?'
      + #13#10 + Data + #13#10 + 'Vos fichiers eux-mêmes ne sont pas touchés.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(Data, True, True, True);
end;
