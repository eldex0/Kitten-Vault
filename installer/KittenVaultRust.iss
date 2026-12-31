#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef AppLabel
  #define AppLabel AppVersion
#endif
#ifndef PackageDir
  #error PackageDir is required
#endif
#ifndef OutputPath
  #define OutputPath "..\release"
#endif
[Setup]
; Same application identity as the 1.0.0 installer so an update keeps
; one entry in Windows and the data folder stays independent from {app}.
AppId={code:GetApplicationId}
AppName=Kitten Vault
AppVersion={#AppVersion}
AppVerName=Kitten Vault {#AppLabel}
AppPublisher=Open Kitten
VersionInfoVersion={#AppVersion}.0
AppComments=Portage Rust (egui) de Kitten Vault {#AppLabel}
DefaultDirName={autopf}\Open Kitten\Kitten Vault
DefaultGroupName=Kitten Vault
; Per-user by default, with no mode selection dialog.
; Administrators can still request an all-users install with /ALLUSERS.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
UsePreviousPrivileges=no
ChangesAssociations=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableProgramGroupPage=yes
DisableWelcomePage=no
UsePreviousAppDir=yes
UsePreviousLanguage=no
ShowLanguageDialog=no
CloseApplications=no
RestartApplications=no
AppMutex=OpenKitten.KittenVault
OutputDir={#OutputPath}
OutputBaseFilename=KittenVault-{#AppLabel}-setup-x64
UninstallDisplayIcon={app}\kitten-vault.ico
LicenseFile=..\LICENSE
SetupIconFile=branding\kitten-vault.ico
WizardStyle=modern dark hidebevels includetitlebar
WizardBackColor=#151226
WizardImageBackColor=#0b0c1a
WizardImageFile=branding\wizard-panel.png
WizardSmallImageFile=branding\header-mark.png
Compression=lzma2
SolidCompression=yes
[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh"; MessagesFile: "locales\ChineseSimplified.isl"
Name: "hi"; MessagesFile: "locales\Hindi.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "ar"; MessagesFile: "compiler:Languages\Arabic.isl"
Name: "bn"; MessagesFile: "locales\Bengali.isl"
Name: "pt"; MessagesFile: "compiler:Languages\Portuguese.isl"
Name: "id"; MessagesFile: "locales\Indonesian.isl"
Name: "ur"; MessagesFile: "locales\Urdu.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "nl"; MessagesFile: "compiler:Languages\Dutch.isl"
Name: "da"; MessagesFile: "compiler:Languages\Danish.isl"
Name: "sv"; MessagesFile: "compiler:Languages\Swedish.isl"
Name: "nb"; MessagesFile: "compiler:Languages\Norwegian.isl"
Name: "fi"; MessagesFile: "compiler:Languages\Finnish.isl"
Name: "pl"; MessagesFile: "compiler:Languages\Polish.isl"
Name: "cs"; MessagesFile: "compiler:Languages\Czech.isl"
Name: "sk"; MessagesFile: "compiler:Languages\Slovak.isl"
Name: "sl"; MessagesFile: "compiler:Languages\Slovenian.isl"
Name: "hu"; MessagesFile: "compiler:Languages\Hungarian.isl"
Name: "bg"; MessagesFile: "compiler:Languages\Bulgarian.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "ja"; MessagesFile: "compiler:Languages\Japanese.isl"
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "ca"; MessagesFile: "compiler:Languages\Catalan.isl"
Name: "th"; MessagesFile: "compiler:Languages\Thai.isl"

#include "localized-messages.iss"
[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopShortcut}"; Flags: unchecked
[Registry]
; .pmvault association: double-click opens the vault in Kitten Vault.
Root: HKA; Subkey: "Software\Classes\{code:GetVaultExtension}"; ValueType: string; ValueName: ""; ValueData: "{code:GetVaultProgId}"; Flags: createvalueifdoesntexist uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\{code:GetVaultExtension}\OpenWithProgids"; ValueType: string; ValueName: "{code:GetVaultProgId}"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\{code:GetVaultProgId}"; ValueType: string; ValueName: ""; ValueData: "{cm:VaultFileType}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{code:GetVaultProgId}\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\kitten-vault.ico,0"
Root: HKA; Subkey: "Software\Classes\{code:GetVaultProgId}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\kitten-vault.exe"" ""%1"""
[Files]
Source: "{#PackageDir}\kitten-vault.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "branding\kitten-vault.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "installed.mode"; DestDir: "{app}"; Flags: ignoreversion
Source: "user.scope"; DestDir: "{app}"; DestName: "installed.scope"; Flags: ignoreversion; Check: not IsAdminInstallMode
Source: "machine.scope"; DestDir: "{app}"; DestName: "installed.scope"; Flags: ignoreversion; Check: IsAdminInstallMode
[Icons]
Name: "{autoprograms}\Kitten Vault"; Filename: "{app}\kitten-vault.exe"; IconFilename: "{app}\kitten-vault.ico"; Check: not IsValidation
Name: "{autodesktop}\Kitten Vault"; Filename: "{app}\kitten-vault.exe"; IconFilename: "{app}\kitten-vault.ico"; Tasks: desktopicon; Check: not IsValidation
[Run]
Filename: "{app}\kitten-vault.exe"; Description: "{cm:OpenVault}"; Flags: nowait postinstall skipifsilent; Check: not IsValidation
[Code]
function OpenProcess(Access: Cardinal; Inherit: Boolean; ProcessId: Cardinal): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Handle: THandle; Milliseconds: Cardinal): Cardinal;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function IsValidation: Boolean;
begin
  Result := ExpandConstant('{param:VALIDATION|0}') = '1';
end;
function GetApplicationId(Param: String): String;
begin
  if IsValidation then
    Result := 'OpenKitten.KittenVault.Validation'
  else
    Result := 'OpenKitten.KittenVault';
end;
function GetVaultExtension(Param: String): String;
begin
  if IsValidation then
    Result := '.pmvault-kitten-validation'
  else
    Result := '.pmvault';
end;
function GetVaultProgId(Param: String): String;
begin
  if IsValidation then
    Result := 'KittenVault.Validation.Vault'
  else
    Result := 'KittenVault.Vault';
end;
function InitializeSetup: Boolean;
var
  WaitParameter: String;
  ProcessId: Integer;
  ProcessHandle: THandle;
begin
  Log('Kitten Vault setup language: ' + ActiveLanguage);
  Result := True;
  WaitParameter := ExpandConstant('{param:UPDATEWAITPID|}');
  if WaitParameter <> '' then
  begin
    ProcessId := StrToIntDef(WaitParameter, 0);
    if ProcessId <= 0 then
    begin
      Result := False;
      Exit;
    end;
    ProcessHandle := OpenProcess($00100000, False, ProcessId);
    if ProcessHandle = 0 then
    begin
      { ERROR_INVALID_PARAMETER means the old process has already exited. }
      Result := DLLGetLastError = 87;
      Exit;
    end;
    try
      Log('Automatic update waiting for the previous process.');
      Result := WaitForSingleObject(ProcessHandle, 30000) = 0;
      if Result then
        Log('Automatic update: previous process exited.')
      else
        Log('Automatic update cancelled: previous process did not exit.');
    finally
      CloseHandle(ProcessHandle);
    end;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if DirExists(ExpandConstant('{app}\data')) and
     not FileExists(ExpandConstant('{app}\installed.mode')) then
    Result := CustomMessage('PortableFolderError');
end;
