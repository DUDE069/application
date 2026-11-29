; ==============================================================================
; DUDE Utilities - Universal Inno Setup Installer Script
; Produces lightweight, per-user standalone Windows installers with zero admin prompts
; ==============================================================================

#ifndef AppId
  #define AppId "keyboard-sound-effects"
#endif
#ifndef AppName
  #define AppName "Keyboard Sound Studio"
#endif
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef AppExe
  #define AppExe "KeyboardSoundStudio.exe"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\..\..\..\..\..\D\KEY-SOUNDEFFECT\dist\KeyboardSoundStudio"
#endif

[Setup]
AppId={{D069-DUDE-{#AppId}}}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=DUDE069
AppPublisherURL=https://github.com/DUDE069/application
DefaultDirName={localappdata}\Programs\DUDE-Utilities\{#AppId}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputBaseFilename={#AppName}-Setup-v{#AppVersion}
Compression=lzma2/ultra64
SolidCompression=yes
ArchitecturesInstallIn64BitMode=x64compatible
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "startupentry"; Description: "Start automatically when I sign in to Windows"; GroupDescription: "Windows Startup Options:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\DUDE Utilities\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\DUDE Applications\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon
Name: "{userstartup}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: startupentry

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#StringChange(AppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
Type: filesandordirs; Name: "{app}"
