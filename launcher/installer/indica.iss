; Copyright (C) 2026 the Indica contributors.
; SPDX-License-Identifier: GPL-3.0-or-later

#ifndef AppVersion
  #error AppVersion is required (build_installer.py passes it)
#endif

[Setup]
AppId={{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}
AppName=Indica
AppVersion={#AppVersion}
AppVerName=Indica {#AppVersion}
AppPublisher=Coroq contributors and Indica contributors
AppPublisherURL=https://github.com/PoeticInsanity/Indica/releases
AppSupportURL=https://github.com/PoeticInsanity/Indica/releases
AppUpdatesURL=https://github.com/PoeticInsanity/Indica/releases
AppCopyright=Copyright (C) 2026 the Coroq contributors and Indica contributors
#define Core Copy(AppVersion, 1, Pos("-", AppVersion + "-") - 1)
#if Pos("-test.", AppVersion) > 0
  #define NumericVersion Core + "." + Copy(AppVersion, Pos("-test.", AppVersion) + 6, 10)
#else
  #define NumericVersion Core + ".0"
#endif
VersionInfoVersion={#NumericVersion}
VersionInfoCompany=Coroq contributors and Indica contributors
VersionInfoProductName=Indica
VersionInfoDescription=Indica Setup
DefaultDirName={autopf}\Indica
DefaultGroupName=Indica
DisableProgramGroupPage=yes
AllowNoIcons=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog commandline
UsePreviousPrivileges=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19044
OutputDir={#OutputDir}
OutputBaseFilename=Indica-Setup-{#AppVersion}
SetupIconFile={#RepoDir}\assets\launcher\indica.ico
UninstallDisplayIcon={app}\Indica.exe
UninstallDisplayName=Indica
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
en.Runtime=Installing the Microsoft Visual C++ runtime…
fr.Runtime=Installation du runtime Microsoft Visual C++…
de.Runtime=Microsoft Visual C++-Laufzeit wird installiert…
es.Runtime=Instalando el runtime de Microsoft Visual C++…
it.Runtime=Installazione del runtime Microsoft Visual C++…
ptBR.Runtime=Instalando o runtime do Microsoft Visual C++…
ru.Runtime=Установка среды выполнения Microsoft Visual C++…
pl.Runtime=Instalowanie środowiska Microsoft Visual C++…
zhCN.Runtime=正在安装 Microsoft Visual C++ 运行库…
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
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#Redist}"; DestDir: "{tmp}"; DestName: "vc_redist.x64.exe"; Flags: deleteafterinstall; Check: RuntimeNeeded

[Icons]
Name: "{autoprograms}\Indica"; Filename: "{app}\Indica.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\Indica"; Filename: "{app}\Indica.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{tmp}\vc_redist.x64.exe"; Parameters: "/install /quiet /norestart"; StatusMsg: "{cm:Runtime}"; Flags: waituntilterminated; BeforeInstall: ReportRuntime; Check: RuntimeNeeded and IsAdminInstallMode
Filename: "{tmp}\vc_redist.x64.exe"; Parameters: "/install /quiet /norestart"; StatusMsg: "{cm:Runtime}"; Verb: "runas"; Flags: shellexec waituntilterminated; BeforeInstall: ReportRuntime; Check: RuntimeNeeded and not IsAdminInstallMode
Filename: "{app}\Indica.exe"; Description: "{cm:LaunchProgram,Indica}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\Indica.exe"; WorkingDir: "{app}"; Flags: nowait runasoriginaluser; Check: Relaunch

[UninstallDelete]
Type: filesandordirs; Name: "{app}\.indica-*"

[Code]
const
  RuntimeKey = 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64';
  EntriesKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall';
  OwnEntry = '{7E3B2A41-9C5D-4F18-A6E2-3D8B5C1F9A27}_is1';

function RuntimeVersionAtLeast(Root: Integer): Boolean;
var
  Installed, Major, Minor, Bld: Cardinal;
begin
  Result := False;
  if RegQueryDWordValue(Root, RuntimeKey, 'Installed', Installed) and (Installed = 1) and
     RegQueryDWordValue(Root, RuntimeKey, 'Major', Major) and
     RegQueryDWordValue(Root, RuntimeKey, 'Minor', Minor) and
     RegQueryDWordValue(Root, RuntimeKey, 'Bld', Bld) then
    Result := (Major > {#RedistMajor}) or ((Major = {#RedistMajor}) and ((Minor > {#RedistMinor}) or
      ((Minor = {#RedistMinor}) and (Bld >= {#RedistBuild}))));
end;

function RuntimeNeeded: Boolean;
begin
  Result := not (RuntimeVersionAtLeast(HKLM32) or RuntimeVersionAtLeast(HKLM64));
end;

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

procedure ReportRuntime;
begin
  Report('runtime', 0, 1);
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

function EntryHere(Root: Integer; Name: String): Boolean;
var
  Shown, Command, Ours: String;
begin
  Ours := '"' + ExpandConstant('{app}\IndicaSetup.exe') + '" /uninstall';
  Result := RegQueryStringValue(Root, EntriesKey + '\' + Name, 'DisplayName', Shown) and (Shown = 'Indica') and
    RegQueryStringValue(Root, EntriesKey + '\' + Name, 'UninstallString', Command) and
    (CompareText(Copy(Command, 1, Length(Ours)), Ours) = 0);
end;

procedure RemoveOtherEntries;
var
  Root, I: Integer;
  Names: TArrayOfString;
begin
  if IsAdminInstallMode then Root := HKLM64 else Root := HKCU;
  if not RegGetSubkeyNames(Root, EntriesKey, Names) then Exit;
  for I := 0 to GetArrayLength(Names) - 1 do
    if (CompareText(Names[I], OwnEntry) <> 0) and EntryHere(Root, Names[I]) and
       RegDeleteKeyIncludingSubkeys(Root, EntriesKey + '\' + Names[I]) then
      Log('Removed the second uninstall entry of this folder: ' + Names[I]);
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
        else if not EntryHere(HKCU, Entry) and not EntryHere(HKLM64, Entry) then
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

procedure PointUninstallToFrontEnd;
var
  Root: Integer;
  Key, FrontEnd, Scope, Command: String;
begin
  FrontEnd := ExpandConstant('{app}\IndicaSetup.exe');
  if not FileExists(FrontEnd) then Exit;
  if IsAdminInstallMode then Root := HKLM64 else Root := HKCU;
  Key := EntriesKey + '\' + OwnEntry;
  if RegValueExists(Root, Key, 'UninstallString') then
  begin
    if IsAdminInstallMode then Scope := 'machine' else Scope := 'user';
    Command := '"' + FrontEnd + '" /uninstall /scope=' + Scope + ' /target="' + ExpandConstant('{app}') + '"';
    RegWriteStringValue(Root, Key, 'UninstallString', Command);
    RegWriteStringValue(Root, Key, 'QuietUninstallString', Command + ' /S');
    RegWriteStringValue(Root, Key, 'DisplayIcon', ExpandConstant('{app}\Indica.exe'));
    Log('Uninstall entry points to ' + FrontEnd);
    RemoveOtherEntries;
    KeepOneUninstaller;
  end;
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
