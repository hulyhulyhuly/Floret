# 使用 Floret

[English](USAGE.md) · **繁體中文** · [简体中文](USAGE.zh-CN.md)

這裡說明快捷鍵、搜尋、筆記存放的位置，以及如何在終端機中使用 Floret。Floret 能做什麼，請見[功能一覽](FEATURES.zh-TW.md)。

## 快捷鍵

在 Windows 和 Linux 上是 `Ctrl`，在 macOS 上是 `Cmd`。隨時按 `Ctrl/Cmd+/`，就能在「設定 → 快捷鍵」看到全部。也可以在那裡更改：點一下命令的按鍵，再按下新的組合；用加號新增第二組，或移除其中一組。工具提示和命令面板會顯示你選的按鍵。預設如下：

| 快捷鍵 | 作用 | 適用位置 |
| --- | --- | --- |
| `Ctrl/Cmd+N` | 在主視窗新增筆記 | 所有視窗 |
| `Ctrl/Cmd+Shift+N` | 新增快速筆記 | 所有視窗 |
| `Ctrl/Cmd+,` | 設定 | 所有視窗 |
| `Ctrl/Cmd+/` | 快捷鍵一覽 | 所有視窗 |
| `F1` | 關於 | 所有視窗 |
| `Ctrl/Cmd+=`／`-`／`0` | 放大介面／縮小介面／恢復 100% | 所有視窗 |
| `Ctrl/Cmd+Q` | 結束 | 所有視窗 |
| `Ctrl/Cmd+J` | 命令面板與快速切換 | 主視窗 |
| `Ctrl/Cmd+1`／`2`／`3` | 編輯／分割／預覽 | 主視窗 |
| `Ctrl/Cmd+F` | 搜尋筆記（焦點在內文或預覽時，則在這則筆記中尋找） | 主視窗 |
| `Ctrl/Cmd+F` | 搜尋設定 | 設定 |
| `Alt+Up`／`Alt+Down` | 側邊欄的上一則／下一則筆記 | 主視窗 |
| `Up`／`Down`，加上 `Shift` 或按 `Ctrl/Cmd+A` 可選取 | 在筆記之間移動 | 筆記清單 |
| `Enter`／`Delete` | 前往內文／刪除選取的筆記 | 筆記清單 |
| `F2` | 前往筆記標題 | 主視窗 |
| `Ctrl/Cmd+\` | 顯示／隱藏側邊欄 | 主視窗 |
| `Ctrl/Cmd+P` | 置頂／取消置頂 | 主視窗 |
| `Ctrl/Cmd+Shift+T` | 把筆記開成桌面便箋，或關閉便箋 | 主視窗 |
| `Ctrl/Cmd+Shift+C` | 複製 Markdown | 主視窗、便箋、快速筆記 |
| `Ctrl/Cmd+L` | 連結到筆記，或取消連結 | 主視窗、便箋 |
| `Ctrl/Cmd`+點一下 | 在另一種視窗中開啟連結的筆記 | 主視窗、便箋 |
| `Ctrl/Cmd+Alt+1`–`9`、`0` | 更改紙張顏色（色盤的前十種） | 主視窗、便箋、快速筆記 |
| `Ctrl/Cmd+O`／`Ctrl/Cmd+E` | 匯入／匯出 Markdown | 主視窗 |
| `Ctrl/Cmd+Shift+Backspace` | 把筆記移到資源回收筒或垃圾桶 | 主視窗、便箋 |
| `Ctrl/Cmd+W` | 關閉視窗 | 主視窗、便箋、快速筆記 |
| `Enter`／`E` | 直接編輯便箋（檢視時） | 桌面便箋 |
| `Ctrl/Cmd+E` | 開始／結束直接編輯 | 桌面便箋 |
| `Esc` | 完成編輯 | 桌面便箋 |
| `Ctrl/Cmd+Enter` | 在主視窗中開啟 | 桌面便箋 |
| `Ctrl/Cmd+Shift+S` | 收起／展開便箋 | 桌面便箋 |
| `Ctrl/Cmd+Z`／`Ctrl/Cmd+Y` | 復原／重做移動、縮放和連結（檢視時） | 桌面便箋 |
| `Ctrl/Cmd+Shift+L` | 把相連的便箋並排收攏（檢視時） | 桌面便箋 |
| `Ctrl/Cmd+Shift+K` | 把相連的便箋疊進同一個視窗（檢視時） | 桌面便箋 |
| `Ctrl/Cmd+Shift+P` | 切換保持在最上層 | 桌面便箋 |
| `Ctrl/Cmd+Shift+D` | 切換保持在最下層 | 桌面便箋 |
| `Ctrl/Cmd+Alt+=`／`-` | 提高／降低便箋不透明度 | 桌面便箋 |
| `Ctrl/Cmd+Shift+M` | 切換便箋是否轉譯 Markdown | 桌面便箋 |
| `Ctrl/Cmd+Shift+A` | 將筆記加入此視窗 | 桌面便箋 |
| `Ctrl/Cmd+Shift+U` | 把便箋移到獨立視窗 | 同一個視窗中的便箋 |
| `Ctrl/Cmd+Shift+G` | 切換上下排列／分頁 | 同一個視窗中的便箋 |
| `Ctrl+Tab`／`Ctrl+Shift+Tab` | 下一張／上一張便箋 | 同一個視窗中的便箋 |
| `Ctrl+Shift+Page Down`／`Page Up` | 把便箋往後／往前移 | 同一個視窗中的便箋 |
| `Ctrl/Cmd+Shift+W` | 關閉視窗中的所有便箋 | 同一個視窗中的便箋 |
| `Ctrl/Cmd+4` | 顯示白板 | 主視窗 |
| `Tab`／`Shift+Tab` | 下一張／上一張卡片 | 白板 |
| `Enter` | 在白板旁編輯筆記，或編輯框架標題、連線文字 | 白板 |
| `Esc` | 關閉白板旁的筆記 | 主視窗 |
| `A`／`F` | 加入筆記／框起選取的卡片 | 白板 |
| `←` `→` `↑` `↓`，加上 `Shift` 移動更遠 | 移動選取的項目；沒有選取時移動白板 | 白板 |
| `Shift`+點一下、`Shift`+拖曳／`Ctrl/Cmd+A` | 選取多張卡片／全選 | 白板 |
| `Ctrl/Cmd+V` | 把複製的內容變成筆記 | 白板 |
| `Delete` | 從白板移除卡片，或移除框架、連結 | 白板 |
| `Ctrl/Cmd+Z`／`Ctrl/Cmd+Shift+Z` | 復原／重做 | 白板 |
| `Ctrl/Cmd`+滾輪、`+`／`-`／`0`／`1` | 縮放、放大／縮小／原始大小／顯示全部 | 白板 |
| `Ctrl/Cmd+Enter`／`Esc` | 儲存並關閉（沒有內容則捨棄） | 快速筆記 |
| `Ctrl/Cmd+Shift+T` | 把快速筆記釘選為桌面便箋 | 快速筆記 |
| `Ctrl/Cmd+Shift+O` | 在主視窗中開啟快速筆記 | 快速筆記 |
| `Ctrl/Cmd+Shift+Backspace` | 捨棄快速筆記 | 快速筆記 |
| `Enter`／`Tab`／`Shift+Tab` | 接續清單或引用／縮排項目／減少縮排 | 編輯器 |
| `Tab`／`Shift+Tab` | 表格的下一格／上一格 | 編輯器 |
| `Ctrl/Cmd+S` | 立即儲存 | 編輯器、主視窗 |
| `Ctrl/Cmd+B`／`I`／`Shift+X` | 粗體／斜體／刪除線 | 編輯器 |
| ``Ctrl+` ``／`Ctrl/Cmd+Shift+K` | 行內程式碼／程式碼區塊（行內程式碼在所有系統上都用 `Ctrl`） | 編輯器 |
| `Ctrl/Cmd+K`／`Shift+H` | 插入連結／切換標題 | 編輯器 |
| `Ctrl/Cmd+Shift+8`／`7`／`L`／`.` | 項目符號清單／編號清單／待辦清單／引用 | 編輯器 |
| `Ctrl/Cmd+Shift+I`／`Shift+V` | 插入圖片／貼上剪貼簿中的圖片 | 編輯器 |

