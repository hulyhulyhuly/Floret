//! UI strings for the app layer.
//!
//! Most strings come from `floret_core::i18n` ([`TextKey`]); this table holds
//! the few that only the GUI needs (relative times, toasts, alert titles).
//! Like the core catalog, every key must list every locale or the crate does
//! not build.
//!
//! [`tr`] and [`tr_app`] read the active locale from the [`crate::state::AppState`]
//! global, so views never thread a locale through their constructors.

use std::fmt::{self, Write as _};

use floret_core::i18n::{Locale, TextKey};
use floret_platform::Os;
use gpui_kit::App;

macro_rules! app_text_catalog {
    ($($key:ident => $en:expr, $zh_tw:expr, $zh_cn:expr;)+) => {
        /// Identifier of an app-local UI string; see [`tr_app`].
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum AppText {
            $($key,)+
        }

        impl AppText {
            #[cfg(test)]
            pub const ALL: &'static [Self] = &[$(Self::$key,)+];

            pub const fn get(self, locale: Locale) -> &'static str {
                match self {
                    $(Self::$key => match locale {
                        Locale::English => $en,
                        Locale::TraditionalChinese => $zh_tw,
                        Locale::SimplifiedChinese => $zh_cn,
                    },)+
                }
            }
        }
    };
}

