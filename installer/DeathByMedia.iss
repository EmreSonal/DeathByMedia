#ifndef PublishDir
  #define PublishDir "..\artifacts\publish\win-x64"
#endif
#ifndef OutputDir
  #define OutputDir "..\outputs"
#endif
#define AppVersion "1.0.0"

[Setup]
AppId={{A5442488-25B2-4B10-BD63-9EA1C8F27142}
AppName=Death By Media
AppVersion={#AppVersion}
AppPublisher=Death By Media
AppPublisherURL=https://emresonal.org
DefaultDirName={localappdata}\Programs\DeathByMedia
DefaultGroupName=Death By Media
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041
OutputDir={#OutputDir}
OutputBaseFilename=DeathByMedia-Setup-{#AppVersion}-win-x64
SetupIconFile=..\assets\app.ico
UninstallDisplayIcon={app}\DeathByMedia.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=yes
CloseApplications=yes
CloseApplicationsFilter=DeathByMedia.exe
RestartApplications=no
VersionInfoDescription=Death By Media native Windows installer
VersionInfoProductName=Death By Media
VersionInfoVersion={#AppVersion}

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "{#PublishDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs; Excludes: "*.pdb,portable-data\*"

[Icons]
Name: "{autoprograms}\Death By Media"; Filename: "{app}\DeathByMedia.exe"; Check: not WizardNoIcons
Name: "{autodesktop}\Death By Media"; Filename: "{app}\DeathByMedia.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\DeathByMedia.exe"; Description: "Open Death By Media"; Flags: nowait postinstall skipifsilent

[Code]
function RemovePreviousVersion(const AppId: String): String;
var
  Key, Uninstaller, InstallDir: String;
  ExitCode: Integer;
begin
  Result := '';
  Key := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\' + AppId + '_is1';
  if not RegKeyExists(HKCU64, Key) then Exit;
  if not RegQueryStringValue(HKCU64, Key, 'UninstallString', Uninstaller) then begin
    Result := 'The previous Death By Media installation has no uninstaller. Repair or uninstall it first.';
    Exit;
  end;
  Uninstaller := RemoveQuotes(Uninstaller);
  RegQueryStringValue(HKCU64, Key, 'InstallLocation', InstallDir);
  Log('Removing previous Death By Media installation: ' + Uninstaller);
  if not Exec(Uninstaller, '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG', '',
              SW_HIDE, ewWaitUntilTerminated, ExitCode) then begin
    Result := 'Could not start the previous Death By Media uninstaller. Uninstall it first, then retry.';
    Exit;
  end;
  if (ExitCode <> 0) or RegKeyExists(HKCU64, Key) then
    Result := 'Could not uninstall the previous Death By Media version. Close it and retry.'
  else if (InstallDir <> '') and FileExists(AddBackslash(InstallDir) + 'DeathByMedia.exe') then
    Result := 'The previous Death By Media executable is still in use. Close it or restart Windows, then retry.';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := RemovePreviousVersion('{32A73979-5B4F-4E22-98AC-67F715B79453}');
  if Result = '' then
    Result := RemovePreviousVersion('{A5442488-25B2-4B10-BD63-9EA1C8F27142}');
end;
