; Copyright (C) 2026 the Coroq contributors and Indica contributors.
; SPDX-License-Identifier: GPL-3.0-or-later

#ifndef AppVersion
  #error AppVersion is required (build_installer.py passes the display version)
#endif
#ifndef AppSemver
  #define AppSemver AppVersion
#endif
#ifndef AppNumericVersion
  #error AppNumericVersion is required (build_installer.py passes the four-part numeric version)
#endif

[Setup]
AppId={{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}
AppName=Indica
AppVersion={#AppVersion}
AppVerName=Indica {#AppVersion}
AppPublisher=Indica contributors
AppPublisherURL=https://github.com/PoeticInsanity/Indica/releases
AppSupportURL=https://github.com/PoeticInsanity/Indica/releases
AppUpdatesURL=https://github.com/PoeticInsanity/Indica/releases
AppCopyright=Copyright (C) 2026 the Coroq contributors and Indica contributors
VersionInfoVersion={#AppNumericVersion}
VersionInfoCompany=Indica contributors
VersionInfoProductName=Indica
VersionInfoDescription=Indica Setup
DefaultDirName={autopf}\Indica
DefaultGroupName=Indica
UsePreviousAppDir=yes
DisableProgramGroupPage=yes
AllowNoIcons=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
UsePreviousPrivileges=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19044
OutputDir={#OutputDir}
OutputBaseFilename=Indica-Setup-{#AppSemver}
SetupIconFile={#RepoDir}\assets\launcher\indica.ico
UninstallDisplayIcon={app}\Indica.exe
UninstallDisplayName=Indica {#AppVersion}
LicenseFile={#SourceDir}\LICENSE.txt
Compression=lzma2/ultra64
SolidCompression=yes
LZMAUseSeparateProcess=yes
WizardStyle=modern dynamic windows11 excludelightcontrols hidebevels
WizardBackColor=#F4F0FA
WizardBackColorDynamicDark=#07040D
WizardImageFile={#RepoDir}\installer\art\wizard-???.bmp
WizardImageFileDynamicDark={#RepoDir}\installer\art\wizard-???.bmp
WizardImageBackColor=#07040D
WizardImageBackColorDynamicDark=#07040D
WizardSmallImageFile={#RepoDir}\installer\art\wizard-small-*.bmp
WizardSmallImageFileDynamicDark={#RepoDir}\installer\art\wizard-small-*.bmp
WizardImageAlphaFormat=defined
DisableWelcomePage=no
ShowLanguageDialog=auto
LanguageDetectionMethod=uilanguage
CloseApplications=no
RestartApplications=no
SetupLogging=yes
SetupMutex=IndicaSetup,Global\IndicaSetup
#ifdef Sign
SignTool=coroq
SignedUninstaller=yes
#endif

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "ptBR"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "pl"; MessagesFile: "compiler:Languages\Polish.isl"

Name: "zhCN"; MessagesFile: "compiler:Default.isl"

[LangOptions]
zhCN.LanguageName=简体中文
zhCN.LanguageID=$0804

[Messages]
en.WelcomeLabel1=Install [name]
fr.WelcomeLabel1=Installer [name]
de.WelcomeLabel1=[name] installieren
es.WelcomeLabel1=Instalar [name]
it.WelcomeLabel1=Installa [name]
ptBR.WelcomeLabel1=Instalar o [name]
ru.WelcomeLabel1=Установить [name]
pl.WelcomeLabel1=Zainstaluj [name]
zhCN.WelcomeLabel1=安装 [name]
en.WelcomeLabel2=[name/ver] will be installed on this PC.%n%nIndica contains no game. It runs only a game you own, installed from your own lawful copy.
fr.WelcomeLabel2=[name/ver] va être installé sur ce PC.%n%nIndica ne contient aucun jeu. Il ne lance qu’un jeu que vous possédez, installé depuis votre propre copie légale.
de.WelcomeLabel2=[name/ver] wird auf diesem PC installiert.%n%nIndica enthält kein Spiel. Es startet nur ein Spiel, das Ihnen gehört, installiert aus Ihrer eigenen rechtmäßigen Kopie.
es.WelcomeLabel2=[name/ver] se instalará en este PC.%n%nIndica no contiene ningún juego. Solo ejecuta un juego que tengas, instalado desde tu propia copia legal.
it.WelcomeLabel2=[name/ver] verrà installato su questo PC.%n%nIndica non contiene alcun gioco. Avvia solo un gioco che possiedi, installato dalla tua copia legittima.
ptBR.WelcomeLabel2=O [name/ver] será instalado neste PC.%n%nO Indica não contém nenhum jogo. Ele só executa um jogo que você possui, instalado a partir da sua própria cópia legal.
ru.WelcomeLabel2=[name/ver] будет установлен на этот ПК.%n%nIndica не содержит игр. Он запускает только игру, которой вы владеете, установленную с вашей собственной законной копии.
pl.WelcomeLabel2=Na tym PC zostanie zainstalowany [name/ver].%n%nIndica nie zawiera żadnej gry. Uruchamia tylko grę, którą posiadasz, zainstalowaną z Twojej własnej legalnej kopii.
zhCN.WelcomeLabel2=将在本机安装 [name/ver]。%n%nIndica 不包含任何游戏。它只运行你拥有的游戏，且须从你自己的合法副本安装。
en.FinishedHeadingLabel=[name] is installed
fr.FinishedHeadingLabel=[name] est installé
de.FinishedHeadingLabel=[name] ist installiert
es.FinishedHeadingLabel=[name] está instalado
it.FinishedHeadingLabel=[name] è installato
ptBR.FinishedHeadingLabel=O [name] está instalado
ru.FinishedHeadingLabel=[name] установлен
pl.FinishedHeadingLabel=Zainstalowano [name]
zhCN.FinishedHeadingLabel=[name] 已安装
en.FinishedLabel=Next: add the folder of a game you own.
fr.FinishedLabel=Ensuite : ajoutez le dossier d’un jeu que vous possédez.
de.FinishedLabel=Als Nächstes: Fügen Sie den Ordner eines Spiels hinzu, das Ihnen gehört.
es.FinishedLabel=Después: añade la carpeta de un juego que tengas.
it.FinishedLabel=Poi: aggiungi la cartella di un gioco che possiedi.
ptBR.FinishedLabel=Em seguida: adicione a pasta de um jogo que você possui.
ru.FinishedLabel=Дальше: добавьте папку игры, которой вы владеете.
pl.FinishedLabel=Dalej: dodaj folder gry, którą posiadasz.
zhCN.FinishedLabel=下一步：添加你拥有的游戏所在的文件夹。
en.FinishedLabelNoIcons=Next: add the folder of a game you own.
fr.FinishedLabelNoIcons=Ensuite : ajoutez le dossier d’un jeu que vous possédez.
de.FinishedLabelNoIcons=Als Nächstes: Fügen Sie den Ordner eines Spiels hinzu, das Ihnen gehört.
es.FinishedLabelNoIcons=Después: añade la carpeta de un juego que tengas.
it.FinishedLabelNoIcons=Poi: aggiungi la cartella di un gioco che possiedi.
ptBR.FinishedLabelNoIcons=Em seguida: adicione a pasta de um jogo que você possui.
ru.FinishedLabelNoIcons=Дальше: добавьте папку игры, которой вы владеете.
pl.FinishedLabelNoIcons=Dalej: dodaj folder gry, którą posiadasz.
zhCN.FinishedLabelNoIcons=下一步：添加你拥有的游戏所在的文件夹。

[CustomMessages]
en.CloseRunning=Indica is open (%1). Close it and continue uninstalling?
fr.CloseRunning=Indica est ouvert (%1). Le fermer et continuer la désinstallation ?
de.CloseRunning=Indica ist geöffnet (%1). Schließen und die Deinstallation fortsetzen?
es.CloseRunning=Indica está abierto (%1). ¿Cerrarlo y continuar con la desinstalación?
it.CloseRunning=Indica è aperto (%1). Chiuderlo e continuare la disinstallazione?
ptBR.CloseRunning=O Indica está aberto (%1). Fechá-lo e continuar a desinstalação?
ru.CloseRunning=Indica открыт (%1). Закрыть его и продолжить удаление?
pl.CloseRunning=Indica jest otwarty (%1). Zamknąć go i kontynuować odinstalowywanie?
zhCN.CloseRunning=Indica 正在运行 (%1)。要关闭并继续卸载吗？
en.CloseRunningInstall=Indica is open (%1). Close it and continue the installation?
fr.CloseRunningInstall=Indica est ouvert (%1). Le fermer et continuer l’installation ?
de.CloseRunningInstall=Indica ist geöffnet (%1). Schließen und die Installation fortsetzen?
es.CloseRunningInstall=Indica está abierto (%1). ¿Cerrarlo y continuar con la instalación?
it.CloseRunningInstall=Indica è aperto (%1). Chiuderlo e continuare l’installazione?
ptBR.CloseRunningInstall=O Indica está aberto (%1). Fechá-lo e continuar a instalação?
ru.CloseRunningInstall=Indica открыт (%1). Закрыть его и продолжить установку?
pl.CloseRunningInstall=Indica jest otwarty (%1). Zamknąć go i kontynuować instalację?
zhCN.CloseRunningInstall=Indica 正在运行 (%1)。要关闭并继续安装吗？
en.LockedFiles=These files could not be removed now; they will be removed at the next restart of Windows:%n%n%1
fr.LockedFiles=Ces fichiers n’ont pas pu être supprimés tout de suite ; ils le seront au prochain redémarrage de Windows :%n%n%1
de.LockedFiles=Diese Dateien konnten nicht sofort entfernt werden; sie werden beim nächsten Neustart von Windows entfernt:%n%n%1
es.LockedFiles=Estos archivos no se han podido eliminar ahora; se eliminarán en el próximo reinicio de Windows:%n%n%1
it.LockedFiles=Non è stato possibile rimuovere subito questi file; verranno rimossi al prossimo riavvio di Windows:%n%n%1
ptBR.LockedFiles=Estes arquivos não puderam ser removidos agora; serão removidos na próxima reinicialização do Windows:%n%n%1
ru.LockedFiles=Эти файлы не удалось удалить сейчас; они будут удалены при следующей перезагрузке Windows:%n%n%1
pl.LockedFiles=Te pliki zostaną usunięte przy ponownym uruchomieniu Windows:%n%n%1
zhCN.LockedFiles=Windows 重启后将删除以下文件：%n%n%1

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; Complete release tree, including qol/ (pinned QoL runtime + licenses + manifest).
; build_installer.py verifies qol/ against tools/indica-qol/qol-manifest.json before ISCC runs.
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\Indica"; Filename: "{app}\Indica.exe"; WorkingDir: "{app}"; AppUserModelID: "PoeticInsanity.Indica.Launcher"
Name: "{autodesktop}\Indica"; Filename: "{app}\Indica.exe"; WorkingDir: "{app}"; AppUserModelID: "PoeticInsanity.Indica.Launcher"; Tasks: desktopicon

[Run]
Filename: "{app}\Indica.exe"; Description: "{cm:LaunchProgram,Indica}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\Indica.exe"; WorkingDir: "{app}"; Flags: nowait runasoriginaluser; Check: Relaunch

[UninstallDelete]
Type: filesandordirs; Name: "{app}\.indica-*"

[Code]
const
  EntriesKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall';
  OwnEntry = '{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}_is1';

function HasParam(Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Name) = 0 then Result := True;
end;

function ParamValue(Name: String): String;
var
  I: Integer;
begin
  Result := '';
  for I := 1 to ParamCount do
    if CompareText(Copy(ParamStr(I), 1, Length(Name) + 1), Name + '=') = 0 then
    begin
      Result := Copy(ParamStr(I), Length(Name) + 2, MaxInt);
      if (Length(Result) >= 2) and (Result[1] = '"') and (Result[Length(Result)] = '"') then
        Result := Copy(Result, 2, Length(Result) - 2);
    end;
end;

function Relaunch: Boolean;
begin
  Result := WizardSilent and HasParam('/RELAUNCH');
end;

var
  LastPercent: Integer;
  FirstCopy: Boolean;

procedure Report(Phase: String; Done, Total: Integer);
var
  Target: String;
begin
  Target := ParamValue('/PROGRESS');
  if Target = '' then Exit;
  Phase := Phase + ' ' + IntToStr(Done) + ' ' + IntToStr(Total);
  if FirstCopy then Phase := Phase + ' new';
  SaveStringToFile(Target, Phase, False);
end;

function CancelFlagged: Boolean;
var
  Flag: String;
begin
  Flag := ParamValue('/CANCEL');
  Result := (Flag <> '') and FileExists(Flag);
end;

const
  MOVEFILE_DELAY_UNTIL_REBOOT = 4;

function MoveFileExDelete(ExistingFileName: String; NewFileName: Cardinal; Flags: Cardinal): Boolean;
  external 'MoveFileExW@kernel32.dll stdcall';

var
  UninstallList: TArrayOfString;

function IndicaProgram(Name: String): Boolean;
begin
  Name := Lowercase(Name);
  Result := (Name = 'indica.exe') or (Name = 'coroq-cli.exe') or (Name = 'coroq-desktop.exe') or
            (Name = 'coroq-engine.exe') or (Name = 'coroq-engine-znver5.exe') or (Name = 'coroq-engine-znver4.exe') or
            (Name = 'coroq-watch.exe') or (Name = 'coroq-nvprofile.exe') or
            (Name = 'python.exe') or (Name = 'pythonw.exe');
end;

function RunningFromApp(var Ids: TArrayOfString; var Names: String): Integer;
var
  Locator, Service, Items, Item: Variant;
  I: Integer;
  Folder, Path, Name, Id: String;
begin
  Result := 0;
  Names := '';
  SetArrayLength(Ids, 0);
  Folder := Lowercase(AddBackslash(ExpandConstant('{app}')));
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Items := Service.ExecQuery('SELECT ProcessId, Name, ExecutablePath FROM Win32_Process WHERE ' +
      'Name = ''Indica.exe'' OR Name = ''coroq-desktop.exe'' OR Name = ''coroq-cli.exe'' OR ' +
      'Name = ''coroq-engine.exe'' OR Name = ''coroq-engine-znver5.exe'' OR Name = ''coroq-engine-znver4.exe'' OR ' +
      'Name = ''coroq-watch.exe'' OR Name = ''coroq-nvprofile.exe'' OR Name = ''python.exe'' OR Name = ''pythonw.exe''');
    for I := 0 to Items.Count - 1 do
    begin
      Item := Items.ItemIndex(I);
      if VarIsNull(Item.ExecutablePath) then Continue;
      Path := Item.ExecutablePath;
      Name := Item.Name;
      Id := IntToStr(Integer(Item.ProcessId));
      if Copy(Lowercase(Path), 1, Length(Folder)) <> Folder then Continue;
      if not IndicaProgram(Name) then Continue;
      SetArrayLength(Ids, Result + 1);
      Ids[Result] := Id;
      Result := Result + 1;
      if Pos(Name, Names) = 0 then
      begin
        if Names <> '' then Names := Names + ', ';
        Names := Names + Name;
      end;
    end;
  except
    Log('Could not list the running programs: ' + GetExceptionMessage);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Ids: TArrayOfString;
  Names: String;
begin
  Result := '';
  if CancelFlagged then
  begin
    Log('Cancelled by the Indica Setup front-end before the copy.');
    Report('cancelled', 0, 1);
    Result := 'Cancelled.';
    Exit;
  end;
  if RunningFromApp(Ids, Names) <> 0 then
  begin
    Result := FmtMessage(CustomMessage('CloseRunningInstall'), [Names]);
    Exit;
  end;
  Report('copy', 0, 1);
  if CancelFlagged then
  begin
    Report('cancelled', 0, 1);
    Result := 'Cancelled.';
    Exit;
  end;
  FirstCopy := (ParamValue('/CANCEL') <> '') and not DirExists(ExpandConstant('{app}')) and
     not RegKeyExists(HKA, EntriesKey + '\' + OwnEntry);
end;

procedure CurInstallProgressChanged(CurProgress, MaxProgress: Integer);
var
  Percent: Integer;
begin
  if MaxProgress <= 0 then Exit;
  Percent := (CurProgress * 100) div MaxProgress;
  if Percent = LastPercent then Exit;
  LastPercent := Percent;
  Report('copy', CurProgress, MaxProgress);
end;

procedure ListedFiles(FileName: String; var Names: TArrayOfString);
var
  Text: AnsiString;
  Rest, Name: String;
  At, N: Integer;
begin
  SetArrayLength(Names, 0);
  if not LoadStringFromFile(FileName, Text) then Exit;
  Rest := String(Text);
  At := Pos('"files"', Rest);
  if At = 0 then Exit;
  Delete(Rest, 1, At + 6);
  N := 0;
  while True do
  begin
    At := Pos('"', Rest);
    if At = 0 then Exit;
    Delete(Rest, 1, At);
    At := Pos('"', Rest);
    if At = 0 then Exit;
    Name := Copy(Rest, 1, At - 1);
    Delete(Rest, 1, At);
    if (Name = '') or (Pos('..', Name) > 0) or (Pos(':', Name) > 0) or (Pos('\', Name) > 0) or (Copy(Name, 1, 1) = '/') then Continue;
    StringChangeEx(Name, '/', '\', True);
    SetArrayLength(Names, N + 1);
    Names[N] := Name;
    N := N + 1;
  end;
end;

function Listed(Name: String; Names: TArrayOfString): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 0 to GetArrayLength(Names) - 1 do
    if CompareText(Names[I], Name) = 0 then begin Result := True; Exit; end;
end;

procedure RemoveListedFiles;
var
  Names: TArrayOfString;
  I: Integer;
begin
  ListedFiles(ExpandConstant('{app}\indica-files.json'), Names);
  for I := 0 to GetArrayLength(Names) - 1 do
    if FileExists(ExpandConstant('{app}\') + Names[I]) then DeleteFile(ExpandConstant('{app}\') + Names[I]);
end;

var
  PreviousFiles: TArrayOfString;

function NormalizeDir(Path: String): String;
begin
  Path := Trim(Path);
  while (Length(Path) > 1) and (Path[Length(Path)] = '\') do
    Path := Copy(Path, 1, Length(Path) - 1);
  Result := Lowercase(Path);
end;

function SameDir(A, B: String): Boolean;
begin
  Result := (A <> '') and (B <> '') and (NormalizeDir(A) = NormalizeDir(B));
end;

function CommandExe(Command: String): String;
var
  I: Integer;
begin
  Result := '';
  Command := Trim(Command);
  if Command = '' then Exit;
  if Command[1] = '"' then
  begin
    I := Pos('"', Copy(Command, 2, MaxInt));
    if I > 1 then Result := Copy(Command, 2, I - 1);
  end else
  begin
    I := Pos(' ', Command);
    if I > 1 then Result := Copy(Command, 1, I - 1) else Result := Command;
  end;
end;

function CommandDir(Command: String): String;
var
  Exe: String;
begin
  Exe := CommandExe(Command);
  if Exe = '' then Result := '' else Result := ExtractFileDir(Exe);
end;

function ProductEntryHere(Root: Integer; Name, Folder: String): Boolean;
var
  Shown, Command, Where: String;
begin
  Result := False;
  Shown := '';
  RegQueryStringValue(Root, EntriesKey + '\' + Name, 'DisplayName', Shown);
  if (CompareText(Shown, 'Indica') <> 0) and (CompareText(Copy(Shown, 1, 7), 'Indica ') <> 0) and
     (CompareText(Name, OwnEntry) <> 0) then Exit;
  Where := '';
  RegQueryStringValue(Root, EntriesKey + '\' + Name, 'InstallLocation', Where);
  if Where = '' then
  begin
    Command := '';
    RegQueryStringValue(Root, EntriesKey + '\' + Name, 'UninstallString', Command);
    Where := CommandDir(Command);
  end;
  Result := SameDir(Where, Folder);
end;

function EntryAnywhere(Name: String): Boolean;
begin
  Result := RegKeyExists(HKCU32, EntriesKey + '\' + Name) or RegKeyExists(HKCU64, EntriesKey + '\' + Name) or
            RegKeyExists(HKLM32, EntriesKey + '\' + Name) or RegKeyExists(HKLM64, EntriesKey + '\' + Name);
end;

{ On 64-bit Windows the WOW64 registry redirector does not split HKCU\Software (only
  Classes and HKLM\Software), so HKCU32 and HKCU64 name the same physical HKCU Uninstall
  key. HKLM32 and HKLM64 stay distinct physical views. }
function SameRootView(A, B: Integer): Boolean;
begin
  Result := (A = B) or
    (((A = HKCU32) or (A = HKCU64)) and ((B = HKCU32) or (B = HKCU64)));
end;

function CleanEntriesAt(Root: Integer; Folder: String; KeepRoot: Integer; ProtectOwn: Boolean): Integer;
var
  Names: TArrayOfString;
  I: Integer;
  Skip: Boolean;
begin
  Result := 0;
  if not RegGetSubkeyNames(Root, EntriesKey, Names) then Exit;
  for I := 0 to GetArrayLength(Names) - 1 do
  begin
    Skip := False;
    if not ProductEntryHere(Root, Names[I], Folder) then Skip := True
    else if (CompareText(Names[I], OwnEntry) = 0) and (ProtectOwn or SameRootView(Root, KeepRoot)) then Skip := True;
    if not Skip then
      if RegDeleteKeyIncludingSubkeys(Root, EntriesKey + '\' + Names[I]) then
      begin
        Log('Removed a duplicate uninstall entry of this folder: ' + Names[I]);
        Result := Result + 1;
      end else
        Log('Could not remove a duplicate uninstall entry of this folder: ' + Names[I]);
  end;
end;

procedure RemoveOtherEntries;
var
  Folder: String;
begin
  Folder := ExpandConstant('{app}');
  CleanEntriesAt(HKCU32, Folder, -1, True);
  CleanEntriesAt(HKCU64, Folder, -1, True);
  CleanEntriesAt(HKLM32, Folder, -1, True);
  CleanEntriesAt(HKLM64, Folder, -1, True);
end;

function LogField(Text: String; At: Integer): String;
var
  I: Integer;
begin
  Result := Copy(Text, At, 128);
  I := Pos(#0, Result);
  if I > 0 then Result := Copy(Result, 1, I - 1);
end;

function RemoveOtherUninstallers: String;
var
  Find: TFindRec;
  Text: AnsiString;
  Base, Entry: String;
begin
  Result := '';
  if not FindFirst(ExpandConstant('{app}\unins???.dat'), Find) then Exit;
  try
    repeat
      Base := ExpandConstant('{app}\') + ChangeFileExt(Find.Name, '');
      if LoadStringFromFile(Base + '.dat', Text) and (Pos('Inno Setup Uninstall Log', String(Text)) = 1) and
         (LogField(String(Text), 193) = 'Indica') then
      begin
        Entry := LogField(String(Text), 65) + '_is1';
        if CompareText(Entry, OwnEntry) = 0 then Result := Base
        else if not EntryAnywhere(Entry) then
        begin
          DeleteFile(Base + '.exe');
          DeleteFile(Base + '.msg');
          if not FileExists(Base + '.exe') and not FileExists(Base + '.msg') then DeleteFile(Base + '.dat');
        end;
      end;
    until not FindNext(Find);
  finally
    FindClose(Find);
  end;
end;

procedure KeepOneUninstaller;
var
  Own, First: String;
begin
  Own := RemoveOtherUninstallers;
  First := ExpandConstant('{app}\unins000');
  if (Own = '') or FileExists(First + '.exe') or FileExists(First + '.dat') or FileExists(First + '.msg') then Exit;
  if not RenameFile(Own + '.exe', First + '.exe') then Exit;
  if RenameFile(Own + '.dat', First + '.dat') then RenameFile(Own + '.msg', First + '.msg')
  else RenameFile(First + '.exe', Own + '.exe');
end;

procedure WriteFrontEndEntry(Root: Integer; Key, FrontEnd, Folder, Scope: String);
var
  Command: String;
begin
  Command := '"' + FrontEnd + '" /uninstall /scope=' + Scope + ' /target="' + Folder + '"';
  RegWriteStringValue(Root, Key, 'UninstallString', Command);
  RegWriteStringValue(Root, Key, 'QuietUninstallString', Command + ' /S');
  RegWriteStringValue(Root, Key, 'DisplayIcon', ExpandConstant('{app}\Indica.exe'));
  RegWriteStringValue(Root, Key, 'DisplayName', 'Indica {#AppVersion}');
  RegWriteStringValue(Root, Key, 'DisplayVersion', '{#AppVersion}');
  RegWriteStringValue(Root, Key, 'InstallLocation', Folder);
end;

procedure PointUninstallToFrontEnd;
var
  KeepRoot: Integer;
  Found: Boolean;
  Key, FrontEnd, Folder, Scope: String;
begin
  FrontEnd := ExpandConstant('{app}\IndicaSetup.exe');
  if not FileExists(FrontEnd) then Exit;
  Folder := ExpandConstant('{app}');
  Key := EntriesKey + '\' + OwnEntry;
  if IsAdminInstallMode then KeepRoot := HKLM64 else KeepRoot := HKCU64;
  Found := RegValueExists(KeepRoot, Key, 'UninstallString');
  if not Found then
  begin
    if IsAdminInstallMode then
    begin
      if RegValueExists(HKLM32, Key, 'UninstallString') then begin KeepRoot := HKLM32; Found := True; end
      else if RegValueExists(HKCU64, Key, 'UninstallString') then begin KeepRoot := HKCU64; Found := True; end
      else if RegValueExists(HKCU32, Key, 'UninstallString') then begin KeepRoot := HKCU32; Found := True; end;
    end else begin
      if RegValueExists(HKCU32, Key, 'UninstallString') then begin KeepRoot := HKCU32; Found := True; end
      else if RegValueExists(HKLM64, Key, 'UninstallString') then begin KeepRoot := HKLM64; Found := True; end
      else if RegValueExists(HKLM32, Key, 'UninstallString') then begin KeepRoot := HKLM32; Found := True; end;
    end;
  end;
  if Found then
  begin
    if (KeepRoot = HKLM64) or (KeepRoot = HKLM32) then Scope := 'machine' else Scope := 'user';
    WriteFrontEndEntry(KeepRoot, Key, FrontEnd, Folder, Scope);
    Log('Uninstall entry points to ' + FrontEnd);
    CleanEntriesAt(HKCU32, Folder, KeepRoot, False);
    CleanEntriesAt(HKCU64, Folder, KeepRoot, False);
    CleanEntriesAt(HKLM32, Folder, KeepRoot, False);
    CleanEntriesAt(HKLM64, Folder, KeepRoot, False);
  end else
    Log('No own uninstall entry found to point to ' + FrontEnd);
  KeepOneUninstaller;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Current: TArrayOfString;
  I: Integer;
begin
  if CurStep = ssInstall then
  begin
    Report('copy', 0, 1);
    ListedFiles(ExpandConstant('{app}\indica-files.json'), PreviousFiles);
  end;
  if CurStep = ssPostInstall then
  begin
    Report('finish', 0, 1);
    SaveStringToFile(ExpandConstant('{app}\.indica-version'), '{#AppVersion}', False);
    ListedFiles(ExpandConstant('{app}\indica-files.json'), Current);
    if GetArrayLength(Current) > 0 then
      for I := 0 to GetArrayLength(PreviousFiles) - 1 do
        if not Listed(PreviousFiles[I], Current) and FileExists(ExpandConstant('{app}\') + PreviousFiles[I]) then
        begin
          DeleteFile(ExpandConstant('{app}\') + PreviousFiles[I]);
          Log('Removed, no longer part of this release: ' + PreviousFiles[I]);
        end;
  end;
  if CurStep = ssDone then
  begin
    PointUninstallToFrontEnd;
    Report('done', 1, 1);
  end;
end;

procedure RemoveEmptyFolders(Folder: String);
var
  Find: TFindRec;
begin
  if FindFirst(Folder + '\*', Find) then
  begin
    try
      repeat
        if (Find.Name <> '.') and (Find.Name <> '..') and
           ((Find.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0) then
          RemoveEmptyFolders(Folder + '\' + Find.Name);
      until not FindNext(Find);
    finally
      FindClose(Find);
    end;
  end;
  RemoveDir(Folder);
end;

function InitializeUninstall: Boolean;
var
  Ids: TArrayOfString;
  Names: String;
begin
  Result := RunningFromApp(Ids, Names) = 0;
end;

procedure ScheduleLeftovers;
var
  I, Count: Integer;
  App, Path, Shown, ResultFile: String;
  Left, Folders, Script: TStringList;
  Lines: TArrayOfString;
begin
  App := ExpandConstant('{app}');
  Left := TStringList.Create;
  Folders := TStringList.Create;
  Folders.Sorted := True;
  Folders.Duplicates := dupIgnore;
  try
    for I := 0 to GetArrayLength(UninstallList) - 1 do
    begin
      Path := AddBackslash(App) + UninstallList[I];
      StringChangeEx(Path, '/', '\', True);
      if FileExists(Path) and not DeleteFile(Path) then
      begin
        Left.Add(Path);
        Log('not removed: ' + Path);
        Path := ExtractFileDir(Path);
        while (Length(Path) > Length(App)) do
        begin
          Folders.Add(Path);
          Path := ExtractFileDir(Path);
        end;
      end;
    end;
    if Left.Count = 0 then Exit;
    Folders.Add(App);
    Shown := '';
    if IsAdmin then
    begin
      for I := 0 to Left.Count - 1 do
        if not MoveFileExDelete(Left[I], 0, MOVEFILE_DELAY_UNTIL_REBOOT) then
          Log('Could not schedule the removal at the next restart: ' + Left[I]);
      for I := Folders.Count - 1 downto 0 do
        MoveFileExDelete(Folders[I], 0, MOVEFILE_DELAY_UNTIL_REBOOT);
    end else begin
      Script := TStringList.Create;
      try
        Script.Add('@echo off');
        Script.Add('chcp 65001 >nul');
        for I := 0 to Left.Count - 1 do
          Script.Add('del /f /q "' + Left[I] + '" 2>nul');
        for I := Folders.Count - 1 downto 0 do
          if Folders[I] <> App then Script.Add('rmdir "' + Folders[I] + '" 2>nul');
        Script.Add('(goto) 2>nul & del /f /q "%~f0" & rmdir "' + App + '" 2>nul');
        SetArrayLength(Lines, Script.Count);
        for I := 0 to Script.Count - 1 do
          Lines[I] := Script[I];
        Path := AddBackslash(App) + 'indica-cleanup.cmd';
        SaveStringsToUTF8FileWithoutBOM(Path, Lines, False);
        RegWriteStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\RunOnce', 'IndicaCleanup',
          '"' + ExpandConstant('{cmd}') + '" /c ""' + Path + '""');
      finally
        Script.Free;
      end;
    end;
    for I := 0 to Left.Count - 1 do
      Shown := Shown + Copy(Left[I], Length(App) + 2, MaxInt) + #13#10;
    ResultFile := ParamValue('/UNINSTALLRESULT');
    if ResultFile <> '' then
    begin
      Count := Left.Count + 1;
      SetArrayLength(Lines, Count);
      Lines[0] := 'locked';
      for I := 0 to Left.Count - 1 do
        Lines[I + 1] := Left[I];
      SaveStringsToUTF8File(ResultFile, Lines, False);
    end;
    if not UninstallSilent then
      MsgBox(FmtMessage(CustomMessage('LockedFiles'), [Shown]), mbInformation, MB_OK);
  finally
    Left.Free;
    Folders.Free;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  I: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    Report('uninstall', 0, 1);
    ListedFiles(ExpandConstant('{app}\indica-files.json'), UninstallList);
    I := GetArrayLength(UninstallList);
    SetArrayLength(UninstallList, I + 1);
    UninstallList[I] := 'indica-files.json';
    RemoveListedFiles;
  end;
  if CurUninstallStep = usPostUninstall then
  begin
    RemoveOtherEntries;
    RemoveOtherUninstallers;
    ScheduleLeftovers;
    RemoveEmptyFolders(ExpandConstant('{app}'));
  end;
  if CurUninstallStep = usDone then
    Report('done', 1, 1);
end;
