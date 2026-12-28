# 從原始碼建置 Floret

[English](BUILDING.md) · **繁體中文** · [简体中文](BUILDING.zh-CN.md)

這裡說明需要哪些工具、如何自行建置和安裝 Floret，以及如何參與開發。Floret 的架構請見 [ARCHITECTURE.md](ARCHITECTURE.md)（英文）。

## 需要的工具

- **[rustup](https://rustup.rs)**：Floret 使用最新的 nightly 版 Rust。`rust-toolchain.toml` 指定了確切的版本，第一次在這個資料夾執行 `cargo` 時，`rustup` 會自動下載；你的預設工具鏈不會改變。不是由 `rustup` 安裝的 `cargo`，例如 Linux 發行版的套件，無法使用。
- **Windows**：MSVC 工具鏈（Visual Studio 2022 或它的 Build Tools，並安裝「使用 C++ 的桌面開發」工作負載）和 Windows SDK。GPUI 會用 SDK 的 `fxc.exe` 編譯 HLSL 著色器。如果建置時找不到它，請把 `GPUI_FXC_PATH` 設為它的完整路徑。
- **macOS**：Xcode Command Line Tools（`xcode-select --install`）。
- **Linux**：C 工具鏈、`pkg-config`，以及相依函式庫的開發標頭檔。Wayland、Vulkan 和 EGL 是在執行時載入，建置時不需要它們的 `-dev` 套件。

  ```sh
  # Debian / Ubuntu
  sudo apt-get install -y build-essential pkg-config \
    libfontconfig-dev libfreetype-dev \
    libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev

  # Fedora
  sudo dnf install -y gcc gcc-c++ pkgconf-pkg-config \
    fontconfig-devel freetype-devel \
    libxcb-devel libxkbcommon-devel libxkbcommon-x11-devel

  # Arch Linux
  sudo pacman -S --needed base-devel pkgconf \
    fontconfig freetype2 libxcb libxkbcommon libxkbcommon-x11
  ```

  要**執行** Floret，還需要可用的 Vulkan 驅動程式（例如 `mesa-vulkan-drivers`），或透過 EGL 的 OpenGL ES。桌面發行版通常已經內建。

## 建置與執行

```sh
git clone https://github.com/hulyhulyhuly/floret.git
cd floret

cargo run                        # debug build of the `floret` binary
cargo run -- --help              # pass arguments after `--`
cargo build --release            # optimized binary: target/release/floret(.exe)
cargo build --release -p floret-app -p floret-cli    # the same with floret-cli
cargo test --workspace           # all unit and integration tests
```

`floret-app` 是 workspace 的預設成員，所以在儲存庫根目錄執行 `cargo run` 和 `cargo build`，就會建置 `floret`。即使是 debug 版本，GPUI 的繪圖和排版 crate 也會以 `opt-level = 3` 編譯，所以程式執行起來依然流暢，而你自己的 crate 仍能增量重建。

## 從原始碼安裝

```sh
cargo xtask install              # build Floret and install it for your account
cargo xtask uninstall            # undo that; notes and settings are kept
```

Floret 會安裝到和安裝包相同的資料夾（見[附加功能](INSTALL.zh-TW.md#附加功能)）。在 macOS 上，如果你無法寫入 `/Applications`，就會改用 `~/Applications`。在終端機中執行時，`install` 會先問你要不要設定兩項附加功能。

| `install` 的選項 | 說明 |
| --- | --- |
| `--cli`、`--no-cli` | 設定或不設定命令列，不再詢問。 |
| `--mcp`、`--no-mcp` | 設定或不設定 AI 工具，不再詢問。 |
| `--yes` | 完全不詢問，只設定其他選項所指定的項目。 |
| `--dir <DIR>` | 安裝到其他地方：Windows 上是程式資料夾，macOS 上是放置 `Floret.app` 的資料夾，Linux 上是安裝前綴（prefix）。`uninstall` 也接受這個選項。 |

## 建立安裝包

```sh
cargo xtask package              # writes the packages to target/package
```

`--out <DIR>` 可以指定其他資料夾。Windows 安裝程式需要 [Inno Setup 6](https://jrsoftware.org/isinfo.php)；沒有它就只會產生 zip。

這兩個命令適用於 Floret 有發佈安裝包的電腦：x64 的 Windows 和 Linux，以及使用 Apple 晶片的 Mac。它們和一般的 `cargo build --release` 有三點不同：

- 會同時建置 `floret` 和 `floret-cli`，並加入圖示、選單項目和授權條款。「設定 → 整合」需要這兩個程式放在同一個資料夾。
- 會在編譯時標記這一份屬於安裝包（`FLORET_SELF_UPDATE=1`）。這樣的版本會檢查[更新](INSTALL.zh-TW.md#更新)，也能換成新發佈的版本；其他版本則由你自行更新。
- 在 Windows 上，會把 C 執行階段連結進程式，使用者不需要安裝 Visual C++ 可轉散發套件。在 macOS 上，會產生可在 macOS 12 以上執行的 App，並以 ad hoc 方式簽署。

## 開發

```sh
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

只要 pull request 改動了文件以外的內容，[GitHub Actions](../.github/workflows/ci.yml) 就會在 Windows 和 Linux 上執行 `rustfmt`、Clippy（警告視為錯誤）、完整的測試，以及 `floret` 和 `floret-cli` 的 release 建置；合併到 `main` 之後，也會在 macOS 上執行。所有測試都不需要顯示器，所以 Linux 的 CI 不必使用 `xvfb`。這個專案的 Rust 寫法請見 [.claude/rules/rust-modern.md](../.claude/rules/rust-modern.md)（英文）。

- [CHANGELOG.md](../CHANGELOG.md)：每個版本的變更（英文）。
- [RELEASING.md](RELEASING.md)：如何發佈新版本（英文）。
- [SECURITY.md](../SECURITY.md)：如何私下回報安全問題（英文）。

README 和 `docs/` 中的 `FEATURES`、`INSTALL`、`USAGE`、`BUILDING` 都有三種語言。修改其中一種語言時，請一併修改另外兩種（`.zh-TW.md` 和 `.zh-CN.md`），並使用程式介面在該語言中的用詞。其餘文件只有英文版。