// key => English, Traditional Chinese (zh-TW), Simplified Chinese (zh-CN);
app_text_catalog! {
    Save => "Save", "儲存", "保存";
    Undo => "Undo", "復原", "撤销";
    TileBadge => "Tile", "便箋", "便笺";
    InsertImage => "Insert Image…", "插入圖片…", "插入图片…";
    PasteImage => "Paste Image", "貼上圖片", "粘贴图片";
    NoImageOnClipboard => "The clipboard holds no image.", "剪貼簿中沒有圖片。", "剪贴板中没有图片。";
    SelectOrCreateNote => "Select a note, or create a new one.", "選擇一則筆記，或建立新筆記。", "选择一条笔记，或新建笔记。";
    TitlePlaceholderHint => "Title (optional)", "標題（選填）", "标题（可选）";
    EditorPlaceholder => "Start writing in Markdown…", "開始用 Markdown 書寫…", "开始用 Markdown 书写…";
    // The bar above the preview.
    FindInNote => "Find in this note…", "在這則筆記中尋找…", "在这条笔记中查找…";
    PreviousMatch => "Previous Match", "上一個", "上一个";
    NextMatch => "Next Match", "下一個", "下一个";
    CloseFindBar => "Close", "關閉", "关闭";
    // In the menu of the toolbar. Placeholders: `{level}`, from 1 to 6.
    HeadingLevel => "Heading {level}", "標題 {level}", "标题 {level}";

    // The entry in the "Move to Category" menus.
    NewCategoryMenu => "New Category…", "新增分類…", "新建分类…";

    // The menu of the title bar, and those of notes. Placeholders: `{count}`, `{title}`.
    MoreActions => "More", "更多", "更多";
    CopySelection => "Copy Selected Text", "複製選取的文字", "复制所选文字";
    ExportAllNotes => "Export All Notes…", "匯出所有筆記…", "导出全部笔记…";
    Help => "Help", "使用說明", "使用说明";
    Duplicate => "Duplicate", "建立副本", "创建副本";
    CopyOfNote => "{title} (copy)", "{title}（副本）", "{title}（副本）";
    DeleteNotes => "Delete {count} Notes", "刪除 {count} 則筆記", "删除 {count} 条笔记";

    // Tasks, in the menu of a note and below a list of them. Placeholders: `{count}`.
    Tasks => "Tasks", "待辦事項", "待办事项";
    AddTask => "Add a Task", "新增待辦事項", "添加待办事项";
    AddTaskMenu => "Add a Task…", "新增待辦事項…", "添加待办事项…";
    NewTask => "New task", "新的待辦事項", "新的待办事项";
    ClearDoneTasks => "Clear Completed", "清除已完成", "清除已完成";
    UntickTasks => "Untick All", "全部取消勾選", "全部取消勾选";
    DoneTasksCleared => "Completed tasks removed: {count}", "已清除 {count} 個已完成的待辦事項", "已清除 {count} 个已完成的待办事项";
    TasksUnticked => "Tasks unticked: {count}", "已取消 {count} 個勾選", "已取消 {count} 个勾选";
    TasksChangedSince => "The note has been changed since then. Its version history still has the earlier text.", "這則筆記後來又改過了。之前的內容還在版本紀錄裡。", "这条笔记后来又改过了。之前的内容还在版本历史里。";

    // The list of notes. Placeholders: `{count}`.
    NotesSelected => "{count} notes", "{count} 則筆記", "{count} 条笔记";
    DropFiles => "Drop files to import them, or images to put them into the note", "放開以匯入檔案，或將圖片放進筆記", "松开以导入文件，或将图片放进笔记";
    DropFilesOnBoard => "Drop files to put them on the board as notes", "放開以將檔案做成白板上的筆記", "松开以将文件做成白板上的笔记";
    ShowSection => "Show", "展開", "展开";
    HideSection => "Hide", "收合", "折叠";

    // Sidebar tags. Placeholders: `{tag}`.
    Tags => "Tags", "標籤", "标签";
    TagsHint => "Write #tag in a note to list it here.", "在筆記中輸入 #標籤，就會列在這裡。", "在笔记中输入 #标签，就会列在这里。";
    FilterByTag => "Filter by #{tag}", "依 #{tag} 篩選", "按 #{tag} 筛选";
    ClearTagFilter => "Remove #{tag} filter", "移除 #{tag} 篩選", "移除 #{tag} 筛选";

    // Relative times. Placeholders: `{count}`.
    JustNow => "Just now", "剛剛", "刚刚";
    MinutesAgo => "{count} min ago", "{count} 分鐘前", "{count} 分钟前";
    HoursAgo => "{count} h ago", "{count} 小時前", "{count} 小时前";
    Yesterday => "Yesterday", "昨天", "昨天";

    // Toasts. Placeholders as named.
    ImportedNote => "Imported “{title}”", "已匯入「{title}」", "已导入“{title}”";
    ImportedNotes => "Imported {count} notes", "已匯入 {count} 則筆記", "已导入 {count} 条笔记";
    ImportedInPart => "Imported {count} notes, but not {failed} of the files: {error}", "已匯入 {count} 則筆記，另有 {failed} 個檔案無法匯入：{error}", "已导入 {count} 条笔记，另有 {failed} 个文件无法导入：{error}";
    ImportFailed => "Couldn't import: {error}", "無法匯入：{error}", "无法导入：{error}";
    ExportedNote => "Exported to {path}", "已匯出至 {path}", "已导出到 {path}";
    ExportedNotes => "Exported {count} notes to {path}", "已將 {count} 則筆記匯出至 {path}", "已将 {count} 条笔记导出到 {path}";
    ExportFailed => "Couldn't export: {error}", "無法匯出：{error}", "无法导出：{error}";
    // `{trash}` is what `trash_name` returns.
    NoteMovedToTrash => "“{title}” is in the {trash}", "「{title}」已移至{trash}", "“{title}”已移至{trash}";
    NotesMovedToTrash => "{count} notes are in the {trash}", "{count} 則筆記已移至{trash}", "{count} 条笔记已移至{trash}";
    NoteIsBack => "“{title}” is back", "已復原「{title}」", "已恢复“{title}”";
    NotesAreBack => "{count} notes are back", "已復原 {count} 則筆記", "已恢复 {count} 条笔记";
    DeleteFailed => "Couldn't delete: {error}", "無法刪除：{error}", "无法删除：{error}";
    ImageSaveFailed => "Couldn't save the image: {error}", "無法儲存圖片：{error}", "无法保存图片：{error}";
    UnsavedTextKept => "Couldn't save “{title}” yet. Its text is kept, and Floret keeps trying.", "暫時無法儲存「{title}」。文字已保留，Floret 會持續重試。", "暂时无法保存“{title}”。文字已保留，Floret 会持续重试。";
    VersionRestored => "Restored the version from {time}", "已還原 {time} 的版本", "已恢复 {time} 的版本";
    ActionFailed => "Something went wrong: {error}", "發生錯誤：{error}", "出现错误：{error}";
    SettingsSaveFailed => "Couldn't save settings: {error}", "無法儲存設定：{error}", "无法保存设置：{error}";
    HotkeyUnavailable => "Shortcut {shortcut} is unavailable: {error}", "快捷鍵 {shortcut} 無法使用：{error}", "快捷键 {shortcut} 不可用：{error}";
    LaunchAtLoginFailed => "Couldn't change Launch at Login: {error}", "無法變更登入時自動啟動：{error}", "无法更改开机自动启动：{error}";
    MigrateDataDone => "Notes now live in {path}", "筆記已移至 {path}", "笔记已移至 {path}";
    MoveToOwnPlaceDone => "Moved to {path}", "已移到 {path}", "已移到 {path}";
    OldPlaceNotCleared => "The old files in {path} couldn't be removed: {error}", "無法移除 {path} 裡的舊檔案：{error}", "无法移除 {path} 中的旧文件：{error}";
    MigrateDataFailed => "Couldn't move the data folder: {error}", "無法移動資料目錄：{error}", "无法移动数据文件夹：{error}";
    MigratingData => "Moving notes to {path}… Changes are saved when the move is done.", "正在將筆記移至 {path}…完成後才會儲存變更。", "正在将笔记移至 {path}…完成后才会保存更改。";
    OpenDataFolderFailed => "Couldn't open the data folder: {error}", "無法開啟資料目錄：{error}", "无法打开数据文件夹：{error}";
    ConfigRecovered => "Settings were damaged and have been reset. The old file was kept as {path}", "設定檔已損毀並重設為預設值。舊檔案保留為 {path}", "设置文件已损坏并已重置为默认值。旧文件保留为 {path}";
    ConfigPartlyIgnored => "Some settings were invalid and use their defaults: {fields}. The original file was kept as {path}", "部分設定無效，已改用預設值：{fields}。原始檔案保留為 {path}", "部分设置无效，已改用默认值：{fields}。原始文件保留为 {path}";
    ConfigPartlyIgnoredNoBackup => "Some settings were invalid and use their defaults: {fields}. The original file could not be backed up.", "部分設定無效，已改用預設值：{fields}。無法備份原始檔案。", "部分设置无效，已改用默认值：{fields}。无法备份原始文件。";
    ConfigUnreadable => "Couldn't read settings; using defaults: {error}", "無法讀取設定，改用預設值：{error}", "无法读取设置，改用默认值：{error}";
    CleanImagesFailed => "Couldn't clean images: {error}", "無法清除圖片：{error}", "无法清理图片：{error}";

    // Version history.
    VersionHistory => "Version History", "版本紀錄", "版本历史";
    NoEarlierVersions => "No earlier versions yet. Floret keeps one when this note's text changes.", "還沒有先前的版本。這則筆記的文字變更時，Floret 會自動保留。", "还没有先前的版本。这条笔记的文字更改时，Floret 会自动保留。";
    VersionsUnreadable => "Couldn't read the earlier versions: {error}", "無法讀取先前的版本：{error}", "无法读取先前的版本：{error}";
    RestoreVersion => "Restore This Version", "還原此版本", "恢复此版本";
    VersionChanges => "Changes", "差異", "差异";
    VersionText => "Full Text", "全文", "全文";
    // Placeholders: `{back}`, `{gone}`.
    RestoreWouldChange => "If restored, lines back: {back}, removed: {gone}", "還原後會找回 {back} 行、移除 {gone} 行", "恢复后会找回 {back} 行、移除 {gone} 行";
    VersionIsCurrent => "The note has the same text now.", "和筆記現在的內容相同。", "与笔记现在的内容相同。";
    // Placeholder: `{count}`.
    SameLines => "Unchanged lines: {count}", "{count} 行相同", "{count} 行相同";

    // When the first tile is opened.
    OfferAutostart => "Tiles come back after a restart if Floret starts with the computer.", "讓 Floret 隨電腦啟動，便箋在重新開機後就會自動回來。", "让 Floret 随电脑启动，便笺在重新开机后就会自动回来。";
    TurnOnAutostart => "Turn On", "開啟", "开启";
    AutostartIsOn => "Floret starts when you log in", "登入時會自動啟動 Floret", "登录时会自动启动 Floret";

    // When the main window is closed for the first time.
    KeepRunningQuestion => "Keep Floret running?", "要讓 Floret 繼續執行嗎？", "要让 Floret 继续运行吗？";
    KeepRunningDetails => "Tiles and system-wide shortcuts need that. The Floret icon in the system tray brings this window back; it may be behind the ^ next to the clock. Floret does the same the next time. Change it in the settings under “{page}”.", "便箋與全域快捷鍵都需要它在執行。點一下系統匣中的 Floret 圖示就能叫回這個視窗；圖示可能收在時鐘旁的 ^ 裡。之後也會照這次的選擇，可以在設定的「{page}」頁更改。", "便笺与全局快捷键都需要它在运行。点击托盘中的 Floret 图标就能叫回这个窗口；图标可能收在时钟旁的 ^ 里。之后也会按这次的选择，可以在设置的“{page}”页更改。";
    KeepRunning => "Keep Running", "繼續執行", "继续运行";
    QuitFloret => "Quit Floret", "結束 Floret", "退出 Floret";

    // Questions before notes are deleted.
    DeleteNoteQuestion => "Delete “{title}”?", "要刪除「{title}」嗎？", "要删除“{title}”吗？";
    DeleteNotesQuestion => "Delete {count} notes?", "要刪除 {count} 則筆記嗎？", "要删除 {count} 条笔记吗？";
    DeletedNoteHint => "It goes to the {trash}, and can be restored from there.", "它會移至{trash}，可以從那裡還原。", "它会移至{trash}，可以从那里还原。";
    DeletedNotesHint => "They go to the {trash}, and can be restored from there.", "它們會移至{trash}，可以從那裡還原。", "它们会移至{trash}，可以从那里还原。";

    // Tiles and quick notes.
    // The counterpart of `TextKey::AlwaysOnTop`.
    AlwaysAtBottom => "Always at the Bottom", "保持在最下層", "窗口置底";
    OpenInMainWindow => "Open in Main Window", "在主視窗中開啟", "在主窗口中打开";
    EditInPlace => "Edit Here", "在此編輯", "在此编辑";
    DoneEditing => "Finish Editing", "完成編輯", "完成编辑";
    SaveAndClose => "Save & Close", "儲存並關閉", "保存并关闭";
    EmptyNote => "Empty note", "空白筆記", "空白笔记";
    TileOpacityChanged => "Tile opacity: {percent}%", "便箋不透明度：{percent}%", "便笺不透明度：{percent}%";
    TileMarkdownOn => "Tiles now render Markdown", "便箋現在會轉譯 Markdown", "便笺现在会渲染 Markdown";
    TileMarkdownOff => "Tiles now show the Markdown source", "便箋現在顯示 Markdown 原始碼", "便笺现在显示 Markdown 源码";
    RollUpTile => "Roll Up", "收起便箋", "收起便笺";
    ExpandTile => "Expand", "展開便箋", "展开便笺";

    // Tiles that share a window.
    JoinTile => "Add a Note to This Window…", "將筆記加入此視窗…", "将笔记加入此窗口…";
    JoinPickerPlaceholder => "Which note to add to this window?", "要將哪一則筆記加入此視窗？", "要将哪条笔记加入此窗口？";
    PaletteHintJoin => "Add", "加入", "加入";
    WindowIsFull => "A window has room for {count} notes at most.", "一個視窗最多容納 {count} 則筆記。", "一个窗口最多容纳 {count} 条笔记。";
    DetachTile => "Move to Its Own Window", "移到獨立視窗", "移到独立窗口";
    ShowAsTabs => "Show as Tabs", "以分頁顯示", "以标签页显示";
    ShowAsStack => "Show Below Each Other", "上下排列顯示", "上下排列显示";
    ToggleTileLayout => "Switch Between Stack and Tabs", "切換上下排列／分頁", "切换上下排列/标签页";
    NextTile => "Next Tile in the Window", "視窗中的下一張便箋", "窗口中的下一张便笺";
    PreviousTile => "Previous Tile in the Window", "視窗中的上一張便箋", "窗口中的上一张便笺";
    MoveTileBackward => "Move Tile Before the Previous One", "移到上一張便箋之前", "移到上一张便笺之前";
    MoveTileForward => "Move Tile After the Next One", "移到下一張便箋之後", "移到下一张便笺之后";
    CloseAllTiles => "Close All Tiles in the Window", "關閉視窗中的所有便箋", "关闭窗口中的所有便笺";
    CollapseCard => "Collapse", "收合", "折叠";
    ExpandCard => "Expand", "展開", "展开";
    StackLinkedTiles => "Stack Linked Tiles", "將相連的便箋疊成一疊", "将相连的便笺叠成一叠";
    DropAsTab => "Add as a Tab", "加為分頁", "加为标签页";
    DropAbove => "Put Above", "放到上方", "放到上方";
    DropBelow => "Put Below", "放到下方", "放到下方";
    DropHere => "Put Here", "放到這裡", "放到这里";

    // Links between notes.
    LinkToNote => "Link to a Note…", "連結到筆記…", "链接到笔记…";
    LinkPickerPlaceholder => "Which note to link to?", "要連結到哪一則筆記？", "要链接到哪条笔记？";
    PaletteHintLink => "Link / Unlink", "連結／取消連結", "链接/取消链接";
    LinkedToNote => "Linked to “{title}”", "已連結到「{title}」", "已链接到“{title}”";
    LinkRemoved => "No longer linked to “{title}”", "已取消到「{title}」的連結", "已取消到“{title}”的链接";
    LinkIsInText => "The link to “{title}” is in the text of the note. Edit that to remove it.", "到「{title}」的連結寫在筆記的文字裡，請編輯文字來移除。", "到“{title}”的链接写在笔记的文字里，请编辑文字来移除。";
    CopyLink => "Copy Link", "複製連結", "复制链接";
    LinkedNotes => "Linked Notes", "相連的筆記", "相连的笔记";
    LinksTo => "Links to", "連結到", "链接到";
    LinkedFrom => "Linked from", "連結自", "链接自";
    LinkGoesTo => "Links to “{title}”", "連結到「{title}」", "链接到“{title}”";
    LinkComesFrom => "Linked from “{title}”", "連結自「{title}」", "链接自“{title}”";
    LinkGoesBothWays => "“{title}” and this note link to each other", "與「{title}」互相連結", "与“{title}”互相链接";
    LinkIsAmbiguous => "Several notes are called “{title}”. Copy a link from the menu of the one you mean.", "有多則筆記叫作「{title}」。請從目標筆記的選單複製連結。", "有多条笔记叫作“{title}”。请从目标笔记的菜单复制链接。";
    LinkLeadsNowhere => "The linked note no longer exists.", "連結的筆記已不存在。", "链接的笔记已不存在。";

    // Links between tiles, and where tiles stand.
    ArrangingTiles => "Arranging Tiles", "排列便箋", "排列便笺";
    Links => "Links", "連結", "链接";
    TileLinks => "Links Between Tiles", "便箋連結", "便笺链接";
    TileLinksHint => "Drag the link icon at the bottom of a tile onto another tile. Linked tiles light up together, and each opens the other.", "將便箋底部的連結圖示拖到另一張便箋上。相連的便箋會一起亮起，也能互相開啟。", "将便笺底部的链接图标拖到另一张便笺上。相连的便笺会一起亮起，也能互相打开。";
    TileLinkResonance => "Light Up Linked Tiles", "點亮相連的便箋", "点亮相连的便笺";
    TileLinkResonanceHint => "Tiles linked with the one in front get a frame. So do those linked with a tile while the pointer rests on its title or its links.", "與最前面的便箋相連的便箋會顯示外框；游標停在某張便箋的標題或連結列上時也是如此。", "与最前面的便笺相连的便笺会显示外框；鼠标停在某张便笺的标题或链接栏上时也是如此。";
    TileSnapping => "Snapping Tiles", "便箋靠齊", "便笺靠齐";
    TileSnappingHint => "A tile that you let go near another one or the edge of the screen lines up with it. Hold Alt (Shift on a Mac) to place it freely.", "在其他便箋或螢幕邊緣附近放開便箋時，它會自動靠齊。按住 Alt（Mac 為 Shift）即可自由擺放。", "在其他便笺或屏幕边缘附近松开便笺时，它会自动靠齐。按住 Alt（Mac 为 Shift）即可自由摆放。";
    TileDocking => "Dragging Tiles Together", "拖曳合併便箋", "拖动合并便笺";
    TileDockingHint => "Hold a tile over another one for a moment and let go to show both in one window: behind tabs in the middle, below each other at the top or the bottom. Hold Alt (Shift on a Mac) to keep them apart.", "把便箋拖到另一張上，稍停再放開，兩張就會共用一個視窗：放在中間是分頁，放在上端或下端則上下排列。按住 Alt（Mac 為 Shift）則不合併。", "把便笺拖到另一张上，稍停再松开，两张就会共用一个窗口：放在中间是标签页，放在上端或下端则上下排列。按住 Alt（Mac 为 Shift）则不合并。";
    LinkTiles => "Link", "連結", "链接";
    RemoveLink => "Remove Link", "取消連結", "取消链接";
    LinkedInText => "Linked in the Text", "已在文字中連結", "已在文字中链接";
    LinkStripHint => "Drag onto another tile to link", "拖到另一張便箋即可連結", "拖到另一张便笺即可链接";
    LinkHandleHint => "Drag onto another tile to link it, or click to choose", "拖到另一張便箋即可連結，或點擊選擇", "拖到另一张便笺即可链接，或点击选择";
    LinkHandleClickHint => "Choose the tiles to link", "選擇要連結的便箋", "选择要链接的便笺";
    GatherTiles => "Gather Linked Tiles", "收攏相連的便箋", "收拢相连的便笺";
    NoLinkedTiles => "There are no other linked tiles on the desktop.", "桌面上沒有其他相連的便箋。", "桌面上没有其他相连的便笺。";
    TilesCannotBeMoved => "This desktop doesn't let Floret move tiles.", "此桌面環境無法讓 Floret 移動便箋。", "此桌面环境无法让 Floret 移动便笺。";

    // Boards. Placeholders: `{name}`, `{notes}`, `{count}`.
    Board => "Board", "白板", "白板";
    BoardView => "Boards", "筆記白板", "笔记白板";
    BoardViewHint => "Lay notes out on a board in the main window. The links between them are lines, and dragging from one card to another links the two.", "在主視窗中把筆記排在白板上。筆記之間的連結會畫成線，從一張卡片拖到另一張就能連結。", "在主窗口中把笔记排在白板上。笔记之间的链接会画成线，从一张卡片拖到另一张就能链接。";
    PaletteModeBoard => "View: Board", "檢視：白板", "视图：白板";
    BoardIsEmpty => "Drag notes from the list onto the board, or double-click it to write a new one.", "把清單中的筆記拖到白板上，或在白板上按兩下來新增筆記。", "把列表中的笔记拖到白板上，或在白板上双击来新建笔记。";
    NewBoard => "New Board…", "新增白板…", "新建白板…";
    RenameBoard => "Rename Board…", "重新命名白板…", "重命名白板…";
    DeleteBoard => "Delete Board…", "刪除白板…", "删除白板…";
    DeleteBoardConfirm => "“{name}” goes to the {trash}. Its notes stay, and so do the links between them.", "「{name}」會移至{trash}。上面的筆記與它們之間的連結都會保留。", "“{name}”会移至{trash}。上面的笔记和它们之间的链接都会保留。";
    BoardName => "Name of the board", "白板名稱", "白板名称";
    ExportBoard => "Export as JSON Canvas…", "匯出為 JSON Canvas…", "导出为 JSON Canvas…";
    ImportBoard => "Import JSON Canvas…", "匯入 JSON Canvas…", "导入 JSON Canvas…";
    CanvasFiles => "JSON Canvas", "JSON Canvas", "JSON Canvas";
    ImportedBoard => "Imported “{name}” with {notes} new notes", "已匯入「{name}」，新增 {notes} 則筆記", "已导入“{name}”，新增 {notes} 条笔记";
    ImportedBoardInPart => "Imported “{name}” with {notes} new notes. {count} parts have no place on a board.", "已匯入「{name}」，新增 {notes} 則筆記。有 {count} 個項目無法放上白板。", "已导入“{name}”，新增 {notes} 条笔记。有 {count} 个项目无法放上白板。";
    AddToBoard => "Add to Board", "加到白板", "添加到白板";
    AddNotesToBoard => "Add a Note to the Board…", "把筆記加到白板…", "把笔记添加到白板…";
    BoardPickerPlaceholder => "Which note to put on the board?", "要把哪一則筆記放上白板？", "要把哪条笔记放上白板？";
    PaletteHintAddToBoard => "Add / Show", "加入／前往", "添加/前往";
    AddListToBoard => "Add All Notes in the List", "加入清單中的所有筆記", "添加列表中的所有笔记";
    AddLinkedToBoard => "Add Linked Notes", "加入相連的筆記", "添加相连的笔记";
    NewNoteHere => "New Note Here", "在這裡新增筆記", "在这里新建笔记";
    TakeOffBoard => "Take off the Board", "從白板移除", "从白板移除";
    TidyUpBoard => "Tidy Up", "自動排列", "自动排列";
    PasteOnBoard => "Paste as a Note", "貼上為筆記", "粘贴为笔记";
    NothingToPaste => "There is nothing on the clipboard that a note could be made of.", "剪貼簿中沒有可以做成筆記的內容。", "剪贴板中没有可以做成笔记的内容。";
    FrameSelection => "Frame the Selection", "框起選取的卡片", "框起选中的卡片";
    NewFrame => "New Frame", "新增框架", "新建框架";
    RenameFrame => "Rename Frame…", "重新命名框架…", "重命名框架…";
    FrameTitle => "Title of the frame", "框架標題", "框架标题";
    RemoveFrame => "Remove Frame", "移除框架", "移除框架";
    FrameToTiles => "Open Its Notes in One Window", "在同一個視窗開啟其中的筆記", "在同一个窗口打开其中的笔记";
    TilesToFrame => "Frame the Notes in Its Tile Window", "框起便箋視窗中的筆記", "框起便笺窗口中的笔记";
    EditLinkLabel => "Label…", "連線文字…", "连线文字…";
    LinkLabel => "What the link means, such as “next”", "連結的意義，例如「下一步」", "链接的含义，例如“下一步”";
    EditCard => "Edit Beside the Board", "在白板旁編輯", "在白板旁编辑";
    OpenInEditor => "Open in the Editor", "在編輯器中開啟", "在编辑器中打开";
    ShowWholeCard => "Show All of the Note", "顯示完整內容", "显示完整内容";
    CloseBesideBoard => "Close the Note", "關閉筆記", "关闭笔记";
    ZoomToFit => "Show Everything", "顯示全部", "显示全部";
    BoardZoomIn => "Magnify", "放大白板", "放大白板";
    BoardZoomOut => "Shrink", "縮小白板", "缩小白板";
    BoardNaturalSize => "Natural Size", "原始大小", "原始大小";
    RedoBoard => "Redo", "重做", "重做";
    BoardCounts => "{notes} cards · {count} links", "{notes} 張卡片 · {count} 條連結", "{notes} 张卡片 · {count} 条链接";
    ShortcutGroupBoard => "Board", "白板", "白板";
    ShowBoard => "Show the Board", "顯示白板", "显示白板";
    MoveCards => "Move the Selection", "移動選取的項目", "移动选中的项目";
    MoveCardsFar => "Move the Selection Further", "大幅移動選取的項目", "大幅移动选中的项目";
    SelectAllCards => "Select Everything", "全選", "全选";
    NextCard => "Next Card", "下一張卡片", "下一张卡片";
    PreviousCard => "Previous Card", "上一張卡片", "上一张卡片";
    RemoveFromBoard => "Remove the Selection", "移除選取的項目", "移除选中的项目";
    ClearSelection => "Clear the Selection", "取消選取", "取消选择";

    // In-app keyboard shortcuts (cheat sheet rows and groups).
    CommandPalette => "Command Palette", "命令面板", "命令面板";
    CommandPalettePlaceholder => "Search notes or type > for commands…", "搜尋筆記，或輸入 > 執行命令…", "搜索笔记，或输入 > 执行命令…";
    CommandPaletteNoResults => "No matching notes or commands", "找不到符合的筆記或命令", "没有匹配的笔记或命令";
    PaletteNewQuickNote => "New Quick Note", "新增快速筆記", "新建快速笔记";
    DiscardNote => "Discard Note", "捨棄筆記", "丢弃笔记";
    // Placeholder: `{color}`.
    PaletteNoteColor => "Note Color: {color}", "筆記顏色：{color}", "笔记颜色：{color}";
    // Placeholder: `{category}`.
    PaletteMoveTo => "Move to Category: {category}", "移至分類：{category}", "移动到分类：{category}";
    PaletteModeEdit => "View: Edit", "檢視：編輯", "视图：编辑";
    PaletteModeSplit => "View: Split", "檢視：分割", "视图：分栏";
    PaletteModePreview => "View: Preview", "檢視：預覽", "视图：预览";
    PaletteThemeFloret => "Theme: Floret", "主題：Floret", "主题：Floret";
    PaletteThemeKohakuGems => "Theme: Kohaku Gems", "主題：Kohaku Gems", "主题：Kohaku Gems";
    PaletteColorModeSystem => "Color Mode: System", "深淺模式：跟隨系統", "深浅模式：跟随系统";
    PaletteColorModeLight => "Color Mode: Light", "深淺模式：淺色", "深浅模式：浅色";
    PaletteColorModeDark => "Color Mode: Dark", "深淺模式：深色", "深浅模式：深色";
    PaletteKindCommand => "Command", "命令", "命令";
    PaletteHintNavigate => "Navigate", "移動", "移动";
    PaletteHintSelect => "Select", "選擇", "选择";
    PaletteHintCommands => "Commands", "僅命令", "仅命令";
    KeyboardShortcuts => "Keyboard Shortcuts", "鍵盤快捷鍵", "键盘快捷键";
    ZoomIn => "Zoom In", "放大介面", "放大界面";
    ZoomOut => "Zoom Out", "縮小介面", "缩小界面";
    ZoomReset => "Reset Zoom", "重設縮放", "重置缩放";
    SearchNotes => "Search Notes", "搜尋筆記", "搜索笔记";
    PreviousNote => "Previous Note", "上一則筆記", "上一条笔记";
    NextNote => "Next Note", "下一則筆記", "下一条笔记";
    EditTitle => "Edit Title", "編輯標題", "编辑标题";
    ToggleSidebar => "Show / Hide Sidebar", "顯示／隱藏側邊欄", "显示/隐藏侧边栏";
    TogglePinNote => "Pin to Top / Unpin", "置頂／取消置頂", "置顶/取消置顶";
    CloseWindow => "Close Window", "關閉視窗", "关闭窗口";
    NoteColorSeries => "Note Color, in Palette Order", "筆記顏色（依色盤順序）", "笔记颜色（按色板顺序）";
    ToggleEditing => "Start or Finish Editing", "開始或完成編輯", "开始或完成编辑";
    ToggleTileShade => "Roll Up / Expand", "收起／展開便箋", "收起/展开便笺";
    UndoTileChange => "Undo Moving, Resizing or Linking", "復原移動、縮放或連結", "撤销移动、缩放或链接";
    RedoTileChange => "Redo Moving, Resizing or Linking", "重做移動、縮放或連結", "重做移动、缩放或链接";
    IncreaseOpacity => "Increase Opacity", "提高不透明度", "提高不透明度";
    DecreaseOpacity => "Decrease Opacity", "降低不透明度", "降低不透明度";
    ShortcutGroupApp => "Application", "應用程式", "应用程序";
    ShortcutGroupMain => "Main Window", "主視窗", "主窗口";
    ShortcutGroupTile => "Desktop Tile", "桌面便箋", "桌面便笺";
    ShortcutGroupEditor => "Markdown Editor", "Markdown 編輯器", "Markdown 编辑器";
    GlobalShortcuts => "System-wide Shortcuts", "全域快捷鍵", "全局快捷键";
    InAppShortcutsHint => "Click a shortcut to change it. Those inside Floret work while one of its windows is active; text fields keep their own editing keys.", "點一下快捷鍵即可變更。應用程式內的快捷鍵在 Floret 視窗為作用中時可用；輸入框保留自己的編輯按鍵。", "点击快捷键即可更改。应用内的快捷键在 Floret 窗口处于活动状态时可用；输入框保留自己的编辑按键。";

    // Settings.
    LanguageHint => "“System Default” follows your OS language.", "「跟隨系統」會使用作業系統的語言。", "“跟随系统”会使用操作系统的语言。";
    LaunchAtLoginHint => "Starts quietly in the tray and reopens your desktop tiles.", "登入後在系統匣中安靜啟動，並重新開啟桌面便箋。", "登录后在托盘中静默启动，并重新打开桌面便笺。";
    CloseToTrayHint => "Keep Floret running in the tray after closing the main window.", "關閉主視窗後，Floret 仍在系統匣中執行。", "关闭主窗口后，Floret 仍在托盘中运行。";
    NoTrayHint => "No system tray is available on this desktop.", "此桌面環境沒有可用的系統匣。", "此桌面环境没有可用的托盘。";
    LastViewMode => "As Last Time", "與上次相同", "与上次相同";
    KeepLineBreaks => "Keep Line Breaks", "保留換行", "保留换行";
    KeepLineBreaksHint => "Every line you write is shown on its own. Turn this off to join the lines of a paragraph, as Markdown does elsewhere.", "寫成幾行，就顯示成幾行。關閉後會像一般 Markdown 一樣，把同一段的各行接在一起。", "写成几行，就显示成几行。关闭后会像一般 Markdown 一样，把同一段的各行接在一起。";
    TileOpacityHint => "Text stays fully opaque; only the paper becomes translucent.", "文字維持不透明，只有紙張背景會變得半透明。", "文字保持不透明，只有纸张背景会变得半透明。";
    TileLayersUnavailable => "This desktop can't keep tiles above or below other windows.", "此桌面環境無法讓便箋保持在其他視窗上方或下方。", "此桌面环境无法让便笺保持在其他窗口上方或下方。";
    ShortcutsHint => "System-wide shortcuts work even when Floret is in the background.", "全域快捷鍵在 Floret 位於背景時也能使用。", "全局快捷键在 Floret 位于后台时也能使用。";
    ShortcutsUnavailable => "Global shortcuts are unavailable on this system; changes are saved for later.", "此系統無法使用全域快捷鍵；變更會先保存起來。", "此系统无法使用全局快捷键；更改会先保存下来。";
    ShortcutChange => "Click, then press the new keys", "點一下，再按下新的快捷鍵", "点击后按下新的快捷键";
    ShortcutAdd => "Add a shortcut", "新增快捷鍵", "添加快捷键";
    ShortcutRemove => "Remove this shortcut", "移除這組快捷鍵", "移除这组快捷键";
    ShortcutSaved => "Shortcut saved", "快捷鍵已儲存", "快捷键已保存";
    ShortcutNeedsModifier => "Add Ctrl, Alt or Cmd/Win to the key, or use a function key.", "請搭配 Ctrl、Alt 或 Cmd/Win 鍵，或改用功能鍵。", "请搭配 Ctrl、Alt 或 Cmd/Win 键，或改用功能键。";
    ShortcutUsedInTextFields => "Text fields need this key for editing.", "輸入框編輯文字時需要這個按鍵。", "输入框编辑文字时需要这个按键。";
    ShortcutNotInSeries => "These shortcuts always use the keys {keys}. Hold the modifiers you want and press one of them.", "這組快捷鍵固定使用 {keys}。請按住想搭配的 Ctrl、Alt 等按鍵，再按其中一個。", "这组快捷键固定使用 {keys}。请按住想搭配的 Ctrl、Alt 等按键，再按其中一个。";
    ShortcutNotRegistered => "Not active: the system did not accept this shortcut. Record it again to retry.", "尚未生效：系統未接受此快捷鍵。重新錄製即可再試一次。", "尚未生效：系统未接受此快捷键。重新录制即可重试。";
    ImageFormatUnsupported => "unsupported image format", "不支援的圖片格式", "不支持的图片格式";
    ShortcutUnsupportedKey => "This key can't be used in a global shortcut.", "此按鍵無法用於全域快捷鍵。", "此按键无法用于全局快捷键。";
    // `{commands}` is a list of what `ShortcutOwner` makes.
    ShortcutInUse => "{keys} is already used by {commands}.", "{keys} 已被{commands}使用。", "{keys} 已被{commands}使用。";
    ShortcutOwner => "“{action}” ({place})", "「{action}」（{place}）", "“{action}”（{place}）";
    ListSeparator => ", ", "、", "、";
    ShortcutTake => "Use it here instead", "改在這裡使用", "改在这里使用";
    // Placeholder: `{page}`.
    ResetPageConfirm => "Reset everything under “{page}”?", "要還原「{page}」的所有設定嗎？", "要恢复“{page}”的所有设置吗？";
    ResetPageHint => "All settings on this page go back to their defaults.", "這個頁面上的設定都會恢復為預設值。", "此页面上的设置都会恢复为默认值。";
    ResetPage => "Reset", "還原", "恢复";
    ShortcutRejected => "Couldn't use this shortcut: {error}", "無法使用此快捷鍵：{error}", "无法使用此快捷键：{error}";
    DataDirectoryHint => "Notes are plain .md files; images and metadata sit beside them.", "筆記是純 .md 檔案，圖片與中繼資料存放在旁邊。", "笔记是纯 .md 文件，图片和元数据存放在旁边。";
    MigrateDataDirectory => "Move Data Folder", "移動資料目錄", "移动数据文件夹";
    ChooseFolder => "Choose Folder…", "選擇資料夾…", "选择文件夹…";
    CleanNow => "Clean Up", "立即清除", "立即清理";
    MigrateDataHint => "Copies everything into an empty folder and switches to it. The old folder is kept.", "將所有資料複製到空的資料夾並切換過去，舊資料夾會保留。", "将所有数据复制到空文件夹并切换过去，旧文件夹会保留。";
    MoveToOwnPlace => "Move to Floret's Folder", "移到 Floret 的資料夾", "移到 Floret 的文件夹";
    MoveToOwnPlaceHint => "Puts settings and notes next to the program, in {path}, so that everything of Floret is in one place.", "把設定和筆記放到程式旁邊的 {path}，讓 Floret 的所有東西都在同一個地方。", "把设置和笔记放到程序旁边的 {path}，让 Floret 的所有内容都在同一个地方。";
    MoveNow => "Move…", "移動…", "移动…";
    MoveToOwnPlaceConfirm => "Move everything to Floret's folder?", "要全部移到 Floret 的資料夾嗎？", "要全部移到 Floret 的文件夹吗？";
    MoveToOwnPlaceDetails => "From {from}\nto {to}\n\nFloret checks every file that it copies. The old ones go to the {trash}.", "從 {from}\n到 {to}\n\nFloret 會核對複製的每個檔案，舊檔案會移至{trash}。", "从 {from}\n到 {to}\n\nFloret 会核对复制的每个文件，旧文件会移至{trash}。";
    NotesStayInChosenFolder => "Your notes stay in {path}, the folder you chose for them.", "筆記會留在你選擇的資料夾 {path}。", "笔记会留在你选择的文件夹 {path}。";
    CleanUnusedImagesHint => "Moves images that no note uses to the {trash}.", "將沒有任何筆記使用的圖片移至{trash}。", "将没有任何笔记使用的图片移至{trash}。";

    // Updates. Placeholders: `{version}`, `{size}`, `{percent}`, `{path}`.
    Updates => "Updates", "更新", "更新";
    CheckForUpdates => "Check for Updates", "檢查更新", "检查更新";
    CheckNow => "Check Now", "立即檢查", "立即检查";
    CheckingForUpdates => "Looking for a new version…", "正在尋找新版本…", "正在查找新版本…";
    UpToDate => "This is the newest version.", "目前已是最新版本。", "当前已是最新版本。";
    UpdateAvailable => "Version {version} is available ({size} MB).", "有新版本 {version}（{size} MB）。", "有新版本 {version}（{size} MB）。";
    UpdateAvailableByHand => "Version {version} is available.", "有新版本 {version}。", "有新版本 {version}。";
    UpdateNotPackaged => "This copy was not installed from one of Floret's packages, so please update it the way you got it.", "這份 Floret 不是用官方安裝包安裝的，請以原本取得的方式更新。", "这份 Floret 不是用官方安装包安装的，请以原来获取的方式更新。";
    UpdateTranslocated => "macOS runs Floret from a temporary place. Move it to the Applications folder and open it from there; then it can update itself.", "macOS 目前從暫存位置執行 Floret。請先把它移到「應用程式」資料夾並從那裡開啟，之後就能自行更新。", "macOS 目前从临时位置运行 Floret。请先把它移到“应用程序”文件夹并从那里打开，之后就能自行更新。";
    UpdateNoPackage => "There is no ready-made package for this system.", "這個系統沒有現成的安裝包。", "此系统没有现成的安装包。";
    UpdateNotWritable => "Floret can't replace itself in this folder, so please download the new version.", "Floret 無法更換這個資料夾中的檔案，請自行下載新版本。", "Floret 无法替换此文件夹中的文件，请自行下载新版本。";
    UpdateNow => "Update", "更新", "更新";
    UpdateDownloading => "Downloading version {version}… {percent}%", "正在下載版本 {version}…{percent}%", "正在下载版本 {version}…{percent}%";
    UpdateReady => "Version {version} is ready. Floret saves your notes and restarts.", "版本 {version} 已準備就緒。Floret 會先儲存筆記，再重新啟動。", "版本 {version} 已准备就绪。Floret 会先保存笔记，再重新启动。";
    RestartNow => "Restart Now", "立即重新啟動", "立即重新启动";
    UpdateInstalling => "Installing version {version}…", "正在安裝版本 {version}…", "正在安装版本 {version}…";
    UpdateUnreachable => "GitHub, where new versions come from, can't be reached. Please check the internet connection and try again.", "連不上提供新版本的 GitHub。請檢查網路連線後再試一次。", "连不上提供新版本的 GitHub。请检查网络连接后再试一次。";
    UpdateNoRelease => "No version has been released yet.", "目前還沒有發布任何版本。", "目前还没有发布任何版本。";
    UpdateNotGenuine => "What was downloaded is damaged or doesn't come from Floret, so it isn't used. Please try again later.", "下載的內容已損壞或不是由 Floret 發布，因此沒有使用。請稍後再試一次。", "下载的内容已损坏或不是由 Floret 发布，因此没有使用。请稍后再试一次。";
    UpdateTooOld => "This version is too old to update by itself. Please get the new one from the download page.", "這個版本太舊，無法自行更新。請從下載頁面取得新版本。", "此版本太旧，无法自行更新。请从下载页面获取新版本。";
    UpdateDoesNotStart => "The new version doesn't start on this computer, so this one stays.", "新版本無法在這台電腦上啟動，因此保留目前的版本。", "新版本无法在此电脑上启动，因此保留当前版本。";
    UpdateStartByHand => "The new version is installed. Please start Floret again yourself.", "新版本已安裝完成，請自行重新開啟 Floret。", "新版本已安装完成，请自行重新打开 Floret。";
    UpdateHalfInstalled => "The update has stopped halfway. Please install Floret again from the download page. The old files are in {path}.", "更新在中途停止。請從下載頁面重新安裝 Floret。舊檔案在 {path}。", "更新在中途停止。请从下载页面重新安装 Floret。旧文件在 {path}。";
    UpdateFilesStuck => "Floret's files can't be changed: {path}. Another program may be using them, or the disk may be full.", "無法變更 Floret 的檔案：{path}。可能有其他程式正在使用，或磁碟空間已滿。", "无法更改 Floret 的文件：{path}。可能有其他程序正在使用，或磁盘空间已满。";
    UpdateNotSaved => "Some text can't be saved right now, so Floret doesn't restart yet. Please try again in a moment.", "目前有文字尚未儲存，所以 Floret 還不能重新啟動。請稍後再試一次。", "目前有文字尚未保存，所以 Floret 还不能重新启动。请稍后再试。";
    UpdateDone => "Floret is now version {version}", "Floret 已更新至版本 {version}", "Floret 已更新到版本 {version}";
    UpdateHint => "New Version", "有新版本", "有新版本";
    UpdateHintReady => "Restart to Update", "重新啟動以更新", "重新启动以更新";
    WhatsNew => "What's New", "更新內容", "更新内容";
    OpenDownloadPage => "Open Download Page", "開啟下載頁面", "打开下载页面";
    TryAgain => "Try Again", "再試一次", "重试";
    CheckAutomatically => "Check Automatically", "自動檢查", "自动检查";
    CheckAutomaticallyHint => "Asks GitHub once a day whether there is a new version. Floret downloads nothing until you choose to update.", "每天向 GitHub 詢問一次是否有新版本。在你選擇更新之前，Floret 不會下載任何東西。", "每天向 GitHub 询问一次是否有新版本。在你选择更新之前，Floret 不会下载任何内容。";

    // Appearance: theme, UI scale and fonts.
    ThemeHint => "Colors, corners and fonts of all windows, and the papers of notes.", "所有視窗的顏色、圓角與字型，以及筆記的紙張。", "所有窗口的颜色、圆角和字体，以及笔记的纸张。";
    ColorMode => "Color Mode", "深淺模式", "深浅模式";
    UiScale => "Interface Scale", "介面縮放", "界面缩放";
    UiScaleHint => "Sizes text, controls and windows together. Ctrl/Cmd with =, - or 0 also works in any window.", "一併調整文字、控制項與視窗的大小。在任何視窗按 Ctrl/Cmd 搭配 =、- 或 0 也可調整。", "同时调整文字、控件和窗口的大小。在任何窗口按 Ctrl/Cmd 加 =、- 或 0 也可调整。";
    UiScaleChanged => "Interface scale: {percent}%", "介面縮放：{percent}%", "界面缩放：{percent}%";
    UiFont => "Interface Font", "介面字型", "界面字体";
    UiFontHint => "Menus, labels and the text of rendered notes.", "選單、標籤與筆記預覽的內文。", "菜单、标签和笔记预览的正文。";
    EditorFont => "Editor Font", "編輯器字型", "编辑器字体";
    EditorFontHint => "The note editor and code in rendered notes.", "筆記編輯器與筆記預覽中的程式碼。", "笔记编辑器和笔记预览中的代码。";
    FontSystemDefault => "System Default", "系統預設", "系统默认";
    FontThemeDefault => "{font} (Theme)", "{font}（主題）", "{font}（主题）";
    FontNotInstalled => "{font} (not installed)", "{font}（未安裝）", "{font}（未安装）";
    FontsLoading => "Loading fonts…", "正在載入字型…", "正在加载字体…";
    SearchFonts => "Search fonts…", "搜尋字型…", "搜索字体…";
    NoMatchingFonts => "No matching fonts", "找不到符合的字型", "没有匹配的字体";
    UseDefaultFont => "Use the default", "改用預設字型", "改用默认字体";

    // Note colors.
    PaperTint => "Paper Tint", "紙張濃淡", "纸张浓淡";
    PaperTintHint => "How strongly the paper of notes shows their color.", "筆記紙張顏色的深淺。", "笔记纸张颜色的深浅。";
    CustomColor => "Custom Color", "自訂顏色", "自定义颜色";
    // The entry in the palettes and the "Color" menu that opens the former.
    CustomColorMenu => "Custom Color…", "自訂顏色…", "自定义颜色…";
    ColorHue => "Hue", "色相", "色相";
    ColorSaturation => "Saturation", "飽和度", "饱和度";
    ColorLightness => "Lightness", "明度", "明度";
    ColorCode => "Code", "色碼", "色码";
    PaperSample => "Notes read like this.", "筆記看起來像這樣。", "笔记看起来像这样。";
    OwnColors => "My Colors", "我的顏色", "我的颜色";
    NoOwnColors => "The colors you make stay here.", "調出的顏色會留在這裡。", "调出的颜色会留在这里。";
    ForgetOwnColor => "Remove This Color", "移除這個顏色", "移除这个颜色";
    Done => "Done", "完成", "完成";

    // About.
    AboutTagline => "Lightweight local-first Markdown notes & desktop tiles", "輕巧、本機優先的 Markdown 筆記與桌面便箋", "轻巧、本地优先的 Markdown 笔记与桌面便笺";
    AboutAcknowledgements => "Acknowledgements", "致謝", "致谢";
    AboutFloralCredit => "Floret's look and feel is inspired by Floral Notepaper by Achilng, released under the MIT License.", "Floret 的外觀與操作靈感來自 Achilng 的 Floral Notepaper（MIT 授權）。", "Floret 的外观与操作灵感来自 Achilng 的 Floral Notepaper（MIT 许可）。";
    AboutLicenseLink => "License", "授權條款", "许可证";

    // File dialog filters.
    MarkdownFiles => "Markdown", "Markdown", "Markdown";
    TextFiles => "Text", "純文字", "纯文本";
    ImageFiles => "Images", "圖片", "图片";

    // GitHub alert titles (`> [!NOTE]` …).
    AlertNote => "Note", "備註", "备注";
    AlertTip => "Tip", "提示", "提示";
    AlertImportant => "Important", "重要", "重要";
    AlertWarning => "Warning", "警告", "警告";
    AlertCaution => "Caution", "注意", "注意";
    // Above something that can be unfolded, if nobody has given it a title.
    Details => "Details", "詳細資料", "详细信息";

    // Integrations. Placeholders: `{path}`, `{folder}`, `{file}`, `{command}`, `{error}`.
    Integrations => "Integrations", "整合", "集成";
    CliMissing => "This copy of Floret has no command line program: {error}", "這份 Floret 沒有附帶命令列程式：{error}", "此 Floret 未附带命令行程序：{error}";
    IntegrationChecking => "Checking…", "正在檢查…", "正在检查…";
    CommandLine => "Command Line", "命令列", "命令行";
    CommandLineHint => "Use your notes in a terminal and in scripts.", "在終端機和指令碼中使用你的筆記。", "在终端和脚本中使用你的笔记。";
    CommandLineReady => "Ready: type floret-cli in a new terminal window.", "可以使用：在新的終端機視窗中輸入 floret-cli。", "可以使用：在新的终端窗口中输入 floret-cli。";
    CommandLineOther => "Terminals start another copy, which comes first on the PATH: {path}", "終端機會啟動 PATH 中順序在前的另一份程式：{path}", "终端会启动 PATH 中顺序在前的另一份程序：{path}";
    CommandLineFolder => "The folder {folder} is not on the PATH of your shell yet.", "資料夾 {folder} 還不在你 shell 的 PATH 中。", "文件夹 {folder} 还不在你 shell 的 PATH 中。";
    CommandLineNowhere => "Not on the PATH, so terminals can't find it.", "還不在 PATH 中，所以終端機找不到它。", "还不在 PATH 中，所以终端找不到它。";
    PathLineForFile => "Add this line to {file}, then open a new terminal window:", "將這一行加入 {file}，然後開啟新的終端機視窗：", "将这一行添加到 {file}，然后打开新的终端窗口：";
    PathLineOnce => "Run this once, then open a new terminal window:", "執行一次這個命令，然後開啟新的終端機視窗：", "运行一次此命令，然后打开新的终端窗口：";
    AddToPath => "Add", "加入", "添加";
    RemoveFromPath => "Remove", "移除", "移除";
    AiTools => "AI Tools (MCP)", "AI 工具（MCP）", "AI 工具（MCP）";
    AiToolsHint => "A connected tool can search, read and change your notes. What it reads goes to the AI service it uses.", "連接後，工具可以搜尋、讀取和修改你的筆記。它讀取的內容會傳送到它所使用的 AI 服務。", "连接后，工具可以搜索、读取和修改你的笔记。它读取的内容会发送到它所使用的 AI 服务。";
    ClientNotInstalled => "Not found on this computer.", "在這台電腦上找不到。", "在此电脑上未找到。";
    ClientNotConnected => "Not connected.", "尚未連接。", "尚未连接。";
    ClientConnected => "Connected. New sessions can use your notes.", "已連接。新的工作階段可以使用你的筆記。", "已连接。新的会话可以使用你的笔记。";
    ClientElsewhere => "Connected to another program: {command}", "已連接到另一個程式：{command}", "已连接到另一个程序：{command}";
    Connect => "Connect", "連接", "连接";
    Disconnect => "Disconnect", "中斷連接", "断开连接";
    OtherAiTools => "Other Tools", "其他工具", "其他工具";
    OtherAiToolsHint => "Copies the configuration that most MCP clients take in their settings file.", "複製大多數 MCP 用戶端可以在設定檔中使用的內容。", "复制大多数 MCP 客户端可以在配置文件中使用的内容。";
    Copy => "Copy", "複製", "复制";
}

