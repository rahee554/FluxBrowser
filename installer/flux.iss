; Flux Browser per-user installer. Build: scripts/build-release.ps1 (passes /DAppVersion and /DStageDir).
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#define AppTitle "Flux Browser"
; Never change AppGuid: upgrades find the installed copy by it.
#define AppGuid "{{6F1B7C52-3D0E-4A5B-9C7A-D07A4E3B0001}"
#define Exe "flux.exe"
#define DataDir "FluxBrowser"
; The name before the rebrand: profiles from that time stay in this folder.
#define OldName "Dotlane"
#define OutName "FluxBrowserSetup-" + AppVersion
#define IconFile "..\assets\brand\app-icon.ico"
#ifndef StageDir
  #define StageDir "..\dist\stage"
#endif

[Setup]
AppId={#AppGuid}
AppName={#AppTitle}
AppVersion={#AppVersion}
AppPublisher=Flux Browser
DefaultDirName={localappdata}\Programs\{#AppTitle}
DefaultGroupName={#AppTitle}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
SetupIconFile={#IconFile}
WizardImageFile=wizard.bmp
WizardSmallImageFile=wizard-small.bmp
UninstallDisplayIcon={app}\{#Exe}
OutputDir=..\dist
OutputBaseFilename={#OutName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes

[Files]
Source: "{#StageDir}\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[InstallDelete]
Type: files; Name: "{app}\dotlane.exe"
Type: files; Name: "{userprograms}\{#OldName}.lnk"

[Icons]
Name: "{userprograms}\{#AppTitle}"; Filename: "{app}\{#Exe}"

[Run]
Filename: "{app}\{#Exe}"; Description: "Launch {#AppTitle}"; Flags: nowait postinstall skipifsilent

[Code]
function WebView2Installed: Boolean;
var v: String;
begin
  Result := False;
  if RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', v) then Result := (v <> '') and (v <> '0.0.0.0');
  if (not Result) and RegQueryStringValue(HKCU, 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', v) then Result := (v <> '') and (v <> '0.0.0.0');
end;

function InitializeSetup: Boolean;
var rc: Integer;
begin
  Result := True;
  if not WebView2Installed then
    if MsgBox('{#AppTitle} needs the Microsoft Edge WebView2 Runtime, which was not found.' + #13#10 +
              'Open the download page now? Install the runtime, then run this installer again.',
              mbConfirmation, MB_YESNO) = IDYES then
    begin
      ShellExec('open', 'https://go.microsoft.com/fwlink/p/?LinkId=2124703', '', '', SW_SHOW, ewNoWait, rc);
      Result := False;
    end;
end;

procedure CurUninstallStepChanged(s: TUninstallStep);
begin
  if (s = usPostUninstall) and (not UninstallSilent) then
    if MsgBox('Also delete your {#AppTitle} data (tabs, sessions, cookies)?' + #13#10 +
              'Choose No to keep it for a future install.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
    begin
      DelTree(ExpandConstant('{localappdata}\{#DataDir}'), True, True, True);
      DelTree(ExpandConstant('{localappdata}\{#OldName}'), True, True, True);
    end;
end;
