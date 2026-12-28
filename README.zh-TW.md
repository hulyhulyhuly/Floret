<div align="center">

# Floret

**放在桌面上的 Markdown 便箋：輕巧、離線、原生。**

以純 Rust 和 [GPUI](https://www.gpui.rs/) 打造。沒有 WebView，沒有 Electron，也沒有 Tauri。

[English](README.md) · **繁體中文** · [简体中文](README.zh-CN.md)

[![CI](https://github.com/hulyhulyhuly/floret/actions/workflows/ci.yml/badge.svg)](https://github.com/hulyhulyhuly/floret/actions/workflows/ci.yml)
[![授權：MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![平台](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-informational)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/floret-dark.zh-TW.webp">
  <img src="docs/images/floret-light.zh-TW.webp" width="875" alt="Floret 的主視窗：左邊是筆記清單，右邊是其中一則筆記的 Markdown 與預覽。前方的桌面上還有三則筆記，以彩色便箋的樣子攤開。">
</picture>

**[下載](https://github.com/hulyhulyhuly/floret/releases/latest)** ·
[功能](docs/FEATURES.zh-TW.md) ·
[使用說明](docs/USAGE.zh-TW.md) ·
[更新內容（英文）](CHANGELOG.md)

</div>

Floret 把筆記存成你電腦裡的純 Markdown 檔案，再放到你需要的地方：有即時預覽的主視窗、隨手記的小視窗，或是一張張花箋般的桌面便箋。

## 功能

- **筆記放在桌面上**：任何筆記都能變成一張便箋，有十二種紙張顏色，也能自己調色。便箋之間可以相連、疊進同一個視窗，也會互相靠齊。
- **快速筆記**：不論正在用什麼程式，按一組快捷鍵就能記下想法。
- **Markdown 即時預覽**：支援表格、可勾選的待辦事項、提示框、可折疊的段落，以及有語法標示的程式碼。
- **連結與白板**：寫下 `[[另一則筆記]]` 就能連結；也能把筆記排在白板上，連結會畫成線。
- **很快就找得到**：有搜尋、標籤、分類和命令面板。
- **不怕弄丟**：自動儲存、保留先前的版本，刪除的筆記會先進系統的資源回收筒或垃圾桶。
- **檔案永遠是你的**：一則筆記就是一個 Markdown 檔案。不需要帳號，也不收集資料；Floret 只會為了自己的新版本而連線。
- **需要時，也能交給指令碼和 AI 工具**：附有命令列工具和 MCP 伺服器。

完整的說明在[功能一覽](docs/FEATURES.zh-TW.md)，包括[各系統的差異](docs/FEATURES.zh-TW.md#平台支援)。

## 安裝

從[最新版本](https://github.com/hulyhulyhuly/floret/releases/latest)下載適合你電腦的檔案：

| 系統 | 檔案 | 接著 |
| --- | --- | --- |
| **Windows** 10 或 11，x64 | `…-windows-x64-setup.exe` | 直接開啟，不需要系統管理員權限。想要免安裝版，請下載 `.zip`。 |
| **macOS** 12 以上，Apple 晶片 | `…-macos-arm64.dmg` | 把 Floret 拖到「應用程式」，再從那裡打開。使用 Homebrew：`brew install --cask hulyhulyhuly/tap/floret` |
| **Linux**，x64 | `…-linux-x64.tar.gz` | 解壓縮後執行 `./install.sh`。 |

Microsoft 和 Apple 都沒有審查過 Floret，所以第一次開啟時需要你允許：Windows 請選「其他資訊 → 仍要執行」，macOS 請到「系統設定 → 隱私權與安全性」按「強制打開」。

細節都在[安裝說明](docs/INSTALL.zh-TW.md)，包括驗證下載的檔案、[更新](docs/INSTALL.zh-TW.md#更新)、[設定 AI 工具](docs/INSTALL.zh-TW.md#附加功能)和[解除安裝](docs/INSTALL.zh-TW.md#解除安裝)。

## 使用方式

第一次開啟時，Floret 會用一則筆記帶你認識它。下面這些快捷鍵值得先記住；在 macOS 上，請把 `Ctrl` 換成 `Cmd`：

| 快捷鍵 | 作用 |
| --- | --- |
| `Ctrl+Alt+N` | 新增快速筆記（在任何程式中） |
| `Ctrl+Alt+H` | 顯示或隱藏桌面上的筆記（在任何程式中） |
| `Ctrl+N` | 新增筆記 |
| `Ctrl+Shift+T` | 把筆記放到桌面成為便箋，或收回來 |
| `Ctrl+J` | 尋找筆記或命令 |
| `Ctrl+1` / `2` / `3` / `4` | 編輯／分割／預覽／白板 |
| `Ctrl+L` | 連結到另一則筆記 |
| `Ctrl+/` | 查看並修改所有快捷鍵 |

更多說明：
[所有快捷鍵](docs/USAGE.zh-TW.md#快捷鍵) ·
[搜尋與標籤](docs/USAGE.zh-TW.md#搜尋與標籤) ·
[資料存在哪裡](docs/USAGE.zh-TW.md#資料存在哪裡) ·
[命令列](docs/USAGE.zh-TW.md#命令列與-mcp-伺服器) ·
[AI 工具（英文）](docs/AGENT_GUIDE.md)

## 從原始碼建置

先裝好 [rustup](https://rustup.rs) 和[你的系統需要的工具](docs/BUILDING.zh-TW.md#需要的工具)，再執行：

```sh
git clone https://github.com/hulyhulyhuly/floret.git
cd floret
cargo run              # try it
cargo xtask install    # install it for your account
```

其餘請見[建置說明](docs/BUILDING.zh-TW.md)。[ARCHITECTURE.md](docs/ARCHITECTURE.md) 說明 Floret 的架構，[RELEASING.md](docs/RELEASING.md) 說明如何發佈新版本，[SECURITY.md](SECURITY.md) 說明如何私下回報安全問題；這三份只有英文版。

## 致謝

Floret 的便箋與桌面體驗，靈感來自 [@Achilng](https://github.com/Achilng) 以 MIT 授權釋出的 **[Floral Notepaper](https://github.com/Achilng/floral-notepaper)**（花笺）。謝謝你美好的設計，才有了這個專案。Floret 是從頭獨立寫成的程式，不含其中的程式碼、圖像或翻譯，詳見 [NOTICE](NOTICE)。

*Kohaku Gems* 主題的配色與名稱來自 [Kohaku-Lab](https://github.com/Kohaku-Lab) 的 [KohakuTerrarium](https://github.com/Kohaku-Lab/KohakuTerrarium)。

Floret 也建立在這些專案之上：[GPUI](https://www.gpui.rs/)、[gpui-component](https://github.com/longbridge/gpui-component)（透過 [`gpui-kit`](https://crates.io/crates/gpui-kit)）、[markdown-rs](https://github.com/wooorm/markdown-rs)、[tray-icon](https://github.com/tauri-apps/tray-icon)、[global-hotkey](https://github.com/tauri-apps/global-hotkey)、[rfd](https://github.com/PolyMeilex/rfd)、[arboard](https://github.com/1Password/arboard) 與 [Lucide](https://lucide.dev) 圖示。

## 授權

[MIT](LICENSE)，著作權 © 2026 Huly。所用函式庫的授權條款在 [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)，每個安裝包也都附有一份。
