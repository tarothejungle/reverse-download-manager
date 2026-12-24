#define AppVersion "0.2.58"
[Setup]
AppId={{DA96B992-1692-40AE-A989-90C8480E5807}
AppName=RDM - Reverse Download Manager
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\RDM
DefaultGroupName=RDM - Reverse Download Manager
SetupIconFile=..\branding\rdm.ico
VersionInfoProductName=RDM - Reverse Download Manager
VersionInfoDescription=RDM - Reverse Download Manager Installer
VersionInfoVersion={#AppVersion}
VersionInfoProductVersion={#AppVersion}
VersionInfoProductTextVersion={#AppVersion}
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=RDM-Setup-{#AppVersion}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
WizardBackColor=#f7f5f3
WizardSmallImageFile=..\branding\rdm-icon.png
UninstallDisplayIcon={app}\rdm-gui.exe
Uninstallable=yes
UninstallDisplayName=RDM - Reverse Download Manager
; Setup never runs elevated, so links in the user's own folders are safe to follow. A moved
; installation needs them: see CurUninstallStepChanged.
RedirectionGuard=no
CloseApplications=yes
RestartApplications=no
; Tells the shell to drop cached icons, so an upgrade never keeps the previous logo.
ChangesAssociations=yes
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
Source: "..\target\release\rdm-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\rdm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\rdm-server.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\rdm-native-host.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "browser-integration.ps1"; DestDir: "{app}\browser-host"; Flags: ignoreversion
Source: "browser-integration-core.ps1"; DestDir: "{app}\browser-host"; Flags: ignoreversion
Source: "browser-stores.json"; DestDir: "{app}\browser-host"; Flags: ignoreversion
Source: "register-chrome.ps1"; DestDir: "{app}\browser-host"; Flags: ignoreversion
Source: "register-firefox.ps1"; DestDir: "{app}\browser-host"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\LICENSES"; DestName: "RDM-GPL-3.0.txt"; Flags: ignoreversion
Source: "..\LICENSES\Apache-2.0.txt"; DestDir: "{app}\LICENSES"; Flags: ignoreversion
; One folder per browser. Inno stores the shared Chromium files only once.
Source: "..\browser-extension\*"; DestDir: "{app}\Ekstensi Browser\Chrome"; Excludes: "*.test.*,README.md"; Flags: ignoreversion recursesubdirs
Source: "..\browser-extension\*"; DestDir: "{app}\Ekstensi Browser\Edge"; Excludes: "*.test.*,README.md"; Flags: ignoreversion recursesubdirs
Source: "..\browser-extension\*"; DestDir: "{app}\Ekstensi Browser\Brave"; Excludes: "*.test.*,README.md"; Flags: ignoreversion recursesubdirs
Source: "..\firefox-extension\*"; DestDir: "{app}\Ekstensi Browser\Firefox"; Excludes: "*.test.*,README.md"; Flags: ignoreversion recursesubdirs
Source: "baca-dulu.txt"; DestDir: "{app}\Ekstensi Browser"; DestName: "BACA DULU.txt"; Flags: ignoreversion
; Browsers load unpacked extensions in place, so folders from older releases stay current while they exist.
Source: "..\browser-extension\*"; DestDir: "{app}\browser-extension"; Check: DirExists(ExpandConstant('{app}\browser-extension')); Excludes: "*.test.*,README.md"; Flags: ignoreversion recursesubdirs
Source: "..\firefox-extension\*"; DestDir: "{app}\firefox-extension"; Check: DirExists(ExpandConstant('{app}\firefox-extension')); Excludes: "*.test.*,README.md"; Flags: ignoreversion recursesubdirs
[Tasks]
Name: "browserchrome"; Description: "Tawarkan ekstensi Chrome"; Flags: unchecked; Check: ChromeStoreReady
Name: "browseredge"; Description: "Tawarkan ekstensi Edge"; Flags: unchecked; Check: EdgeStoreReady
Name: "browserbrave"; Description: "Tawarkan ekstensi Brave"; Flags: unchecked; Check: BraveStoreReady
Name: "browseropera"; Description: "Tawarkan ekstensi Opera"; Flags: unchecked; Check: OperaStoreReady
[Icons]
Name: "{group}\RDM - Reverse Download Manager"; Filename: "{app}\rdm-gui.exe"
Name: "{autodesktop}\RDM - Reverse Download Manager"; Filename: "{app}\rdm-gui.exe"
Name: "{group}\Uninstall RDM - Reverse Download Manager"; Filename: "{uninstallexe}"
Name: "{group}\Hubungkan Chrome (manual)"; Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\browser-host\register-chrome.ps1"" -InstallDir ""{app}"""
Name: "{group}\Folder ekstensi browser"; Filename: "{app}\Ekstensi Browser"
Name: "{group}\Hubungkan Firefox (manual)"; Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\browser-host\register-firefox.ps1"" -InstallDir ""{app}"""
[InstallDelete]
Type: files; Name: "{app}\video-tools\node.exe"; Check: OldNodeFile('node.exe', '48d1892809ac34d21aed7b21b3fbf6d6a4273b34a6637215e02f2d8fcefcb38e')
Type: files; Name: "{app}\video-tools\node-LICENSE.txt"; Check: OldNodeFile('node-LICENSE.txt', '64baf6633cdbe45fcb8c0cabcb9c278b325b1ff1f828b51481d4e4e2b4c8c7c6')
Type: files; Name: "{group}\Reverse Download Manager.lnk"
Type: files; Name: "{group}\Uninstall Reverse Download Manager.lnk"
Type: files; Name: "{autodesktop}\Reverse Download Manager.lnk"
Type: files; Name: "{group}\Daftarkan Chrome.lnk"
Type: files; Name: "{group}\Folder ekstensi Chrome.lnk"
Type: files; Name: "{group}\Folder ekstensi RDM.lnk"
Type: files; Name: "{group}\Folder ekstensi Firefox.lnk"
; Program files from releases before 0.2.57, when the app was called RDLM.
Type: files; Name: "{app}\rdlm-gui.exe"
Type: files; Name: "{app}\rdlm.exe"
Type: files; Name: "{app}\rdlm-server.exe"
Type: files; Name: "{app}\rdlm-native-host.exe"
; Files that moved to browser-host and LICENSES.
Type: files; Name: "{app}\LICENSE"
Type: files; Name: "{app}\installer\browser-integration.ps1"
Type: files; Name: "{app}\installer\browser-integration-core.ps1"
Type: files; Name: "{app}\installer\browser-stores.json"
Type: files; Name: "{app}\installer\register-chrome.ps1"
Type: files; Name: "{app}\installer\register-firefox.ps1"
Type: dirifempty; Name: "{app}\installer"
[Registry]
; Browser integration cleanup checks ownership before removing RDM keys.
[Run]
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File ""{app}\browser-host\register-chrome.ps1"" -InstallDir ""{app}"" -Automatic"; Flags: runhidden waituntilterminated
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File ""{app}\browser-host\register-firefox.ps1"" -InstallDir ""{app}"""; Flags: runhidden waituntilterminated
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\browser-host\browser-integration.ps1"" -Action Install -Browsers chrome -InstallDir ""{app}"" -OpenStore"; Tasks: browserchrome; Flags: runhidden waituntilterminated skipifsilent
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\browser-host\browser-integration.ps1"" -Action Install -Browsers edge -InstallDir ""{app}"" -OpenStore"; Tasks: browseredge; Flags: runhidden waituntilterminated skipifsilent
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\browser-host\browser-integration.ps1"" -Action Install -Browsers brave -InstallDir ""{app}"" -OpenStore"; Tasks: browserbrave; Flags: runhidden waituntilterminated skipifsilent
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\browser-host\browser-integration.ps1"" -Action Install -Browsers opera -InstallDir ""{app}"" -OpenStore"; Tasks: browseropera; Flags: runhidden waituntilterminated skipifsilent
Filename: "{app}\rdm-gui.exe"; Description: "Buka RDM"; Flags: nowait postinstall skipifsilent
[UninstallRun]
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\browser-host\register-firefox.ps1"" -InstallDir ""{app}"" -Remove"; Flags: runhidden skipifdoesntexist waituntilterminated; RunOnceId: "RDMRemoveFirefoxIntegration"
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\browser-host\browser-integration.ps1"" -Action Remove -InstallDir ""{app}"""; Flags: runhidden skipifdoesntexist waituntilterminated; RunOnceId: "RDMRemoveBrowserIntegration"
Filename: "{app}\rdm.exe"; Parameters: "exit"; Flags: runhidden skipifdoesntexist waituntilterminated; RunOnceId: "RDMGracefulExit"
[Code]
var
  BrowserReady: array[0..3] of Boolean;
  MovedDir: String;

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

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  OldCli: String;
  ResultCode, Attempt: Integer;
begin
  Result := '';
  // The old executables have other names, so a running copy must close first.
  OldCli := ExpandConstant('{app}\rdlm.exe');
  if not FileExists(OldCli) then exit;
  Exec(OldCli, 'exit', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  // Deleting the program file succeeds only once that copy has really ended.
  for Attempt := 1 to 40 do begin
    if not FileExists(ExpandConstant('{app}\rdlm-gui.exe')) or DeleteFile(ExpandConstant('{app}\rdlm-gui.exe')) then exit;
    Sleep(250);
  end;
  Result := 'RDM versi lama masih berjalan. Tutup lewat ikon tray (Keluar), lalu jalankan installer ini lagi.';
end;

// The uninstall log holds the paths from installation. If the user moved the folder
// since then, a temporary link at the old path lets the log find the files.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  AppDir, RealDir: String;
  ResultCode: Integer;
begin
  if CurUninstallStep <> usUninstall then exit;
  AppDir := ExpandConstant('{app}');
  RealDir := ExtractFileDir(ExpandConstant('{uninstallexe}'));
  if DirExists(AppDir) or not FileExists(RealDir + '\rdm-gui.exe') then exit;
  Exec(ExpandConstant('{cmd}'), '/C mklink /J "' + AppDir + '" "' + RealDir + '"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  if not DirExists(AppDir) then exit;
  MovedDir := RealDir;
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'), '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' +
    AppDir + '\browser-host\browser-integration.ps1" -Action Relocate -InstallDir "' + AppDir + '" -OldDir "' + RealDir + '"',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

procedure DeinitializeUninstall;
begin
  if MovedDir = '' then exit;
  // Both calls remove only the link and an empty folder, never remaining files.
  RemoveDir(ExpandConstant('{app}'));
  RemoveDir(MovedDir);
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
