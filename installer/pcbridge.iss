; Inno Setup script for PCBridge (Windows)
#define AppName "PCBridge"
#define AppVersion "0.1.0"
#define AppPublisher "heavenlytalisman"
#define AppExeName "PCBridge.exe"

[Setup]
AppId={{8D6B4F7A-9C3E-4A12-B8E1-4F2C9A71E305}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=PCBridge-Setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
CloseApplications=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"
Name: "autostart"; Description: "Start PCBridge automatically with Windows"; GroupDescription: "Startup:"
Name: "firewall"; Description: "Allow PCBridge through Windows Firewall (Private Wi-Fi, TCP 7878)"; GroupDescription: "Network:"

[Files]
Source: "..\pc-daemon\target\release\pc-daemon.exe"; DestDir: "{app}"; DestName: "{#AppExeName}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "PCBridge"; ValueData: """{app}\{#AppExeName}"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -Command ""Get-NetFirewallRule -DisplayName 'PCBridge' -ErrorAction SilentlyContinue | Remove-NetFirewallRule; New-NetFirewallRule -DisplayName 'PCBridge' -Direction Inbound -Protocol TCP -LocalPort 7878 -Profile Private -Action Allow | Out-Null"""; Flags: runhidden waituntilterminated; Tasks: firewall
Filename: "{app}\{#AppExeName}"; Description: "Launch {#AppName}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/F /IM {#AppExeName}"; Flags: runhidden; RunOnceId: "KillPCBridge"
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -Command ""Get-NetFirewallRule -DisplayName 'PCBridge' -ErrorAction SilentlyContinue | Remove-NetFirewallRule"""; Flags: runhidden; RunOnceId: "RemoveFirewallRule"

[Code]
function InitializeSetup(): Boolean;
var
  ResultCode: Integer;
begin
  // Stop any previously running PCBridge or pc-daemon instance before upgrading
  Exec('taskkill.exe', '/F /IM PCBridge.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM pc-daemon.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := True;
end;