全域快捷鍵在 Floret 位於背景時也有效：

| 預設 | 作用 |
| --- | --- |
| `Ctrl/Cmd+Alt+N` | 新增快速筆記 |
| `Ctrl/Cmd+Alt+H` | 顯示／隱藏所有筆記視窗 |
| （未設定） | 顯示／隱藏主視窗 |

## 搜尋與標籤

側邊欄的搜尋框可以輸入多個條件，以空格分隔，筆記必須符合全部條件。搜尋不分大小寫。`floret-cli note search`、`floret-cli note list --search`，以及 MCP 的 `search_notes` 和 `list_notes` 工具都用相同的語法。

| 條件 | 符合的筆記 |
| --- | --- |
| `牛奶 雞蛋` | 標題、內文或分類含有每一個詞，順序不拘 |
| `"買 牛奶"` | 含有完全相同的片語 |
| `-草稿`、`-"舊 計畫"`、`-#標籤` | 不符合 `-` 後面的條件 |
| `#rust`、`tag:rust`、`tag:"我的 標籤"` | 有這個標籤（完整名稱） |
| `color:blue` | 是這個紙張顏色：`yellow`、`green`、`blue`、`pink`、`purple`、`gray`、`orange`、`teal`、`indigo`、`red`、`brown`、`white`，或自訂顏色的色碼，例如 `color:#7c3aed` |
| `is:pinned` | 已置頂 |
| `is:tile` | 已開成桌面便箋 |
| `has:todo` | 有待辦事項 |
| `has:open`／`has:done` | 有未勾選／已勾選的待辦事項 |
| `has:links` | 與其他筆記相連，不論方向 |
| `links:01a2b31f` | 與這個 id 的筆記相連（也可以用至少 4 位、不重複的開頭） |
| `cat:工作`、`category:"我的 工作"` | 在這個分類中（完整名稱） |
| `cat:""` | 沒有分類 |

