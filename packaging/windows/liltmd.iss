; LiltMD - Inno Setup installer script
; Build with:  ISCC.exe /DLiltMDVersion=0.5.0 packaging\windows\liltmd.iss
; Or via:      pwsh packaging\windows\build-installer.ps1
;
; Paths in this script are relative to this file's directory
; (packaging\windows\), so it can be compiled from any working directory.

#ifndef LiltMDVersion
#define LiltMDVersion "0.5.0"
#endif
#define LiltMDPublisher "LiltMD Contributors"
#define LiltMDUrl "https://github.com/mokargas/liltmd"
#define LiltMDExeName "liltmd.exe"
#define LiltMDProgId "LiltMD.Markdown"

[Setup]
AppId={{8F8CC0DD-A5C9-444A-9D06-B0E97E76BCE2}
AppName=LiltMD
AppVersion={#LiltMDVersion}
AppVerName=LiltMD {#LiltMDVersion}
AppPublisher={#LiltMDPublisher}
AppPublisherURL={#LiltMDUrl}
AppSupportURL={#LiltMDUrl}
AppUpdatesURL={#LiltMDUrl}
VersionInfoVersion={#LiltMDVersion}.0
VersionInfoProductName=LiltMD
VersionInfoProductVersion={#LiltMDVersion}
VersionInfoDescription=LiltMD - a native, GPU-accelerated Markdown editor and viewer
DefaultDirName={autopf}\LiltMD
DefaultGroupName=LiltMD
DisableProgramGroupPage=yes
AllowNoIcons=yes
OutputDir=..\..\dist
OutputBaseFilename=liltmd-{#LiltMDVersion}-windows-x64-setup
SetupIconFile=..\..\assets\icons\liltmd.ico
UninstallDisplayIcon={app}\liltmd.ico
UninstallDisplayName=LiltMD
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
#else
#error Required package file LICENSE is missing.
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "associate"; Description: "Associate Markdown files (.md, .markdown, .mdown, .mkd) with LiltMD"; GroupDescription: "File associations:"; Flags: checkedonce; Check: CanAssociate

[Files]
Source: "..\..\target\release\{#LiltMDExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\assets\icons\liltmd.ico"; DestDir: "{app}"; Flags: ignoreversion
#if FileExists("..\..\LICENSE")
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
#else
#error Required package file LICENSE is missing.
#endif
#if FileExists("..\..\README.md")
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion
#else
#error Required package file README.md is missing.
#endif
#if FileExists("..\..\docs\DEPENDENCIES.md")
Source: "..\..\docs\DEPENDENCIES.md"; DestDir: "{app}\docs"; Flags: ignoreversion
#else
#error Required package file docs\DEPENDENCIES.md is missing.
#endif
#if FileExists("..\..\assets\fonts\OFL-FiraSans.txt")
Source: "..\..\assets\fonts\OFL-FiraSans.txt"; DestDir: "{app}\assets\fonts"; Flags: ignoreversion
#else
#error Required package file assets\fonts\OFL-FiraSans.txt is missing.
#endif
#if FileExists("..\..\assets\fonts\OFL-Geist.txt")
Source: "..\..\assets\fonts\OFL-Geist.txt"; DestDir: "{app}\assets\fonts"; Flags: ignoreversion
#else
#error Required package file assets\fonts\OFL-Geist.txt is missing.
#endif
#if FileExists("..\..\assets\fonts\OFL-IBMPlexMono.txt")
Source: "..\..\assets\fonts\OFL-IBMPlexMono.txt"; DestDir: "{app}\assets\fonts"; Flags: ignoreversion
#else
#error Required package file assets\fonts\OFL-IBMPlexMono.txt is missing.
#endif
#if FileExists("..\..\assets\fonts\OFL-SourceSans3.txt")
Source: "..\..\assets\fonts\OFL-SourceSans3.txt"; DestDir: "{app}\assets\fonts"; Flags: ignoreversion
#else
#error Required package file assets\fonts\OFL-SourceSans3.txt is missing.
#endif
#if FileExists("..\..\assets\fonts\OFL-Spectral.txt")
Source: "..\..\assets\fonts\OFL-Spectral.txt"; DestDir: "{app}\assets\fonts"; Flags: ignoreversion
#else
#error Required package file assets\fonts\OFL-Spectral.txt is missing.
#endif

[Icons]
Name: "{autoprograms}\LiltMD"; Filename: "{app}\{#LiltMDExeName}"; IconFilename: "{app}\liltmd.ico"
Name: "{autoprograms}\Uninstall LiltMD"; Filename: "{uninstallexe}"
Name: "{autodesktop}\LiltMD"; Filename: "{app}\{#LiltMDExeName}"; IconFilename: "{app}\liltmd.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#LiltMDExeName}"; Description: "{cm:LaunchProgram,LiltMD}"; Flags: nowait postinstall skipifsilent

[Registry]
; --- ProgID: Markdown Document --------------------------------------------
; HKA maps to HKLM in all-users mode and HKCU in per-user mode; writing
; Software\Classes\... explicitly avoids the HKCR merged-view ambiguity where
; a key already present in HKCU would receive an admin-mode write.
Root: HKA; Subkey: "Software\Classes\{#LiltMDProgId}"; ValueType: string; ValueName: ""; ValueData: "LiltMD Markdown Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#LiltMDProgId}"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Markdown Document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#LiltMDProgId}"; ValueType: dword; ValueName: "EditFlags"; ValueData: 65536; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\{#LiltMDProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\liltmd.ico"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#LiltMDProgId}\shell"; ValueType: string; ValueName: ""; ValueData: "open"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#LiltMDProgId}\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "LiltMD"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#LiltMDProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#LiltMDExeName}"" ""%1"""; Flags: uninsdeletekey

; --- Extensions: default ProgID, content type, Open With list -------------
; .md
Root: HKA; Subkey: "Software\Classes\.md"; ValueType: string; ValueName: ""; ValueData: "{#LiltMDProgId}"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.md"; ValueType: string; ValueName: "Content Type"; ValueData: "text/markdown"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "{#LiltMDProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
; .markdown
Root: HKA; Subkey: "Software\Classes\.markdown"; ValueType: string; ValueName: ""; ValueData: "{#LiltMDProgId}"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.markdown"; ValueType: string; ValueName: "Content Type"; ValueData: "text/markdown"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "{#LiltMDProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
; .mdown
Root: HKA; Subkey: "Software\Classes\.mdown"; ValueType: string; ValueName: ""; ValueData: "{#LiltMDProgId}"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.mdown"; ValueType: string; ValueName: "Content Type"; ValueData: "text/markdown"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.mdown\OpenWithProgids"; ValueType: string; ValueName: "{#LiltMDProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate
; .mkd
Root: HKA; Subkey: "Software\Classes\.mkd"; ValueType: string; ValueName: ""; ValueData: "{#LiltMDProgId}"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.mkd"; ValueType: string; ValueName: "Content Type"; ValueData: "text/markdown"; Tasks: associate
Root: HKA; Subkey: "Software\Classes\.mkd\OpenWithProgids"; ValueType: string; ValueName: "{#LiltMDProgId}"; ValueData: ""; Flags: uninsdeletevalue; Tasks: associate

; --- Applications\liltmd.exe: "Open with" entry and SupportedTypes --------
Root: HKA; Subkey: "Software\Classes\Applications\{#LiltMDExeName}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "LiltMD"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#LiltMDExeName}"; ValueType: string; ValueName: "ApplicationCompany"; ValueData: "{#LiltMDPublisher}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#LiltMDExeName}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\liltmd.ico"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#LiltMDExeName}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#LiltMDExeName}"" ""%1"""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#LiltMDExeName}\SupportedTypes"; ValueType: string; ValueName: ".md"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#LiltMDExeName}\SupportedTypes"; ValueType: string; ValueName: ".markdown"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#LiltMDExeName}\SupportedTypes"; ValueType: string; ValueName: ".mdown"; ValueData: ""; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#LiltMDExeName}\SupportedTypes"; ValueType: string; ValueName: ".mkd"; ValueData: ""; Flags: uninsdeletekey

; --- Default Apps (Settings > Apps > Default apps) ------------------------
Root: HKA; Subkey: "SOFTWARE\LiltMD\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "LiltMD"; Flags: uninsdeletekey
Root: HKA; Subkey: "SOFTWARE\LiltMD\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Native, GPU-accelerated Markdown editor and viewer"; Flags: uninsdeletekey
Root: HKA; Subkey: "SOFTWARE\LiltMD\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\liltmd.ico,0"; Flags: uninsdeletekey
Root: HKA; Subkey: "SOFTWARE\LiltMD\Capabilities\FileAssociations"; ValueType: string; ValueName: ".md"; ValueData: "{#LiltMDProgId}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "SOFTWARE\LiltMD\Capabilities\FileAssociations"; ValueType: string; ValueName: ".markdown"; ValueData: "{#LiltMDProgId}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "SOFTWARE\LiltMD\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mdown"; ValueData: "{#LiltMDProgId}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "SOFTWARE\LiltMD\Capabilities\FileAssociations"; ValueType: string; ValueName: ".mkd"; ValueData: "{#LiltMDProgId}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "SOFTWARE\RegisteredApplications"; ValueType: string; ValueName: "LiltMD"; ValueData: "SOFTWARE\LiltMD\Capabilities"; Flags: uninsdeletevalue

[Code]
// File-association safety: before our extension defaults are written, remember
// the previous default value and "Content Type" of each extension (under the
// same HKLM/HKCU classes root that the [Registry] entries target for this
// install mode). Restore only while LiltMD still owns the association.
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

function CanAssociate(): Boolean;
begin
  // Seemd 0.1.0 restores its backups unconditionally on uninstall.
  Result := not RegKeyExists(AssocRoot(), 'Software\Seemd\AssociationBackup');
end;

function ExtBackupKey(const Ext: String): String;
begin
  Result := 'Software\LiltMD\AssociationBackup\' + Copy(Ext, 2, MaxInt);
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
    // A repair must not replace the original backup with our own ProgID.
    if CompareText(Value, '{#LiltMDProgId}') = 0 then
      Exit;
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
  Key, Backup, Value, Current: String;
begin
  Root := AssocRoot();
  Key := 'Software\Classes\' + Ext;
  Backup := ExtBackupKey(Ext);
  if not RegQueryStringValue(Root, Backup, 'HasDefault', Value) then
    Exit;
  if RegQueryStringValue(Root, Key, '', Current) and
     (CompareText(Current, '{#LiltMDProgId}') = 0) then
  begin
    if Value = '1' then
    begin
      if RegQueryStringValue(Root, Backup, 'Default', Value) then
        RegWriteStringValue(Root, Key, '', Value);
    end
    else
      RegDeleteValue(Root, Key, '');
    if RegQueryStringValue(Root, Key, 'Content Type', Current) and
       (Current = 'text/markdown') and RegQueryStringValue(Root, Backup, 'HasType', Value) then
    begin
      if Value = '1' then
      begin
        if RegQueryStringValue(Root, Backup, 'Type', Value) then
          RegWriteStringValue(Root, Key, 'Content Type', Value);
      end
      else
        RegDeleteValue(Root, Key, 'Content Type');
    end;
  end;
  // Drop the backup record and any keys that are now completely empty.
  RegDeleteValue(Root, Backup, 'HasDefault');
  RegDeleteValue(Root, Backup, 'Default');
  RegDeleteValue(Root, Backup, 'HasType');
  RegDeleteValue(Root, Backup, 'Type');
  RegDeleteKeyIfEmpty(Root, Backup);
  RegDeleteKeyIfEmpty(Root, 'Software\LiltMD\AssociationBackup');
  RegDeleteKeyIfEmpty(Root, 'Software\LiltMD');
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
