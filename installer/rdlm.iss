#define AppVersion "0.2.56"
[Setup]
AppId={{DA96B992-1692-40AE-A989-90C8480E5807}
AppName=RDM - Reverse Download Manager
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\RDLM
DefaultGroupName=RDM - Reverse Download Manager
SetupIconFile=..\branding\rdlm.ico
VersionInfoProductName=RDM - Reverse Download Manager
VersionInfoDescription=RDM - Reverse Download Manager Installer
VersionInfoVersion={#AppVersion}
VersionInfoProductVersion={#AppVersion}
VersionInfoProductTextVersion={#AppVersion}
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=RDM-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
WizardBackColor=#f7f5f3
WizardSmallImageFile=..\branding\rdlm-icon.png
UninstallDisplayIcon={app}\rdlm-gui.exe
Uninstallable=yes
UninstallDisplayName=RDM - Reverse Download Manager
CloseApplications=yes
RestartApplications=no
AppVerName=RDM - Reverse Download Manager {#AppVersion}
[Files]
Source: "..\target\release\video-tools\yt-dlp.exe"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\qjs.exe"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\avcodec-62.dll"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\avdevice-62.dll"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\avfilter-11.dll"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\avformat-62.dll"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\avutil-60.dll"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\swresample-6.dll"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\swscale-9.dll"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\ffmpeg.exe"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\ffprobe.exe"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\qjs-LICENSE.txt"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\video-tools\LICENSE.txt"; DestDir: "{app}\video-tools"; DestName: "ffmpeg-LICENSE.txt"; Flags: ignoreversion
Source: "..\target\release\video-tools\yt-dlp-LICENSE.txt"; DestDir: "{app}\video-tools"; Flags: ignoreversion
Source: "..\target\release\rdlm-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\rdlm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\rdlm-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\rdlm-native-host.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "browser-integration.ps1"; DestDir: "{app}\installer"; Flags: ignoreversion
Source: "browser-integration-core.ps1"; DestDir: "{app}\installer"; Flags: ignoreversion
Source: "browser-stores.json"; DestDir: "{app}\installer"; Flags: ignoreversion
Source: "register-chrome.ps1"; DestDir: "{app}\installer"; Flags: ignoreversion
Source: "register-firefox.ps1"; DestDir: "{app}\installer"; Flags: ignoreversion
Source: "..\firefox-extension\*"; DestDir: "{app}\firefox-extension"; Excludes: "*.test.*,README.md"; Flags: ignoreversion recursesubdirs
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSES\Apache-2.0.txt"; DestDir: "{app}\LICENSES"; Flags: ignoreversion
Source: "..\browser-extension\*"; DestDir: "{app}\browser-extension"; Excludes: "*.test.*,README.md"; Flags: ignoreversion recursesubdirs
[Tasks]
Name: "browserchrome"; Description: "Tawarkan ekstensi Chrome"; Flags: unchecked; Check: ChromeStoreReady
Name: "browseredge"; Description: "Tawarkan ekstensi Edge"; Flags: unchecked; Check: EdgeStoreReady
Name: "browserbrave"; Description: "Tawarkan ekstensi Brave"; Flags: unchecked; Check: BraveStoreReady
Name: "browseropera"; Description: "Tawarkan ekstensi Opera"; Flags: unchecked; Check: OperaStoreReady
[Icons]
Name: "{group}\RDM - Reverse Download Manager"; Filename: "{app}\rdlm-gui.exe"
Name: "{autodesktop}\RDM - Reverse Download Manager"; Filename: "{app}\rdlm-gui.exe"
Name: "{group}\Uninstall RDM - Reverse Download Manager"; Filename: "{uninstallexe}"
Name: "{group}\Hubungkan Chrome (manual)"; Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\installer\register-chrome.ps1"" -InstallDir ""{app}"""
Name: "{group}\Folder ekstensi RDM"; Filename: "{app}\browser-extension"
Name: "{group}\Hubungkan Firefox (manual)"; Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\installer\register-firefox.ps1"" -InstallDir ""{app}"""
Name: "{group}\Folder ekstensi Firefox"; Filename: "{app}\firefox-extension"
[InstallDelete]
Type: files; Name: "{app}\video-tools\node.exe"; Check: OldNodeFile('node.exe', '48d1892809ac34d21aed7b21b3fbf6d6a4273b34a6637215e02f2d8fcefcb38e')
Type: files; Name: "{app}\video-tools\node-LICENSE.txt"; Check: OldNodeFile('node-LICENSE.txt', '64baf6633cdbe45fcb8c0cabcb9c278b325b1ff1f828b51481d4e4e2b4c8c7c6')
Type: files; Name: "{group}\Reverse Download Manager.lnk"
Type: files; Name: "{group}\Uninstall Reverse Download Manager.lnk"
Type: files; Name: "{autodesktop}\Reverse Download Manager.lnk"
Type: files; Name: "{group}\Daftarkan Chrome.lnk"
Type: files; Name: "{group}\Folder ekstensi Chrome.lnk"
[Registry]
; Browser integration cleanup checks ownership before removing RDLM keys.
[Run]
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File ""{app}\installer\register-chrome.ps1"" -InstallDir ""{app}"" -Automatic"; Flags: runhidden waituntilterminated
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File ""{app}\installer\register-firefox.ps1"" -InstallDir ""{app}"""; Flags: runhidden waituntilterminated
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\installer\browser-integration.ps1"" -Action Install -Browsers chrome -InstallDir ""{app}"" -OpenStore"; Tasks: browserchrome; Flags: runhidden waituntilterminated skipifsilent
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\installer\browser-integration.ps1"" -Action Install -Browsers edge -InstallDir ""{app}"" -OpenStore"; Tasks: browseredge; Flags: runhidden waituntilterminated skipifsilent
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\installer\browser-integration.ps1"" -Action Install -Browsers brave -InstallDir ""{app}"" -OpenStore"; Tasks: browserbrave; Flags: runhidden waituntilterminated skipifsilent
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\installer\browser-integration.ps1"" -Action Install -Browsers opera -InstallDir ""{app}"" -OpenStore"; Tasks: browseropera; Flags: runhidden waituntilterminated skipifsilent
Filename: "{app}\rdlm-gui.exe"; Description: "Buka RDM"; Flags: nowait postinstall skipifsilent
[UninstallRun]
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\installer\register-firefox.ps1"" -InstallDir ""{app}"" -Remove"; Flags: runhidden skipifdoesntexist waituntilterminated; RunOnceId: "RDLMRemoveFirefoxIntegration"
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\installer\browser-integration.ps1"" -Action Remove -InstallDir ""{app}"""; Flags: runhidden skipifdoesntexist waituntilterminated; RunOnceId: "RDLMRemoveBrowserIntegration"
Filename: "{app}\rdlm.exe"; Parameters: "exit"; Flags: runhidden skipifdoesntexist waituntilterminated; RunOnceId: "RDLMGracefulExit"
[Code]
var
  BrowserReady: array[0..3] of Boolean;

function OldNodeFile(Name, Hash: String): Boolean;
var Path: String;
begin
  Path := ExpandConstant('{app}\video-tools\') + Name;
  Result := FileExists(Path) and (Lowercase(GetSHA256OfFile(Path)) = Hash);
end;

procedure InitializeWizard;
var
  Names: array[0..3] of String;
  Index, ResultCode: Integer;
  Parameters: String;
begin
  ExtractTemporaryFile('browser-integration.ps1');
  ExtractTemporaryFile('browser-integration-core.ps1');
  ExtractTemporaryFile('browser-stores.json');
  Names[0] := 'chrome';
  Names[1] := 'edge';
  Names[2] := 'brave';
  Names[3] := 'opera';
  for Index := 0 to 3 do begin
    Parameters := '-NoProfile -ExecutionPolicy Bypass -File "' + ExpandConstant('{tmp}\browser-integration.ps1') +
      '" -Action Check -Browsers ' + Names[Index];
    BrowserReady[Index] := Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
      Parameters, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
  end;
end;

function ChromeStoreReady: Boolean;
begin
  Result := BrowserReady[0];
end;

function EdgeStoreReady: Boolean;
begin
  Result := BrowserReady[1];
end;

function BraveStoreReady: Boolean;
begin
  Result := BrowserReady[2];
end;

function OperaStoreReady: Boolean;
begin
  Result := BrowserReady[3];
end;