不在表中的 `key:value`，例如 `12:30` 或 `std::io`，會當成一般文字搜尋。

找到的筆記會在清單、內文和預覽中標出搜尋的字詞。`Enter` 會打開第一則，`Down` 會移到清單。

標籤是筆記 Markdown 的一部分，不在中繼資料檔裡：

- **寫在文字中**：`#標籤` 由文字、數字、`-`、`_` 和 `/` 組成，以文字或數字開頭。`#` 必須在行首，或接在空格、左括號、中日韓標點，或 `) ] } ! , ;` 其中一個字元後面。程式碼、連結、原始 HTML、跳脫的 `\#`，以及 `#fff` 這類色碼都不算標籤。
- **front matter**：YAML 最上層的 `tags:`，可以寫成 `[a, b]`、`- a` 清單，或以逗號分隔的文字。

## 資料存在哪裡

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| 設定 | Floret 資料夾中的 `data\config.json` | `~/Library/Application Support/floret/config.json` | `$XDG_CONFIG_HOME/floret/config.json`（`~/.config/floret`） |
| 筆記和圖片 | Floret 資料夾中的 `data\` | `~/Library/Application Support/floret/` | `$XDG_DATA_HOME/floret/`（`~/.local/share/floret`） |

「設定 → 儲存空間」和 `floret-cli setup data status` 會顯示你的資料在哪裡。

在 Windows 上，Floret 的資料夾就是 `floret.exe` 所在的地方：zip 解壓縮後的資料夾；使用安裝程式時，如果沒有另外指定，則是 `%LOCALAPPDATA%\Programs\Floret`。所有啟動這一份 Floret 的人，用的都是同一批筆記。有兩種情況會改用 `%APPDATA%\floret`：

- 那裡已經有設定或筆記，因為 Floret 1.0 把資料存在那裡。Floret 會繼續使用，直到你用「設定 → 儲存空間 → 移到 Floret 的資料夾」、安裝程式或 `floret-cli setup data move` 搬移。每個檔案都會先複製並比對，舊檔案才會移到資源回收筒；
- Floret 無法寫入自己的資料夾，或是你用 `cargo build` 建置的版本。如果是後者，在程式旁邊放一個空的 `data` 資料夾，就會改用那裡。

`FLORET_HOME` 會取代表中的兩列。也可以在「設定 → 儲存空間」只把筆記移到任何資料夾。設定檔旁邊的 `session.json` 記錄 Floret 上次的狀態，例如主視窗的位置。資料目錄的內容如下：

```text
notes/<uuid>.md       note body (plain Markdown)
meta/<uuid>.json      metadata sidecar (color, geometry, category, pin, ...)
images/<uuid>.<ext>   pasted or imported images, referenced as images/<file>
history/<uuid>.jsonl  earlier texts of a note (deleted together with it)
deleted/<title>/      a note on its way to the trash, or back from there
boards/<uuid>.json    a board: where the cards of its notes and its frames are
categories.json       category list (so empty categories persist)
tile_groups.json      which tiles share a window
.seeded               first-run marker for the welcome note
```

筆記 id 是 UUIDv7，所以檔案會依建立時間排序。設定檔和中繼資料檔都有 `schema_version`，供日後轉換格式使用。

## 從終端機啟動 Floret

```text
floret [OPTIONS] [FILE]
```

| 引數／選項 | 說明 |
| --- | --- |
| `[FILE]` | 要匯入並開啟的 Markdown（`.md`、`.markdown`）或文字檔（`.txt`）。如果 Floret 已在執行，檔案會交給執行中的那一份。 |
| `--hidden` | 啟動後只留在系統匣，不打開主視窗。「登入時自動啟動」會使用它；有指定 `FILE` 時則會忽略。如果沒有系統匣，也沒有恢復的便箋能讓你找到 Floret，仍會打開主視窗。 |
| `--home <DIR>` | 把設定、筆記和圖片放在 `DIR` 下，和 `FLORET_HOME` 相同，而且優先於該變數。 |
| `--quit` | 讓執行中的 Floret 儲存所有內容後結束，並等到它結束。超過 15 秒視為失敗；沒有執行中的 Floret 則立即成功。 |
| `-h`、`--help` | 顯示說明後結束。 |
| `-V`、`--version` | 顯示版本後結束。 |
| `--` | 之後的內容不再當成選項，例如 `floret -- --odd-name.md`。 |

遇到不認得的選項或多餘的引數時，會以結束代碼 `2` 拒絕執行。

| 環境變數 | 說明 |
| --- | --- |
| `FLORET_HOME` | 把所有東西放在同一個資料夾：設定在 `$FLORET_HOME/config/config.json`，筆記、中繼資料和圖片在 `$FLORET_HOME/data/`。適合在不動到真正筆記的情況下試用，或在 macOS 和 Linux 上做成可攜版本。請使用絕對路徑。 |
| `RUST_LOG` | 寫到 stderr 的診斷紀錄篩選條件（預設 `info`），例如 `RUST_LOG=floret=debug`。 |

```sh
# A throwaway library inside the repository (ignored by .gitignore)
FLORET_HOME="$PWD/.floret" cargo run
```

```powershell
# PowerShell
$env:FLORET_HOME = "$PWD\.floret"; cargo run
```

## 命令列與 MCP 伺服器

`floret-cli` 隨 Floret 提供。[附加功能](INSTALL.zh-TW.md#附加功能)說明如何把它加入 `PATH`（`floret-cli setup path add`），以及如何連接 AI 工具（`floret-cli setup mcp add`）。它使用的筆記和 Floret 相同，不論 Floret 是否在執行；執行中的 Floret 會立刻顯示每項變更。

```sh
floret-cli info --json
floret-cli note list --pinned --json
floret-cli note create --title "Release checklist" --category Work --stdin --json <<'EOF'
- [ ] Run cross-platform CI
- [ ] Tag release
EOF
floret-cli task list <id-or-prefix> --json
floret-cli task toggle <id-or-prefix> 0 --if-unmodified-since <updated_at> --json
floret-cli tile open <id-or-prefix> --layer always-on-top --json
floret-cli link add <id-or-prefix> <target-id-or-prefix> --label next --json

