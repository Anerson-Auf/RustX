#ifndef Version
  #error Version required
#endif
#ifndef Binary
  #error Binary required
#endif
[Setup]
AppId={{56f58862-a41d-4cc5-b7c2-c5948f8bf00c}
AppName=RustX
AppVersion={#Version}
VersionInfoVersion={#Version}.0
DefaultDirName={localappdata}\Programs\RustX
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
WizardStyle=modern
LanguageDetectionMethod=uilanguage
Compression=zip/3
OutputDir=..\..\target\installer
OutputBaseFilename=RustX-{#Version}-windows-x64-setup
SetupIconFile=..\..\assets\rustx.ico
UninstallDisplayIcon={app}\rustx.exe
CloseApplications=no
RestartApplications=no
[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
[Files]
Source: "{#Binary}"; DestDir: "{app}"; DestName: "rustx.exe"; Flags: ignoreversion
Source: "update-key.der"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{autoprograms}\RustX"; Filename: "{app}\rustx.exe"
Name: "{autodesktop}\RustX"; Filename: "{app}\rustx.exe"; Tasks: desktopicon
[Run]
Filename: "{app}\rustx.exe"; Description: "{cm:LaunchProgram,RustX}"; Flags: postinstall nowait skipifsilent

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  TraySwitch = ' --tray';

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Saved, QuotedPath: String;
begin
  if CurUninstallStep <> usPostUninstall then Exit;
  { Only the app can opt in. Leave other installations and custom commands alone. }
  QuotedPath := '"' + ExpandConstant('{app}\rustx.exe') + '"';
  if RegQueryStringValue(HKCU, RunKey, 'RustX', Saved) and
     (CompareText(Copy(Saved, 1, Length(QuotedPath)), QuotedPath) = 0) and
     (Copy(Saved, Length(QuotedPath) + 1, Length(Saved)) = TraySwitch) then
    if not RegDeleteValue(HKCU, RunKey, 'RustX') then
      Log('Could not remove the RustX startup entry.');
end;
