#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef AppArch
  #define AppArch "x64"
#endif
#ifndef BinaryPath
  #define BinaryPath "..\..\target\release\vellum.exe"
#endif

[Setup]
AppId={{8E92D674-5C41-4A1E-9B0D-7C8E2F41A210}
AppName=Vellum
AppVersion={#AppVersion}
AppPublisher=SusantiYanto
AppPublisherURL=https://github.com/SusantiYanto/Vellum
AppSupportURL=https://github.com/SusantiYanto/Vellum/issues
DefaultDirName={autopf}\Vellum
DefaultGroupName=Vellum
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\..\dist
OutputBaseFilename=Vellum_{#AppVersion}_windows_{#AppArch}-setup
SetupIconFile=..\..\assets\icons\vellum.ico
UninstallDisplayIcon={app}\vellum.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
#if AppArch == "x64"
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "Start Vellum automatically with Windows"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "{#BinaryPath}"; DestDir: "{app}"; DestName: "vellum.exe"; Flags: ignoreversion
Source: "..\..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Vellum"; Filename: "{app}\vellum.exe"; IconFilename: "{app}\vellum.exe"
Name: "{group}\Vellum Settings"; Filename: "{app}\vellum.exe"; Parameters: "--settings"; IconFilename: "{app}\vellum.exe"
Name: "{group}\Uninstall Vellum"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Vellum"; Filename: "{app}\vellum.exe"; Tasks: desktopicon; IconFilename: "{app}\vellum.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Vellum"; ValueData: """{app}\vellum.exe"""; Tasks: autostart; Flags: uninsdeletevalue

[Run]
Filename: "{app}\vellum.exe"; Description: "Launch Vellum"; Flags: nowait postinstall skipifsilent
