# 从源代码构建 Floret

[English](BUILDING.md) · [繁體中文](BUILDING.zh-TW.md) · **简体中文**

这里说明需要哪些工具、如何自行构建和安装 Floret，以及如何参与开发。Floret 的架构请见 [ARCHITECTURE.md](ARCHITECTURE.md)（英文）。

## 需要的工具

- **[rustup](https://rustup.rs)**：Floret 使用最新的 nightly 版 Rust。`rust-toolchain.toml` 指定了确切的版本，第一次在这个文件夹运行 `cargo` 时，`rustup` 会自动下载；你的默认工具链不会改变。不是由 `rustup` 安装的 `cargo`，例如 Linux 发行版的软件包，无法使用。
- **Windows**：MSVC 工具链（Visual Studio 2022 或它的 Build Tools，并安装“使用 C++ 的桌面开发”工作负载）和 Windows SDK。GPUI 会用 SDK 的 `fxc.exe` 编译 HLSL 着色器。如果构建时找不到它，请把 `GPUI_FXC_PATH` 设为它的完整路径。
- **macOS**：Xcode Command Line Tools（`xcode-select --install`）。
- **Linux**：C 工具链、`pkg-config`，以及依赖库的开发头文件。Wayland、Vulkan 和 EGL 是在运行时加载，构建时不需要它们的 `-dev` 软件包。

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

  要**运行** Floret，还需要可用的 Vulkan 驱动程序（例如 `mesa-vulkan-drivers`），或通过 EGL 的 OpenGL ES。桌面发行版通常已经内置。

## 构建与运行

```sh
git clone https://github.com/hulyhulyhuly/floret.git
cd floret

cargo run                        # debug build of the `floret` binary
cargo run -- --help              # pass arguments after `--`
cargo build --release            # optimized binary: target/release/floret(.exe)
cargo build --release -p floret-app -p floret-cli    # the same with floret-cli
cargo test --workspace           # all unit and integration tests
```

`floret-app` 是 workspace 的默认成员，所以在仓库根目录运行 `cargo run` 和 `cargo build`，就会构建 `floret`。即使是 debug 版本，GPUI 的渲染和排版 crate 也会以 `opt-level = 3` 编译，所以程序运行起来依然流畅，而你自己的 crate 仍能增量重建。

## 从源代码安装

```sh
cargo xtask install              # build Floret and install it for your account
cargo xtask uninstall            # undo that; notes and settings are kept
```

Floret 会安装到和安装包相同的文件夹（见[附加功能](INSTALL.zh-CN.md#附加功能)）。在 macOS 上，如果你无法写入 `/Applications`，就会改用 `~/Applications`。在终端中运行时，`install` 会先问你要不要设置两项附加功能。

| `install` 的选项 | 说明 |
| --- | --- |
| `--cli`、`--no-cli` | 设置或不设置命令行，不再询问。 |
| `--mcp`、`--no-mcp` | 设置或不设置 AI 工具，不再询问。 |
| `--yes` | 完全不询问，只设置其他选项所指定的项目。 |
| `--dir <DIR>` | 安装到其他地方：Windows 上是程序文件夹，macOS 上是放置 `Floret.app` 的文件夹，Linux 上是安装前缀（prefix）。`uninstall` 也接受这个选项。 |

## 创建安装包

```sh
cargo xtask package              # writes the packages to target/package
```

`--out <DIR>` 可以指定其他文件夹。Windows 安装程序需要 [Inno Setup 6](https://jrsoftware.org/isinfo.php)；没有它就只会生成 zip。

这两个命令适用于 Floret 有发布安装包的电脑：x64 的 Windows 和 Linux，以及使用 Apple 芯片的 Mac。它们和一般的 `cargo build --release` 有三点不同：

- 会同时构建 `floret` 和 `floret-cli`，并加入图标、菜单项目和许可条款。“设置 → 集成”需要这两个程序放在同一个文件夹。
- 会在编译时标记这一份属于安装包（`FLORET_SELF_UPDATE=1`）。这样的版本会检查[更新](INSTALL.zh-CN.md#更新)，也能换成新发布的版本；其他版本则由你自行更新。
- 在 Windows 上，会把 C 运行时链接进程序，用户不需要安装 Visual C++ 可再发行组件包。在 macOS 上，会生成可在 macOS 12 及以上运行的 App，并以 ad hoc 方式签名。

## 开发

```sh
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

只要 pull request 改动了文档以外的内容，[GitHub Actions](../.github/workflows/ci.yml) 就会在 Windows 和 Linux 上运行 `rustfmt`、Clippy（警告视为错误）、完整的测试，以及 `floret` 和 `floret-cli` 的 release 构建；合并到 `main` 之后，也会在 macOS 上运行。所有测试都不需要显示器，所以 Linux 的 CI 不必使用 `xvfb`。这个项目的 Rust 写法请见 [.claude/rules/rust-modern.md](../.claude/rules/rust-modern.md)（英文）。

- [CHANGELOG.md](../CHANGELOG.md)：每个版本的变更（英文）。
- [RELEASING.md](RELEASING.md)：如何发布新版本（英文）。
- [SECURITY.md](../SECURITY.md)：如何私下报告安全问题（英文）。

README 和 `docs/` 中的 `FEATURES`、`INSTALL`、`USAGE`、`BUILDING` 都有三种语言。修改其中一种语言时，请一并修改另外两种（`.zh-TW.md` 和 `.zh-CN.md`），并使用程序界面在该语言中的用词。其余文档只有英文版。
