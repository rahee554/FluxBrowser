; Flux Browser per-user installer. Build: scripts/build-release.ps1 (passes /DAppVersion and /DStageDir).
; Flux runs it silently to update itself (apps/desktop/src/update.rs) with /WAITPID=<process> and /RELAUNCH=1.
#ifndef AppVersion
  #define AppVersion "0.3.3"
#endif
#define AppTitle "Flux Browser"
; Never change AppGuid: upgrades find the installed copy by it.
#define AppGuid "{{6F1B7C52-3D0E-4A5B-9C7A-D07A4E3B0001}"
#define Exe "flux.exe"
#define DataDir "FluxBrowser"
#define OutName "FluxBrowserSetup-" + AppVersion
#define IconFile "..\assets\brand\app-icon.ico"
#define Site "https://rahee554.github.io/FluxBrowser/"
#define Repo "https://github.com/rahee554/FluxBrowser"
; The same id the program gives its windows (apps/desktop/src/notify.rs), so a pinned icon and the window are one.
#define Aumid "Flux.Browser"
; The name of our links for Windows (apps/desktop/src/links.rs). Never change it: the choice of the user is kept under it.
#define ProgId "FluxHTML"
#define Client "Software\Clients\StartMenuInternet\" + AppTitle
#ifndef StageDir
  #define StageDir "..\dist\stage"
#endif

