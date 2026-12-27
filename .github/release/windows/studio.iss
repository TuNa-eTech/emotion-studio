#define Version GetEnv("VERSION")
#define Root GetEnv("GITHUB_WORKSPACE")
#define Package "Emotion-Studio-" + Version + "-windows-x64"
#define Payload Root + "\" + Package

[Setup]
AppId=EmotionStudio
AppName=Emotion Studio
AppVersion={#Version}
AppPublisher=Emotion Studio
AppPublisherURL=https://emotionstudio.dev/
AppSupportURL=https://emotionstudio.dev/
OutputDir={#Root}\packages
OutputBaseFilename={#Package}
MinVersion=10.0.17134
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Emotion Studio
UninstallDisplayIcon={app}\EmotionStudio.ico
SetupIconFile={#Payload}\EmotionStudio.ico
WizardStyle=modern dynamic
WizardImageFile={#GetEnv("RUNNER_TEMP")}\setup-mark.png
WizardSmallImageFile={#Root}\crates\app\assets\brand\mark.png
WizardImageFileDynamicDark={#GetEnv("RUNNER_TEMP")}\setup-mark.png
WizardSmallImageFileDynamicDark={#Root}\crates\app\assets\brand\mark.png
DisableWelcomePage=no
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
Compression=lzma2/fast
SolidCompression=yes
RestartApplications=no

[Messages]
SetupWindowTitle=Emotion Studio
WelcomeLabel1=Install Emotion Studio
WelcomeLabel2=Version {#Version} for Windows%n%nSetup adds Emotion Studio to your Start menu and installs it for your account only.
ClickNext=If Emotion Studio is open, close it first. Choose Install to continue.
ButtonNext=&Install
FinishedHeadingLabel=Emotion Studio is ready
FinishedLabel=Open the app now or find it in the Start menu.
ButtonFinish=&Done
ClickFinish=Choose Done to close Setup.

[Files]
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\Emotion Studio"; Filename: "{app}\emotion-studio.exe"; WorkingDir: "{app}"; IconFilename: "{app}\EmotionStudio.ico"

[Run]
Filename: "{app}\emotion-studio.exe"; WorkingDir: "{app}"; Description: "&Open Emotion Studio"; Flags: postinstall nowait skipifsilent
Filename: "{app}\emotion-studio.exe"; WorkingDir: "{app}"; Flags: nowait skipifnotsilent; Check: IsStudioUpdate; BeforeInstall: LogUpdateLaunch

[Code]
function OpenProcess(Access: LongWord; Inherit: Boolean; ProcessId: LongWord): THandle;
  external 'OpenProcess@kernel32.dll stdcall';
function WaitForSingleObject(Process: THandle; Milliseconds: LongWord): LongWord;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function CloseHandle(Process: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function IsStudioUpdate: Boolean;
begin
  Result := StrToIntDef(ExpandConstant('{param:STUDIOUPDATE|0}'), 0) > 0;
end;

procedure LogUpdateLaunch;
begin
  Log('Launching updated Emotion Studio');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Parent: THandle;
begin
  Result := '';
  if not IsStudioUpdate then Exit;
  { SYNCHRONIZE only. Never terminate a running process or force a reboot. }
  Parent := OpenProcess($00100000, False, StrToInt(ExpandConstant('{param:STUDIOUPDATE}')));
  if Parent = 0 then begin
    { ERROR_INVALID_PARAMETER means the parent already exited. }
    if DLLGetLastError <> 87 then
      Result := 'Close Emotion Studio and try the update again.';
    Exit;
  end;
  try
    if WaitForSingleObject(Parent, 60000) <> 0 then
      Result := 'Close Emotion Studio and try the update again.';
  finally
    CloseHandle(Parent);
  end;
end;
