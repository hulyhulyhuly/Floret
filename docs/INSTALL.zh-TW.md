# 安裝 Floret

[English](INSTALL.md) · **繁體中文** · [简体中文](INSTALL.zh-CN.md)

這裡說明如何安裝、更新和解除安裝 Floret，以及如何設定命令列和 AI 工具。

檔案在[最新版本](https://github.com/hulyhulyhuly/floret/releases/latest)的 *Assets* 下方。`<version>` 代表版本號碼，例如 `1.1.0`。

| 你的電腦 | 檔案 |
| --- | --- |
| Windows 10 1703 版以上，64 位元（x64） | `floret-<version>-windows-x64-setup.exe`（安裝程式）或 `floret-<version>-windows-x64.zip`（免安裝版） |
| 使用 Apple 晶片（M1 以上）的 Mac，macOS 12 以上 | `floret-<version>-macos-arm64.dmg` |
| 64 位元 PC（x64）上的 Linux | `floret-<version>-linux-x64.tar.gz` |

沒有提供 Intel 處理器 Mac 的安裝包；蘋果選單的「關於這台 Mac」會顯示你的 Mac 是哪一種。`.app.tar.gz` 和 `latest.json` 是 Floret 自動更新時使用的檔案。其他系統請見[從原始碼建置](BUILDING.zh-TW.md)。

要驗證下載的檔案，請和 `SHA256SUMS` 中的校驗碼比對，或執行 `gh attestation verify <file> --repo hulyhulyhuly/floret`。做法請見 [SECURITY.md](../SECURITY.md#checking-a-download)（英文）。

## Windows

打開安裝程式，照著步驟進行。Floret 只會安裝到你的帳號，不需要系統管理員權限。筆記和設定也會放在同一個資料夾，如果不想放在 C 槽，請選擇其他磁碟上的資料夾。過程中還可以選擇是否建立桌面圖示，以及是否加入[附加功能](#附加功能)，這些預設都不會勾選。

如果你用過 Floret 1.0，筆記還在你的使用者設定檔中。安裝程式會提議搬過來，除非你取消，否則就會搬移。

這些檔案沒有使用 Windows 認得的憑證簽署。如果出現「Windows 已保護您的電腦」，請按「其他資訊」，再按「仍要執行」。在部分 Windows 11 電腦上，智慧型應用程式控制會封鎖不明程式，而且沒有這個按鈕，也[無法為單一程式設定例外](https://support.microsoft.com/zh-tw/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003)。

不使用安裝程式：把 zip 解壓縮到一個會長期保留的新資料夾，再打開其中的 `floret.exe`。筆記和設定會放在旁邊的 `data` 資料夾，而 zip 裡不含這個資料夾，所以更新時也可以先結束 Floret，再把新版本直接解壓縮覆蓋舊版本。

## macOS

1. 打開磁碟映像檔，把 Floret 拖到「應用程式」。
2. 從「應用程式」檔案夾打開 Floret。請不要跳過第一步，否則 macOS 會從暫時的位置執行 Floret，既無法更新，也無法在登入時啟動。
3. 第一次打開時，macOS 會拒絕，因為 Apple 沒有審查（「公證」）過 Floret。請按「完成」，不要把它丟到垃圾桶。
4. 打開「系統設定 → 隱私權與安全性」，往下捲到「安全性」，按「強制打開」。這個按鈕在你嘗試打開 Floret 後，大約會保留一小時。接著確認要打開；macOS 可能會要求輸入密碼。

這個步驟只需要做一次。Apple 的說明在[打開來自未知開發者的 Mac App](https://support.apple.com/zh-tw/guide/mac-help/mh40616/mac)。

使用 [Homebrew](https://brew.sh) 的話，一行命令就能代替第一步：

```sh
brew install --cask hulyhulyhuly/tap/floret
```

它也會把 `floret-cli` 加入 `PATH`。如果之前用磁碟映像檔安裝過，請先結束 Floret 並刪除 `Floret.app`，筆記和設定都會留著。

## Linux

解壓縮檔案，在解壓縮出來的 `floret` 資料夾中打開終端機，執行：

```sh
./install.sh
```

Floret 會安裝到你帳號的 `~/.local`，不需要 root 權限，也會加入桌面環境的選單。`./install.sh --prefix DIR` 可以安裝到其他地方。

Floret 需要 glibc 2.35 以上（用 `ldd --version` 查看你的版本）。Ubuntu 22.04、Debian 12、Fedora 36、openSUSE Leap 15.6、AlmaLinux 10 和它們之後的版本都符合；Debian 11 和 AlmaLinux 9 則不符合。另外還需要 Vulkan 或 OpenGL ES 驅動程式，桌面系統通常已經有了。

## 解除安裝

- **Windows，使用安裝程式**：在 Windows 設定的「應用程式」中移除 Floret。過程中會問你要保留筆記和設定，還是永久刪除。如果保留，`data` 資料夾會留著，之後安裝到同一個資料夾，Floret 就會再找到它。附加功能和「登入時自動啟動」也會一併移除。
- **Windows 的 zip**：在 Floret 的設定中關閉「登入時自動啟動」，並移除你在「整合」中設定的項目。然後結束 Floret，刪除整個資料夾；要保留筆記和設定，就只留下 `data`。
- **macOS**：同樣先在 Floret 的設定中關閉和移除，再結束 Floret，刪除 `Floret.app`。筆記和設定會保留。用 Homebrew 安裝的，請改執行 `brew uninstall --cask floret`，不要直接刪除。
- **Linux**：執行 `~/.local/share/doc/floret/install.sh --uninstall`。附加功能和「登入時自動啟動」也會一併移除，筆記和設定會保留。改用 `--purge` 則會在詢問後一併刪除。

要刪除保留下來的筆記和設定，請移除[資料存在哪裡](USAGE.zh-TW.md#資料存在哪裡)所列的資料夾。Floret 還沒解除安裝時，也可以用 `floret-cli setup data delete`。

## 更新

Floret 會向 GitHub 詢問是否有新版本：啟動半分鐘後一次，之後執行期間每天一次；失敗時每小時再試一次。它會取得最新版本的兩個小檔案：安裝包清單，以及這份清單的簽章。請求中會包含目前的 Floret 版本，不會包含任何關於你或筆記的資訊。

要關閉的話，請到「設定 → 一般 → 更新 → 自動檢查」。不論是否關閉，都可以用同一處的「立即檢查」。

其餘由你決定：

1. 有新版本時，主視窗的狀態列會顯示「有新版本」，點一下會前往設定。按「更新」就會下載。
2. Floret 會檢查簽章、大小和 SHA-256 校驗碼，並試著啟動新版本，確認它能在你的電腦上執行。
3. 按「立即重新啟動」後，Floret 會儲存筆記、換掉舊版本，再啟動新版本。如果替換失敗，就會把舊檔案放回去。

簽章的作用請見 [SECURITY.md](../SECURITY.md#what-protects-an-update)（英文）。如果 Floret 無法自行替換，例如你沒有權限寫入它的資料夾，它會告訴你，並帶你前往下載頁面。這時請把新版本安裝到舊版本上，筆記和設定都會留著。

用一般的 `cargo build` 建置的版本，或由他人打包的版本（例如 Linux 發行版），不會自動檢查。「立即檢查」仍會告訴你有沒有新版本，但請用當初取得它的方式更新。

## 附加功能

在 Floret 以外的地方也能使用你的筆記，方式有兩種。兩種用的都是 `floret-cli` 這個程式，每個下載檔裡都有，不需要另外下載，只要設定：

- **命令列**：在終端機輸入 `floret-cli`，就能讀取和修改筆記。設定時會把它加入你的 `PATH`。
- **AI 工具（MCP）**：讓 AI 工具搜尋、讀取和修改你的筆記。設定時會向該工具註冊 `floret-cli mcp`。工具讀取的內容會傳送到它所使用的 AI 服務。

有三種設定方式：

- 在 Windows 安裝程式中，或[從原始碼安裝](BUILDING.zh-TW.md#從原始碼安裝)時選擇；
- 隨時在「設定 → 整合」中設定；
- 執行 `floret-cli setup path add` 和 `floret-cli setup mcp add`。

後兩種也可以移除（把 `add` 換成 `remove`）和查看狀態（`status`）。`floret-cli` 還沒加入 `PATH` 時，請用完整路徑執行：

| | `floret-cli` |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Programs\Floret\floret-cli.exe`，或你選擇的資料夾 |
| macOS | `/Applications/Floret.app/Contents/MacOS/floret-cli` |
| Linux | `~/.local/bin/floret-cli`；許多系統的 `PATH` 已經包含這個資料夾 |

在 macOS 和 Linux 上，Floret 不會修改 shell 的設定檔。如果缺少某一行，它會告訴你要加入什麼。

Floret 認得 **Claude Code**、**Codex CLI**、**Antigravity CLI** 和 **Gemini CLI**，會透過它們自己的命令來設定。其他支援 MCP 的工具，例如 Claude Desktop，請從設定的「其他工具」複製設定內容，或用 `floret-cli setup mcp config` 印出來。細節請見 [AI 工具指南](AGENT_GUIDE.md)（英文），包括如何只給工具讀取權限。