[Setup]
AppId={#AppGuid}
AppName={#AppTitle}
AppVersion={#AppVersion}
AppVerName={#AppTitle} {#AppVersion}
AppPublisher=Flux Browser
AppPublisherURL={#Site}
AppSupportURL={#Repo}/issues
AppUpdatesURL={#Repo}/releases
VersionInfoVersion={#AppVersion}
VersionInfoDescription={#AppTitle} Setup
DefaultDirName={localappdata}\Programs\{#AppTitle}
DefaultGroupName={#AppTitle}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableWelcomePage=no
SetupIconFile={#IconFile}
WizardImageFile=wizard.bmp
WizardSmallImageFile=wizard-small.bmp
UninstallDisplayIcon={app}\{#Exe}
UninstallDisplayName={#AppTitle}
OutputDir=..\dist
OutputBaseFilename={#OutName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; The program is 64-bit and WebView2 needs Windows 10 1809 or later.
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes
; Windows reads again which programs open what.
ChangesAssociations=yes
RestartApplications=no
SetupMutex=FluxBrowserSetup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{userprograms}\{#AppTitle}"; Filename: "{app}\{#Exe}"; AppUserModelID: "{#Aumid}"
Name: "{userdesktop}\{#AppTitle}"; Filename: "{app}\{#Exe}"; AppUserModelID: "{#Aumid}"; Tasks: desktopicon

[Registry]
; Written by the program for its notifications.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#Aumid}"; Flags: dontcreatekey uninsdeletekey
; Flux is a browser: Windows offers it for web addresses, and only the user can make it the default one.
Root: HKCU; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueData: "Flux Web Address"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#ProgId}"; ValueType: string; ValueName: "AppUserModelId"; ValueData: "{#Aumid}"
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\Application"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppTitle}"
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\Application"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\{#Exe},0"
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\Application"; ValueType: string; ValueName: "AppUserModelId"; ValueData: "{#Aumid}"
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Exe},0"
Root: HKCU; Subkey: "Software\Classes\{#ProgId}\shell\open\command"; ValueType: string; ValueData: """{app}\{#Exe}"" --open-link ""%1"""
Root: HKCU; Subkey: "{#Client}"; ValueType: string; ValueData: "{#AppTitle}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "{#Client}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#Exe},0"
Root: HKCU; Subkey: "{#Client}\shell\open\command"; ValueType: string; ValueData: """{app}\{#Exe}"""
Root: HKCU; Subkey: "{#Client}\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppTitle}"
Root: HKCU; Subkey: "{#Client}\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "A fast, small browser for Windows."
Root: HKCU; Subkey: "{#Client}\Capabilities"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\{#Exe},0"
Root: HKCU; Subkey: "{#Client}\Capabilities\StartMenu"; ValueType: string; ValueName: "StartMenuInternet"; ValueData: "{#AppTitle}"
Root: HKCU; Subkey: "{#Client}\Capabilities\URLAssociations"; ValueType: string; ValueName: "http"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "{#Client}\Capabilities\URLAssociations"; ValueType: string; ValueName: "https"; ValueData: "{#ProgId}"
Root: HKCU; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppTitle}"; ValueData: "{#Client}\Capabilities"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#Exe}"; Description: "Launch {#AppTitle}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#Exe}"; Flags: nowait skipifnotsilent; Check: Relaunch

[UninstallDelete]
Type: filesandordirs; Name: "{app}\*.flux-old"

[Code]
const
  WebView2Key = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  SYNCHRONIZE = $00100000;

var
  ExePath, UiPath, OldExe, OldUi: String;
  Done: Boolean;

function OpenProcess(Access: DWORD; Inherit: BOOL; Pid: DWORD): THandle; external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(H: THandle; Ms: DWORD): DWORD; external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(H: THandle): BOOL; external 'CloseHandle@kernel32.dll stdcall';

function Relaunch: Boolean;
begin
  Result := ExpandConstant('{param:RELAUNCH|0}') = '1';
end;

function HasVersion(Root: Integer; Key: String): Boolean;
var v: String;
begin
  Result := RegQueryStringValue(Root, Key, 'pv', v) and (v <> '') and (v <> '0.0.0.0');
end;

function WebView2Installed: Boolean;
begin
  Result := HasVersion(HKLM, 'SOFTWARE\WOW6432Node\' + WebView2Key) or HasVersion(HKCU, 'Software\' + WebView2Key);
end;

{ Windows 11 has the WebView2 runtime. Where it is missing it comes from Microsoft, for this user only. }
function InstallWebView2: String;
var rc: Integer;
begin
  Result := '';
  try
    DownloadTemporaryFile('https://go.microsoft.com/fwlink/p/?LinkId=2124703', 'webview2.exe', '', nil);
    if (not Exec(ExpandConstant('{tmp}\webview2.exe'), '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, rc)) or not WebView2Installed then
      Result := 'It could not be installed.';
  except
    Result := 'It could not be downloaded.';
  end;
  if Result <> '' then
    Result := 'Flux needs the Microsoft Edge WebView2 Runtime. ' + Result + #13#10 +
              'Install it from https://developer.microsoft.com/microsoft-edge/webview2/ and run this setup again.';
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var pid: Integer; h: THandle;
begin
  Result := '';
  ExePath := ExpandConstant('{app}\{#Exe}');
  UiPath := ExpandConstant('{app}\ui');
  { An update waits for the Flux that started it to be gone. }
  pid := StrToIntDef(ExpandConstant('{param:WAITPID|0}'), 0);
  if pid > 0 then begin
    h := OpenProcess(SYNCHRONIZE, False, pid);
    if h <> 0 then begin
      WaitForSingleObject(h, 30000);
      CloseHandle(h);
    end;
  end;
  if not WebView2Installed then begin
    if WizardSilent or (MsgBox('{#AppTitle} needs the Microsoft Edge WebView2 Runtime, which is not on this computer.' + #13#10 +
        'Download and install it from Microsoft now?', mbConfirmation, MB_YESNO) = IDYES) then
      Result := InstallWebView2
    else
      Result := 'Flux needs the Microsoft Edge WebView2 Runtime.';
  end;
end;

{ Out of the way, not deleted: a flux.exe that still runs (an AI agent's "flux.exe --mcp") can only be renamed, and the
  version before comes back if this setup fails. Flux deletes what is left at its next start. }
function PutAside(P: String): String;
var n: Integer;
begin
  for n := 0 to 99 do begin
    Result := P + '.' + IntToStr(n) + '.flux-old';
    if (not FileExists(Result)) and (not DirExists(Result)) then break;
  end;
  if not RenameFile(P, Result) then Result := '';
end;

procedure CurStepChanged(s: TSetupStep);
begin
  if s = ssInstall then begin
    { Only beside a Flux: a folder of somebody else may have a "ui" too. }
    if FileExists(ExePath) then begin
      OldExe := PutAside(ExePath);
      if DirExists(UiPath) then OldUi := PutAside(UiPath);
    end;
  end;
  if s = ssPostInstall then begin
    Done := True;
    if OldExe <> '' then DeleteFile(OldExe);
    if OldUi <> '' then DelTree(OldUi, True, True, True);
  end;
end;

procedure DeinitializeSetup;
var rc: Integer;
begin
  if Done then exit;
  if OldUi <> '' then begin
    DelTree(UiPath, True, True, True);
    RenameFile(OldUi, UiPath);
  end;
  if OldExe <> '' then begin
    DeleteFile(ExePath);
    RenameFile(OldExe, ExePath);
  end;
  if Relaunch and (ExePath <> '') and FileExists(ExePath) then
    Exec(ExePath, '', '', SW_SHOWNORMAL, ewNoWait, rc);
end;

procedure CurUninstallStepChanged(s: TUninstallStep);
begin
  if (s = usPostUninstall) and (not UninstallSilent) then
    if MsgBox('Also delete your {#AppTitle} data (tabs, sessions, cookies)?' + #13#10 +
              'Choose No to keep it for a future install.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
    begin
      DelTree(ExpandConstant('{localappdata}\{#DataDir}'), True, True, True);
    end;
end;