/// What the system calls the place where deleted files go.
pub fn trash_name(locale: Locale) -> &'static str {
    match (Os::current(), locale) {
        (Os::Windows, Locale::English) => "Recycle Bin",
        (Os::Windows, Locale::TraditionalChinese) => "資源回收筒",
        (Os::MacOs, Locale::English) => "Trash",
        (Os::MacOs, Locale::SimplifiedChinese) => "废纸篓",
        (Os::Linux, Locale::English) => "trash",
        (Os::MacOs | Os::Linux, Locale::TraditionalChinese) => "垃圾桶",
        (Os::Windows | Os::Linux, Locale::SimplifiedChinese) => "回收站",
    }
}

/// The locale the UI currently shows. Falls back to English before the app
/// state exists (e.g. in unit tests).
pub fn active_locale(cx: &App) -> Locale {
    crate::state::FloretAppGlobal::try_state(cx).map_or_default(|state| state.read(cx).locale())
}

/// A core UI string in the active locale.
pub fn tr(cx: &App, key: TextKey) -> &'static str {
    active_locale(cx).tr(key)
}

/// An app-local UI string in the active locale.
pub fn tr_app(cx: &App, key: AppText) -> &'static str {
    key.get(active_locale(cx))
}

/// [`tr_app`] with `{name}` placeholders substituted from `args`. Unknown
/// placeholders stay verbatim, matching `Locale::tr_fmt`.
pub fn tr_app_fmt(cx: &App, key: AppText, args: &[(&str, &dyn fmt::Display)]) -> String {
    format_template(key.get(active_locale(cx)), args)
}

