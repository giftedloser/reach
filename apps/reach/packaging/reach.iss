; Reach Windows installer (Inno Setup 6).
;   cargo build --locked --profile dist -p reach
;   scripts\package.ps1 -Apps reach
; Installs per user by default (no admin prompt); the first page offers
; "Install for all users". Upgrades in place: a running Reach is closed (it
; gives its screen edge back) and restarted after the update.
;
; Start with Windows: on by default, as a dock should be there when you sign
; in. It is the same Run entry Reach's Settings > Dock > Start with Windows
; turns on and off; uninstalling removes it.
;
; Uninstalling keeps Reach's settings and library (%APPDATA%\Reach) and the
; passwords it saved in Windows Credential Manager. Remove credentials in
; Reach first to delete those.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\..\..\target\dist\reach.exe"
#endif
#ifndef Notices
  #error Third-party notices missing: build the installer with scripts\package.ps1, which generates them.
#endif
#define AppName "Reach"
#define AppExe "Reach.exe"

[Setup]
; Never change AppId: it is how upgrades find the existing install.
AppId={{B3C7E2A1-5D4F-4A86-9E13-7F2C0B8D6A54}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Marshall Jarvis (giftedloser)
AppPublisherURL=https://github.com/giftedloser/reach
AppSupportURL=https://github.com/giftedloser/reach/issues
VersionInfoVersion={#AppVersion}
VersionInfoProductName={#AppName}
VersionInfoDescription={#AppName} installer
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
DisableReadyPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
WizardSizePercent=100
SetupIconFile=..\assets\icon\reach.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
OutputDir=..\..\..\dist
OutputBaseFilename=Reach-{#AppVersion}-windows-x64-setup
Compression=lzma2/ultra64
SolidCompression=yes
CloseApplications=yes
RestartApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
english.TaskStartup=Start Reach when you sign in
english.TaskDesktop=Create a desktop shortcut
english.GroupIntegration=Integration:
english.LaunchNow=Launch Reach

[Tasks]
Name: "startup"; Description: "{cm:TaskStartup}"; GroupDescription: "{cm:GroupIntegration}"
Name: "desktopicon"; Description: "{cm:TaskDesktop}"; GroupDescription: "{cm:GroupIntegration}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "{#Notices}"; DestDir: "{app}"; DestName: "THIRD-PARTY-NOTICES.txt"; Flags: ignoreversion
Source: "..\..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "dev.loserlabs.Reach"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; Start with Windows: the value Reach's own setting reads and writes.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Reach"; ValueData: """{app}\{#AppExe}"""; Tasks: startup; Flags: uninsdeletevalue
; App Paths: lets Win+R and Start find "reach".
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\{#AppExe}"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe}"; Flags: uninsdeletekey

[InstallDelete]
; A Reach.exe renamed aside to replace it while an old process held it.
Type: files; Name: "{app}\{#AppExe}.old*"

[UninstallDelete]
Type: dirifempty; Name: "{app}"

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchNow}"; Flags: nowait postinstall skipifsilent
