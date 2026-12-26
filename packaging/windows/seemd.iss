; Seemd - Inno Setup installer script
; Build with:  ISCC.exe /DSeemdVersion=0.1.0 packaging\windows\seemd.iss
; Or via:      pwsh packaging\windows\build-installer.ps1
;
; Paths in this script are relative to this file's directory
; (packaging\windows\), so it can be compiled from any working directory.

#ifndef SeemdVersion
#define SeemdVersion "0.1.0"
#endif
#define SeemdPublisher "Seemd Contributors"
#define SeemdUrl "https://github.com/seemd-editor/seemd"
#define SeemdExeName "seemd.exe"
#define SeemdProgId "Seemd.Markdown"

[Setup]
AppId={{8E2C4B1A-5F3D-4A7E-9B6C-1D2E3F4A5B6C}
AppName=Seemd
AppVersion={#SeemdVersion}
AppVerName=Seemd {#SeemdVersion}
AppPublisher={#SeemdPublisher}
AppPublisherURL={#SeemdUrl}
AppSupportURL={#SeemdUrl}
AppUpdatesURL={#SeemdUrl}
VersionInfoVersion={#SeemdVersion}.0
VersionInfoProductName=Seemd
VersionInfoProductVersion={#SeemdVersion}
VersionInfoDescription=Seemd - a native, GPU-accelerated Markdown editor and viewer
DefaultDirName={autopf}\Seemd
DefaultGroupName=Seemd
DisableProgramGroupPage=yes
AllowNoIcons=yes
OutputDir=..\..\dist
OutputBaseFilename=seemd-{#SeemdVersion}-windows-x64-setup
SetupIconFile=..\..\assets\icons\seemd.ico
UninstallDisplayIcon={app}\seemd.ico
UninstallDisplayName=Seemd
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; Administrators get an all-users install; the wizard (and /CURRENTUSER on the
; command line) also allows a per-user install without elevation.
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog commandline
ChangesAssociations=yes
CloseApplications=yes
RestartApplications=no

#if FileExists("..\..\LICENSE")
LicenseFile=..\..\LICENSE
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "associate"; Description: "Associate Markdown files (.md, .markdown, .mdown, .mkd) with Seemd"; GroupDescription: "File associations:"; Flags: checkedonce

[Files]
Source: "..\..\target\release\{#SeemdExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\icons\seemd.ico"; DestDir: "{app}"; Flags: ignoreversion
#if FileExists("..\..\LICENSE")
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
#endif
#if FileExists("..\..\README.md")
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
#endif

[Icons]
Name: "{autoprograms}\Seemd"; Filename: "{app}\{#SeemdExeName}"; IconFilename: "{app}\seemd.ico"
Name: "{autoprograms}\Uninstall Seemd"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Seemd"; Filename: "{app}\{#SeemdExeName}"; IconFilename: "{app}\seemd.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#SeemdExeName}"; Description: "{cm:LaunchProgram,Seemd}"; Flags: nowait postinstall skipifsilent

[Registry]
; --- ProgID: Markdown Document --------------------------------------------
; HKA maps to HKLM in all-users mode and HKCU in per-user mode; writing
; Software\Classes\... explicitly avoids the HKCR merged-view ambiguity where
; a key already present in HKCU would receive an admin-mode write.
Root: HKA; Subkey: "Software\Classes\{#SeemdProgId}"; ValueType: string; ValueName: ""; ValueData: "Seemd Markdown Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#SeemdProgId}"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Markdown Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#SeemdProgId}"; ValueType: dword; ValueName: "EditFlags"; ValueData: 65536; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\{#SeemdProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\seemd.ico"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#SeemdProgId}\shell"; ValueType: string; ValueName: ""; ValueData: "open"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#SeemdProgId}\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Seemd"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#SeemdProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#SeemdExeName}"" ""%1"""; Flags: uninsdeletekey

; --- Extensions: default ProgID, content type, Open With list -------------
; .md
Root: HKA; Subkey: "Software\Classes\.md"; ValueType: string; ValueName: ""; ValueData: "{#SeemdProgId}"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.md"; ValueType: string; ValueName: "Content Type"; ValueData: "text/markdown"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "{#SeemdProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
; .markdown
Root: HKA; Subkey: "Software\Classes\.markdown"; ValueType: string; ValueName: ""; ValueData: "{#SeemdProgId}"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.markdown"; ValueType: string; ValueName: "Content Type"; ValueData: "text/markdown"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "{#SeemdProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
; .mdown
Root: HKA; Subkey: "Software\Classes\.mdown"; ValueType: string; ValueName: ""; ValueData: "{#SeemdProgId}"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.mdown"; ValueType: string; ValueName: "Content Type"; ValueData: "text/markdown"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.mdown\OpenWithProgids"; ValueType: string; ValueName: "{#SeemdProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
; .mkd
Root: HKA; Subkey: "Software\Classes\.mkd"; ValueType: string; ValueName: ""; ValueData: "{#SeemdProgId}"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.mkd"; ValueType: string; ValueName: "Content Type"; ValueData: "text/markdown"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.mkd\OpenWithProgids"; ValueType: string; ValueName: "{#SeemdProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate

; --- Applications\seemd.exe: "Open with" entry and SupportedTypes --------
Root: HKA; Subkey: "Software\Classes\Applications\{#SeemdExeName}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "Seemd"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#SeemdExeName}"; ValueType: string; ValueName: "ApplicationCompany"; ValueData: "{#SeemdPublisher}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#SeemdExeName}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\seemd.ico"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#SeemdExeName}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#SeemdExeName}"" ""%1"""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#SeemdExeName}\SupportedTypes"; ValueType: string; ValueName: ".md"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#SeemdExeName}\SupportedTypes"; ValueType: string; ValueName: ".markdown"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#SeemdExeName}\SupportedTypes"; ValueType: string; ValueName: ".mdown"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#SeemdExeName}\SupportedTypes"; ValueType: string; ValueName: ".mkd"; ValueData: ""; Flags: uninsdeletekey

; --- Default Apps (Settings > Apps > Default apps) ------------------------
Root: HKA; Subkey: "SOFTWARE\Seemd\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "Seemd"; Flags: uninsdeletekey
Root: HKA; Subkey: "SOFTWARE\Seemd\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Native, GPU-accelerated Markdown editor and viewer"; Flags: uninsdeletekey
Root: HKA; Subkey: "SOFTWARE\Seemd\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\seemd.ico,0"; Flags: uninsdeletekey
Root: HKA; Subkey: "SOFTWARE\Seemd\Capabilities\FileAssociations"; ValueType: string; ValueName: ".md"; ValueData: "{#SeemdProgId}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "SOFTWARE\Seemd\Capabilities\FileAssociations"; ValueType: string; ValueName: ".markdown"; ValueData: "{#SeemdProgId}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "SOFTWARE\Seemd\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mdown"; ValueData: "{#SeemdProgId}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "SOFTWARE\Seemd\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mkd"; ValueData: "{#SeemdProgId}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "SOFTWARE\RegisteredApplications"; ValueType: string; ValueName: "Seemd"; ValueData: "SOFTWARE\Seemd\Capabilities"; Flags: uninsdeletevalue

[Code]
// File-association safety: before our extension defaults are written, remember
// the previous default value and "Content Type" of each extension (under the
// same HKLM/HKCU classes root that the [Registry] entries target for this
// install mode). On uninstall the previous values are put back, so removing
// Seemd restores whatever handler the user had before instead of leaving the
// extensions unassociated.
function ExtAt(Index: Integer): String;
begin
  case Index of
    0: Result := '.md';
    1: Result := '.markdown';
    2: Result := '.mdown';
    else Result := '.mkd';
  end;
end;

function AssocRoot(): Integer;
begin
  if IsAdminInstallMode() then
    Result := HKEY_LOCAL_MACHINE
  else
    Result := HKEY_CURRENT_USER;
end;

function ExtBackupKey(const Ext: String): String;
begin
  Result := 'Software\Seemd\AssociationBackup\' + Copy(Ext, 2, MaxInt);
end;

procedure BackupExtension(const Ext: String);
var
  Root: Integer;
  Key, Backup, Value: String;
begin
  Root := AssocRoot();
  Key := 'Software\Classes\' + Ext;
  Backup := ExtBackupKey(Ext);
  if RegQueryStringValue(Root, Key, '', Value) then
  begin
    RegWriteStringValue(Root, Backup, 'HasDefault', '1');
    RegWriteStringValue(Root, Backup, 'Default', Value);
  end
  else
    RegWriteStringValue(Root, Backup, 'HasDefault', '0');
  if RegQueryStringValue(Root, Key, 'Content Type', Value) then
  begin
    RegWriteStringValue(Root, Backup, 'HasType', '1');
    RegWriteStringValue(Root, Backup, 'Type', Value);
  end
  else
    RegWriteStringValue(Root, Backup, 'HasType', '0');
end;

procedure RestoreExtension(const Ext: String);
var
  Root: Integer;
  Key, Backup, Value: String;
begin
  Root := AssocRoot();
  Key := 'Software\Classes\' + Ext;
  Backup := ExtBackupKey(Ext);
  if not RegQueryStringValue(Root, Backup, 'HasDefault', Value) then
    Exit;
  if Value = '1' then
  begin
    if RegQueryStringValue(Root, Backup, 'Default', Value) then
      RegWriteStringValue(Root, Key, '', Value);
  end
  else
    RegDeleteValue(Root, Key, '');
  if RegQueryStringValue(Root, Backup, 'HasType', Value) then
  begin
    if Value = '1' then
    begin
      if RegQueryStringValue(Root, Backup, 'Type', Value) then
        RegWriteStringValue(Root, Key, 'Content Type', Value);
    end
    else
      RegDeleteValue(Root, Key, 'Content Type');
  end;
  // Drop the backup record and any keys that are now completely empty.
  RegDeleteValue(Root, Backup, 'HasDefault');
  RegDeleteValue(Root, Backup, 'Default');
  RegDeleteValue(Root, Backup, 'HasType');
  RegDeleteValue(Root, Backup, 'Type');
  RegDeleteKeyIfEmpty(Root, Backup);
  RegDeleteKeyIfEmpty(Root, 'Software\Seemd\AssociationBackup');
  RegDeleteKeyIfEmpty(Root, 'Software\Seemd');
  RegDeleteKeyIfEmpty(Root, Key + '\OpenWithProgids');
  RegDeleteKeyIfEmpty(Root, Key);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  i: Integer;
begin
  if (CurStep = ssInstall) and WizardIsTaskSelected('associate') then
  begin
    for i := 0 to 3 do
      BackupExtension(ExtAt(i));
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  i: Integer;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    for i := 0 to 3 do
      RestoreExtension(ExtAt(i));
  end;
end;