/// [`tr`] with placeholders, see `Locale::tr_fmt`.
pub fn tr_fmt(cx: &App, key: TextKey, args: &[(&str, &dyn fmt::Display)]) -> String {
    active_locale(cx).tr_fmt(key, args)
}

pub(crate) fn format_template(template: &str, args: &[(&str, &dyn fmt::Display)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let value = after_open.find('}').and_then(|close| {
            let name = &after_open[..close];
            args.iter()
                .find(|(arg, _)| *arg == name)
                .map(|(_, value)| (close, value))
        });
        match value {
            Some((close, value)) => {
                // Writing into a String cannot fail.
                let _ = write!(out, "{value}");
                rest = &after_open[close + 1..];
            }
            None => {
                out.push('{');
                rest = after_open;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_translated_and_non_empty() {
        for key in AppText::ALL {
            for locale in Locale::ALL {
                assert!(!key.get(locale).trim().is_empty(), "{key:?} / {locale:?}");
            }
        }
    }

    /// The formal word for "you" would read as if somebody else had written it.
    #[test]
    fn everybody_is_addressed_alike() {
        for locale in Locale::ALL {
            for key in AppText::ALL {
                assert!(!key.get(locale).contains('您'), "{key:?} / {locale:?}");
            }
            for key in TextKey::ALL {
                assert!(!locale.tr(*key).contains('您'), "{key:?} / {locale:?}");
            }
        }
    }

    #[test]
    fn placeholders_match_across_locales() {
        fn placeholders(text: &str) -> Vec<&str> {
            let mut names: Vec<&str> = text
                .split('{')
                .skip(1)
                .filter_map(|part| part.split_once('}').map(|(name, _)| name))
                .collect();
            names.sort_unstable();
            names
        }
        for key in AppText::ALL {
            let english = placeholders(key.get(Locale::English));
            for locale in Locale::ALL {
                assert_eq!(
                    placeholders(key.get(locale)),
                    english,
                    "{key:?} / {locale:?}"
                );
            }
        }
    }

    #[test]
    fn chinese_scripts_are_not_mixed() {
        for key in AppText::ALL {
            for locale in Locale::ALL {
                if let Some(c) = locale.foreign_script_char(key.get(locale)) {
                    panic!("{key:?}: {locale:?} contains {c:?} from the other script");
                }
            }
        }
    }

    #[test]
    fn format_template_substitutes_known_placeholders_only() {
        assert_eq!(
            format_template("{count} min ago", &[("count", &5)]),
            "5 min ago"
        );
        assert_eq!(
            format_template("{missing} {count}", &[("count", &1)]),
            "{missing} 1"
        );
        assert_eq!(format_template("no braces", &[]), "no braces");
    }
}