# Run as a stdio MCP server; AI tools do this themselves
floret-cli mcp [--read-only]
```

- **給指令碼使用**：`--json` 會以 JSON 把結果寫到 stdout、錯誤寫到 stderr；[結束代碼](AGENT_GUIDE.md#6-shared-error-codes)（英文）會說明是哪一種錯誤。
- **來自其他程式的文字**：`note create` 會接收以管線傳入的內容，但最多只等兩秒讓它開始。加上 `--stdin` 則會一直等下去。
- **Id**：可以用 UUID，或至少 4 位十六進位數字、不重複的開頭來指定筆記。請儲存完整的 `id`，不要儲存 `short_id`。
- **不會蓋掉別人的修改**：加上 `--if-unmodified-since` 後，如果筆記在你讀取之後被改過，命令就會拒絕修改。如果 Floret 的編輯器中有尚未儲存的文字，仍以編輯器為準（見[跨程序並行處理](ARCHITECTURE.md#cross-process-concurrency)，英文）。
- **筆記之間的連結**：`link list` 會列出兩個方向的連結，包括寫在內文中的。`link add` 和 `link remove` 不會改動內文。
- **白板**：`board export <name-or-id> <folder>` 會把白板寫成 JSON Canvas 檔案，並附上筆記的 Markdown 檔案和圖片；`board import <file>` 則會從這種檔案建立白板和筆記。

**[AGENT_GUIDE.md](AGENT_GUIDE.md)**（英文）說明每種 AI 工具的設定方式，並比較 CLI 與 MCP 伺服器。**[SKILL.md](../skills/floret-notes/SKILL.md)**（英文）是可以直接使用的 Agent Skill。
