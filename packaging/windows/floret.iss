; Installer for Floret on Windows: per user, without administrator rights.
;
; `cargo xtask package` compiles this with Inno Setup 6.7 and passes in:
;   AppVersion      the workspace version, e.g. 1.0.0
;   NumericVersion  the same as four numbers, for the version resource
;   StageDir        the folder with the files to install
;
; Settings and notes are in the folder `data` next to the programs, see app_dirs.rs in
; floret-core. floret-cli moves and deletes them ([Code] only asks), so that how they are
; stored is known in one place.
;
; Parameters of Setup and Uninstall besides those of Inno Setup:
;   /TASKS=movedata   Setup also moves what Floret 1.0 has left in the user's profile
;   /DELETEDATA       a silent Uninstall also deletes settings and notes, for good

#ifndef AppVersion
  #error Build this with "cargo xtask package"
#endif

#define AppUrl "https://github.com/hulyhulyhuly/floret"

[Setup]
; Never change the id: it is how a new version finds the installed one.
AppId={{F8FB052E-92AF-42D3-8489-3E80D0DE50C5}
AppName=Floret
AppVersion={#AppVersion}
AppVerName=Floret {#AppVersion}
AppPublisher=Huly
AppPublisherURL={#AppUrl}
AppSupportURL={#AppUrl}/issues
AppUpdatesURL={#AppUrl}/releases
AppCopyright=Copyright (c) Huly
VersionInfoVersion={#NumericVersion}
VersionInfoProductTextVersion={#AppVersion}
PrivilegesRequired=lowest
DefaultDirName={autopf}\Floret
DisableProgramGroupPage=yes
; Together with the Check in [Icons], this makes /NOICONS work.
AllowNoIcons=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 1703, the first with icuuc.dll.
MinVersion=10.0.15063
WizardStyle=modern
SetupIconFile=..\..\assets\icons\floret.ico
UninstallDisplayIcon={app}\floret.exe
; Without the version: Floret updates itself in place, and then corrects only
; DisplayVersion.
UninstallDisplayName=Floret
ShowLanguageDialog=auto
Compression=lzma2/ultra64
SolidCompression=yes
; The add-ons are things to do now, not a state to restore: an update must not
; bring back what was switched off in Floret since.
UsePreviousTasks=no
; `floret-cli setup path add` changes PATH.
ChangesEnvironment=yes
; An AI tool may keep floret-cli.exe running for hours, and closing it would cut
; the tool off. [Code] renames programs in use instead. The second line is for
; /CLOSEAPPLICATIONS on the command line, which outranks the first.
CloseApplications=no
CloseApplicationsFilterExcludes=*.exe
RestartApplications=no
; The guard protects elevated installers, which this is not, but Floret would
; inherit it when started from the last page, and then could not follow a
; junction to a notes folder that its user has moved.
RedirectionGuard=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh_TW"; MessagesFile: "languages\ChineseTraditional.isl"
Name: "zh_CN"; MessagesFile: "languages\ChineseSimplified.isl"

[Messages]
en.SelectDirLabel3=Setup will install [name] into the following folder. Your notes and settings will be there, too.
zh_TW.SelectDirLabel3=安裝程式會把 [name] 安裝到下面的資料夾，您的筆記和設定也會放在那裡。
zh_CN.SelectDirLabel3=安装程序会把 [name] 安装到下面的文件夹中，您的笔记和设置也会放在那里。
; The original asks to remove Floret "and all of its components", which sounds
; as if the notes were among them. That is the next question.
en.ConfirmUninstall=Do you want to remove %1 from this computer?
zh_TW.ConfirmUninstall=要從這台電腦移除 %1 嗎？
zh_CN.ConfirmUninstall=要从这台电脑移除 %1 吗？

[CustomMessages]
en.TaskGroupShortcuts=Shortcuts:
zh_TW.TaskGroupShortcuts=捷徑：
zh_CN.TaskGroupShortcuts=快捷方式：
en.TaskDesktopIcon=Put an icon on the desktop
zh_TW.TaskDesktopIcon=在桌面上放置圖示
zh_CN.TaskDesktopIcon=在桌面上放置图标
en.TaskGroupAddOns=Add-ons (you can also add or remove them later in Floret):
zh_TW.TaskGroupAddOns=附加功能（之後也可以在 Floret 中加入或移除）：
zh_CN.TaskGroupAddOns=附加功能（之后也可以在 Floret 中添加或移除）：
en.TaskCli=Command line tool: read and change your notes by typing floret-cli in a terminal. Adds Floret's folder to your PATH.
zh_TW.TaskCli=命令列工具：在終端機輸入 floret-cli 就能讀取和修改筆記。會把 Floret 的資料夾加入您的 PATH。
zh_CN.TaskCli=命令行工具：在终端中输入 floret-cli 就能读取和修改笔记。会把 Floret 的文件夹添加到您的 PATH。
en.TaskMcp=MCP server for AI tools: lets the AI tools on this computer read and change your notes. Adds Floret to their settings.
zh_TW.TaskMcp=供 AI 工具使用的 MCP 伺服器：讓這台電腦上的 AI 工具讀取和修改您的筆記。會把 Floret 加入這些工具的設定。
zh_CN.TaskMcp=供 AI 工具使用的 MCP 服务器：让这台电脑上的 AI 工具读取和修改您的笔记。会把 Floret 添加到这些工具的设置。
en.TaskGroupUserData=Notes and settings:
zh_TW.TaskGroupUserData=筆記和設定：
zh_CN.TaskGroupUserData=笔记和设置：
en.TaskMoveData=Move them into Floret's folder, so that everything is in one place. They are in %1 now.
zh_TW.TaskMoveData=搬到 Floret 的資料夾，讓所有東西都在同一個地方。目前位於 %1。
zh_CN.TaskMoveData=移到 Floret 的文件夹，让所有东西都在同一个地方。目前位于 %1。
en.StatusMoveData=Moving your notes and settings...
zh_TW.StatusMoveData=正在搬移您的筆記和設定...
zh_CN.StatusMoveData=正在移动您的笔记和设置...
en.MoveDataFailed=Your notes and settings could not be moved. Nothing is lost: they are still in %1, and Floret uses them there. You can try again in Floret, in the settings under Storage.
zh_TW.MoveDataFailed=無法搬移您的筆記和設定。沒有任何東西遺失：它們仍在 %1，Floret 會繼續使用那裡的資料。您可以稍後在 Floret 的「設定 → 儲存空間」中再試一次。
zh_CN.MoveDataFailed=无法移动您的笔记和设置。没有丢失任何东西：它们仍在 %1，Floret 会继续使用那里的数据。您可以稍后在 Floret 的“设置 → 存储”中再试一次。
en.StatusCli=Setting up the command line tool...
zh_TW.StatusCli=正在設定命令列工具...
zh_CN.StatusCli=正在设置命令行工具...
en.StatusMcp=Adding Floret to the AI tools...
zh_TW.StatusMcp=正在把 Floret 加入 AI 工具...
zh_CN.StatusMcp=正在把 Floret 添加到 AI 工具...
en.ForeignFiles=This folder contains files that do not belong to Floret:%n%n%1%n%nPlease choose an empty or a new folder. Uninstalling Floret will delete the files in its folder.
zh_TW.ForeignFiles=這個資料夾裡有不屬於 Floret 的檔案：%n%n%1%n%n請選擇空的或新的資料夾。解除安裝 Floret 時會刪除其資料夾中的檔案。
zh_CN.ForeignFiles=此文件夹中有不属于 Floret 的文件：%n%n%1%n%n请选择空的或新的文件夹。卸载 Floret 时会删除其文件夹中的文件。
en.KeepOrDelete=What should happen to your notes and settings?
zh_TW.KeepOrDelete=您的筆記和設定要怎麼處理？
zh_CN.KeepOrDelete=您的笔记和设置要怎么处理？
en.KeepOrDeleteWhere=They are in this folder:%n%1%n%nNumber of notes: %2
zh_TW.KeepOrDeleteWhere=它們位於這個資料夾：%n%1%n%n筆記數量：%2
zh_CN.KeepOrDeleteWhere=它们位于这个文件夹：%n%1%n%n笔记数量：%2
en.KeepOrDeleteSettings=What should happen to your settings?
zh_TW.KeepOrDeleteSettings=您的設定要怎麼處理？
zh_CN.KeepOrDeleteSettings=您的设置要怎么处理？
en.KeepOrDeleteSettingsWhere=They are in this folder:%n%1%n%nYour notes stay in any case, in the folder that you have chosen for them:%n%2
zh_TW.KeepOrDeleteSettingsWhere=它們位於這個資料夾：%n%1%n%n您的筆記無論如何都會保留在您自己選擇的資料夾裡：%n%2
zh_CN.KeepOrDeleteSettingsWhere=它们位于这个文件夹：%n%1%n%n您的笔记无论如何都会保留在您自己选择的文件夹里：%n%2
en.KeepData=&Keep them
zh_TW.KeepData=保留(&K)
zh_CN.KeepData=保留(&K)
en.KeepDataHint=Floret finds them again when you install it in the same folder.
zh_TW.KeepDataHint=之後把 Floret 安裝到同一個資料夾，就會再找到它們。
zh_CN.KeepDataHint=之后把 Floret 安装到同一个文件夹，就会再找到它们。
en.DeleteData=&Delete everything
zh_TW.DeleteData=全部刪除(&D)
zh_CN.DeleteData=全部删除(&D)
en.DeleteDataHint=All notes with their images and earlier versions, and all settings.
zh_TW.DeleteDataHint=所有筆記、其中的圖片與先前的版本，以及所有設定。
zh_CN.DeleteDataHint=所有笔记、其中的图片与以前的版本，以及所有设置。
en.DeleteForGood=Delete all notes and settings for good? They do not go to the Recycle Bin, and nobody can bring them back.
zh_TW.DeleteForGood=要永久刪除所有筆記和設定嗎？它們不會進入資源回收筒，刪除後就無法復原。
zh_CN.DeleteForGood=要永久删除所有笔记和设置吗？它们不会进入回收站，删除后就无法恢复。
en.DeleteSettings=&Delete the settings
zh_TW.DeleteSettings=刪除設定(&D)
zh_CN.DeleteSettings=删除设置(&D)
en.DeleteSettingsHint=Also the old copy of your notes, if one was left there when they moved.
zh_TW.DeleteSettingsHint=筆記搬走時如果在那裡留下了舊的副本，也會一併刪除。
zh_CN.DeleteSettingsHint=笔记移走时如果在那里留下了旧的副本，也会一并删除。
en.DeleteSettingsForGood=Delete the settings for good? They do not go to the Recycle Bin, and nobody can bring them back.
zh_TW.DeleteSettingsForGood=要永久刪除設定嗎？它們不會進入資源回收筒，刪除後就無法復原。
zh_CN.DeleteSettingsForGood=要永久删除设置吗？它们不会进入回收站，删除后就无法恢复。
en.DeleteFailed=Not everything could be deleted. Please delete what is left yourself, in this folder:%n%n%1
zh_TW.DeleteFailed=有些東西無法刪除。請自行刪除留在這個資料夾裡的檔案：%n%n%1
zh_CN.DeleteFailed=有些东西无法删除。请自行删除留在这个文件夹里的文件：%n%n%1

[Tasks]
; Selected by [Code] if somebody is there to see it.
Name: "movedata"; Description: "{cm:TaskMoveData,{userappdata}\floret}"; GroupDescription: "{cm:TaskGroupUserData}"; Flags: unchecked; Check: HasDataToMove
Name: "desktopicon"; Description: "{cm:TaskDesktopIcon}"; GroupDescription: "{cm:TaskGroupShortcuts}"; Flags: unchecked
Name: "cli"; Description: "{cm:TaskCli}"; GroupDescription: "{cm:TaskGroupAddOns}"; Flags: unchecked
Name: "mcp"; Description: "{cm:TaskMcp}"; GroupDescription: "{cm:TaskGroupAddOns}"; Flags: unchecked

[Dirs]
; Also removes a folder that was there before Setup, if nothing is left in it.
Name: "{app}"; Flags: uninsalwaysuninstall

[Files]
Source: "{#StageDir}\floret.exe"; DestDir: "{app}"; Flags: ignoreversion; BeforeInstall: MoveAside('floret.exe')
Source: "{#StageDir}\floret-cli.exe"; DestDir: "{app}"; Flags: ignoreversion; BeforeInstall: MoveAside('floret-cli.exe')
Source: "{#StageDir}\*.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Floret"; Filename: "{app}\floret.exe"; Check: not WizardNoIcons
Name: "{autodesktop}\Floret"; Filename: "{app}\floret.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\floret-cli.exe"; Parameters: "setup path add"; StatusMsg: "{cm:StatusCli}"; Flags: runhidden; Tasks: cli
Filename: "{app}\floret-cli.exe"; Parameters: "setup mcp add"; StatusMsg: "{cm:StatusMcp}"; Flags: runhidden; Tasks: mcp
Filename: "{app}\floret.exe"; Description: "{cm:LaunchProgram,Floret}"; Flags: nowait postinstall skipifsilent

[Code]
const
  { Between a program's name and a timestamp, for a copy moved out of the way. }
  OldMarker = '.old-';
  { Where floret-platform's autostart.rs registers launch at login. }
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  RunApprovedKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run';
  RunValue = 'floret';
  { Where Floret 1.0 kept settings and notes. }
  UserDataInProfile = '{userappdata}\floret';
  { The folder next to the programs where they are now. }
  UserDataName = 'data';

type
  { What `floret-cli setup data status` says. }
  TUserData = record
    { Where Floret keeps them. }
    Folder: String;
    { Where the notes are, if the user has chosen another folder for them. }
    ChosenFolder: String;
    NoteCount: String;
  end;

var
  { Programs moved aside by this run: the original paths, and where they are. }
  MovedFrom, MovedTo: TStringList;
  { Whether the task `movedata` has been selected for the user once. }
  IsMoveOffered: Boolean;
  { What Uninstall has been told to do. }
  DeletesUserData: Boolean;

function StartsWith(const Prefix, Text: String): Boolean;
begin
  Result := CompareText(Copy(Text, 1, Length(Prefix)), Prefix) = 0;
end;

function OldName(const Name: String): String;
begin
  Result := Name + OldMarker + GetDateTimeString('yyyymmddhhnnss', #0, #0);
end;

{ Runs a program of the installed copy hidden and waits for it. It may be
  missing, damaged or too old to know the option, and none of that may stop
  Setup or Uninstall. }
procedure RunInstalled(const Dir, Name, Params: String);
var
  ExitCode: Integer;
begin
  if not FileExists(Dir + '\' + Name) then
    Exit;
  if Exec(Dir + '\' + Name, Params, Dir, SW_HIDE, ewWaitUntilTerminated, ExitCode) then
    Log(Format('%s %s: exit code %d', [Name, Params, ExitCode]))
  else
    Log(Format('%s %s: %s', [Name, Params, SysErrorMessage(ExitCode)]));
end;

{ Runs the installed floret-cli and returns what it prints. False if it fails. }
function AskInstalled(const Dir, Params: String; var Lines: TArrayOfString): Boolean;
var
  Output: TExecOutput;
  ExitCode, I: Integer;
begin
  Result := False;
  if not FileExists(Dir + '\floret-cli.exe') then
    Exit;
  try
    Result := ExecAndCaptureOutput(Dir + '\floret-cli.exe', Params, Dir, SW_SHOWNORMAL,
      ewWaitUntilTerminated, ExitCode, Output);
    Log(Format('floret-cli.exe %s: exit code %d', [Params, ExitCode]));
    for I := 0 to GetArrayLength(Output.StdErr) - 1 do
      Log('  ' + Output.StdErr[I]);
    Lines := Output.StdOut;
    Result := Result and (ExitCode = 0) and not Output.Error;
  except
    Log('floret-cli.exe ' + Params + ': ' + GetExceptionMessage);
  end;
end;

{ Whether settings or notes are in the folder, and have not moved away from
  there. The same rule as in app_dirs.rs. }
function IsUserData(const Folder: String): Boolean;
begin
  Result := FileExists(Folder + '\config.json')
    or (DirExists(Folder + '\notes') and not FileExists(Folder + '\.floret-moved'));
end;

{ Deletes copies moved aside earlier; those still running stay for next time. }
procedure DeleteOldPrograms(const Dir: String);
var
  Found: TFindRec;
begin
  if not FindFirst(Dir + '\floret*' + OldMarker + '*', Found) then
    Exit;
  try
    repeat
      if Found.Attributes and FILE_ATTRIBUTE_DIRECTORY = 0 then
        if not DeleteFile(Dir + '\' + Found.Name) then
          Log('Still in use: ' + Found.Name);
    until not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

{ Files that a Floret package, its updater or Setup puts into the folder. }
function IsFloretFile(const Name: String): Boolean;
begin
  Result := StartsWith('floret', Name) or StartsWith('.floret-', Name)
    or StartsWith('unins', Name)
    or (CompareText(Name, 'LICENSE.txt') = 0)
    or (CompareText(Name, 'NOTICE.txt') = 0)
    or (CompareText(Name, 'THIRD-PARTY-LICENSES.txt') = 0);
end;

{ Uninstalling deletes every file in the program folder, because an update may
  have added some that Setup does not know. That is only right in a folder that
  is Floret's alone, so Setup insists on one. What an earlier Uninstall has kept
  is Floret's, too. }
function HasForeignFiles(const Dir: String): Boolean;
var
  Found: TFindRec;
begin
  Result := False;
  { Installed by Setup before, so whatever else is there came with an update. }
  if FileExists(Dir + '\unins000.exe') and FileExists(Dir + '\floret.exe') then
    Exit;
  if not FindFirst(Dir + '\*', Found) then
    Exit;
  try
    repeat
      if (Found.Name <> '.') and (Found.Name <> '..') and not IsFloretFile(Found.Name)
        and not ((CompareText(Found.Name, UserDataName) = 0)
          and IsUserData(Dir + '\' + Found.Name)) then
        Result := True;
    until Result or not FindNext(Found);
  finally
    FindClose(Found);
  end;
end;

{ --- Setup --- }

function InitializeSetup: Boolean;
begin
  MovedFrom := TStringList.Create;
  MovedTo := TStringList.Create;
  Result := True;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := (CurPageID <> wpSelectDir) or not HasForeignFiles(WizardDirValue);
  if not Result then
    SuppressibleMsgBox(FmtMessage(CustomMessage('ForeignFiles'), [WizardDirValue]),
      mbError, MB_OK, IDOK);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Dir: String;
begin
  Dir := ExpandConstant('{app}');
  { Again, because the page is not always shown (/VERYSILENT /DIR=...). }
  if HasForeignFiles(Dir) then
    Result := FmtMessage(CustomMessage('ForeignFiles'), [Dir])
  else
  begin
    RunInstalled(Dir, 'floret.exe', '--quit');
    Result := '';
  end;
end;

{ Whether Floret would go on using a folder in the user's profile. Not if the
  user says where everything is (FLORET_HOME). }
function HasDataToMove: Boolean;
begin
  Result := IsUserData(ExpandConstant(UserDataInProfile))
    and not IsUserData(AddBackslash(WizardDirValue) + UserDataName)
    and (GetEnv('FLORET_HOME') = '');
end;

{ Nobody sees the page in a silent Setup, which then leaves everything where it
  is unless /TASKS says so. }
procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpSelectTasks) and not WizardSilent and not IsMoveOffered
    and HasDataToMove then
  begin
    WizardSelectTasks('movedata');
    IsMoveOffered := True;
  end;
end;

procedure MoveUserData(const Dir: String);
var
  Lines: TArrayOfString;
begin
  WizardForm.StatusLabel.Caption := CustomMessage('StatusMoveData');
  if not AskInstalled(Dir, 'setup data move', Lines) then
    SuppressibleMsgBox(
      FmtMessage(CustomMessage('MoveDataFailed'), [ExpandConstant(UserDataInProfile)]),
      mbError, MB_OK, IDOK);
end;

{ Windows can rename a program that is running, but not replace it. Called for
  each program right before its new version is copied. }
procedure MoveAside(const Name: String);
var
  Path, OldPath: String;
begin
  Path := ExpandConstant('{app}\') + Name;
  if not FileExists(Path) then
    Exit;
  OldPath := OldName(Path);
  if RenameFile(Path, OldPath) then
  begin
    MovedFrom.Add(Path);
    MovedTo.Add(OldPath);
  end
  else
    Log('Could not rename ' + Path);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    Exit;
  if WizardIsTaskSelected('movedata') then
    MoveUserData(ExpandConstant('{app}'));
  DeleteOldPrograms(ExpandConstant('{app}'));
end;

{ If Setup failed or was cancelled in between, the old programs come back. }
procedure DeinitializeSetup;
var
  I: Integer;
begin
  if MovedFrom = nil then
    Exit;
  for I := 0 to MovedFrom.Count - 1 do
    if not FileExists(MovedFrom[I]) then
      RenameFile(MovedTo[I], MovedFrom[I]);
end;

{ --- Uninstall --- }

{ One value of the JSON that floret-cli prints, which has a line for each. }
function JsonValue(const Lines: TArrayOfString; const Name: String): String;
var
  Start: String;
  I: Integer;
begin
  Result := '';
  Start := '"' + Name + '": ';
  for I := 0 to GetArrayLength(Lines) - 1 do
    if StartsWith(Start, Trim(Lines[I])) then
    begin
      Result := Copy(Trim(Lines[I]), Length(Start) + 1, Length(Lines[I]));
      if Copy(Result, Length(Result), 1) = ',' then
        SetLength(Result, Length(Result) - 1);
      Result := RemoveQuotes(Result);
      { The only characters of a path that are different in JSON. }
      StringChangeEx(Result, '\\', '\', True);
      Exit;
    end;
end;

{ Finds out what there is to keep or to delete. False if there is nothing. }
function FindUserData(const Dir: String; var Data: TUserData): Boolean;
var
  Lines: TArrayOfString;
  ConfigPath: String;
begin
  if AskInstalled(Dir, 'setup data status --json', Lines) then
  begin
    ConfigPath := JsonValue(Lines, 'config_path');
    Data.Folder := JsonValue(Lines, 'data_dir');
    Data.NoteCount := JsonValue(Lines, 'note_count');
    if JsonValue(Lines, 'chosen_folder') = 'true' then
    begin
      Data.ChosenFolder := Data.Folder;
      Data.Folder := RemoveBackslash(ExtractFilePath(ConfigPath));
    end;
  end
  else
  begin
    { The settings may be damaged. }
    Data.Folder := Dir + '\' + UserDataName;
    if not IsUserData(Data.Folder) then
      Data.Folder := ExpandConstant(UserDataInProfile);
    Data.NoteCount := '?';
  end;
  Result := IsUserData(Data.Folder) or FileExists(ConfigPath);
end;

{ False if the user would rather not uninstall Floret after all. }
function AskForUserData(const Data: TUserData): Boolean;
var
  Question, Where, KeepLabel, DeleteLabel, LastQuestion: String;
  Answer: Integer;
begin
  KeepLabel := CustomMessage('KeepData') + #13#10 + CustomMessage('KeepDataHint');
  if Data.ChosenFolder = '' then
  begin
    Question := CustomMessage('KeepOrDelete');
    Where := FmtMessage(CustomMessage('KeepOrDeleteWhere'), [Data.Folder, Data.NoteCount]);
    DeleteLabel := CustomMessage('DeleteData') + #13#10 + CustomMessage('DeleteDataHint');
    LastQuestion := CustomMessage('DeleteForGood');
  end
  else
  begin
    Question := CustomMessage('KeepOrDeleteSettings');
    Where := CustomMessage('KeepOrDeleteSettingsWhere');
    Where := FmtMessage(Where, [Data.Folder, Data.ChosenFolder]);
    DeleteLabel := CustomMessage('DeleteSettings') + #13#10 + CustomMessage('DeleteSettingsHint');
    LastQuestion := CustomMessage('DeleteSettingsForGood');
  end;
  repeat
    Answer := TaskDialogMsgBox(
      Question, Where, mbConfirmation, MB_YESNOCANCEL, [KeepLabel, DeleteLabel], 0);
    DeletesUserData := (Answer = IDNO)
      and (MsgBox(LastQuestion, mbError, MB_YESNO or MB_DEFBUTTON2) = IDYES);
  until DeletesUserData or (Answer <> IDNO);
  Result := DeletesUserData or (Answer = IDYES);
end;

function IsParameterGiven(const Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    Result := Result or (CompareText(ParamStr(I), Name) = 0);
end;

procedure DeleteUserData(const Dir: String);
var
  Data: TUserData;
  Lines: TArrayOfString;
begin
  if FindUserData(Dir, Data) and not AskInstalled(Dir, 'setup data delete --yes', Lines) then
    SuppressibleMsgBox(FmtMessage(CustomMessage('DeleteFailed'), [Data.Folder]), mbError,
      MB_OK, IDOK);
end;

{ Removes the login entry, unless it starts another copy of Floret. }
procedure RemoveAutostart(const Dir: String);
var
  Command: String;
begin
  if RegQueryStringValue(HKCU, RunKey, RunValue, Command)
    and StartsWith('"' + Dir + '\floret.exe"', Command) then
  begin
    RegDeleteValue(HKCU, RunKey, RunValue);
    RegDeleteValue(HKCU, RunApprovedKey, RunValue);
  end;
end;

{ A program still in use cannot be deleted, but it can be moved out of the
  folder if TEMP is on the same drive. If not, it is renamed and stays behind. }
procedure ClearAway(const Dir, Name: String);
var
  Path: String;
begin
  Path := Dir + '\' + Name;
  if not FileExists(Path) or DeleteFile(Path) or RenameFile(Path, GetTempDir + OldName(Name)) then
    Exit;
  Log('Still in use: ' + Path);
  if Pos(OldMarker, Name) = 0 then
    RenameFile(Path, OldName(Path));
end;

{ Every file directly in the folder, and the updater's own folders. Settings and
  notes are in another one, and only deleted if the user says so. }
procedure DeleteProgramFolder(const Dir: String);
var
  Found: TFindRec;
begin
  if FindFirst(Dir + '\*', Found) then
    try
      repeat
        if Found.Attributes and FILE_ATTRIBUTE_DIRECTORY = 0 then
          ClearAway(Dir, Found.Name)
        else if StartsWith('.floret-', Found.Name) then
          DelTree(Dir + '\' + Found.Name, True, True, True);
      until not FindNext(Found);
    finally
      FindClose(Found);
    end;
  RemoveDir(Dir);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Dir: String;
  Data: TUserData;
begin
  Dir := ExpandConstant('{app}');
  case CurUninstallStep of
    { The first step, before anything has happened. }
    usAppMutexCheck:
      if UninstallSilent then
        DeletesUserData := IsParameterGiven('/DELETEDATA')
      else if FindUserData(Dir, Data) and not AskForUserData(Data) then
        Abort;
    usUninstall:
      begin
        RunInstalled(Dir, 'floret.exe', '--quit');
        if DeletesUserData then
          DeleteUserData(Dir);
        RunInstalled(Dir, 'floret-cli.exe', 'setup mcp remove');
        RunInstalled(Dir, 'floret-cli.exe', 'setup path remove');
        RemoveAutostart(Dir);
        ClearAway(Dir, 'floret.exe');
        ClearAway(Dir, 'floret-cli.exe');
      end;
    usPostUninstall:
      DeleteProgramFolder(Dir);
  end;
end;
