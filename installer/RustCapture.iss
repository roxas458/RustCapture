#define AppName "RustCapture"
#ifndef AppVersion
  #define AppVersion "0.1.3"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\RustCapture"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
AppId={{B1E4F6A2-9A2C-4D9A-8B1A-0C4F6A2D1303}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=RustCapture contributors
DefaultDirName={autopf}\RustCapture
DefaultGroupName=RustCapture
DisableProgramGroupPage=yes
OutputDir={#OutputDir}
OutputBaseFilename=RustCapture-Setup-{#AppVersion}-Windows-x64
SetupIconFile=..\assets\rustcapture.ico
UninstallDisplayIcon={app}\rustcapture.exe
ArchitecturesInstallIn64BitMode=x64
ArchitecturesAllowed=x64
PrivilegesRequired=lowest
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
Uninstallable=yes

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Создать ярлык на рабочем столе"; GroupDescription: "Дополнительные значки:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\RustCapture"; Filename: "{app}\rustcapture.exe"
Name: "{autodesktop}\RustCapture"; Filename: "{app}\rustcapture.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rustcapture.exe"; Description: "Запустить RustCapture"; Flags: postinstall nowait skipifsilent
