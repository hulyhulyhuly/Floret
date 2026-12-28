<div align="center">

# Floret

**放在桌面上的 Markdown 便笺：轻巧、离线、原生。**

用纯 Rust 和 [GPUI](https://www.gpui.rs/) 打造。没有 WebView，没有 Electron，也没有 Tauri。

[English](README.md) · [繁體中文](README.zh-TW.md) · **简体中文**

[![CI](https://github.com/hulyhulyhuly/floret/actions/workflows/ci.yml/badge.svg)](https://github.com/hulyhulyhuly/floret/actions/workflows/ci.yml)
[![许可证：MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![平台](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-informational)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/floret-dark.zh-CN.webp">
  <img src="docs/images/floret-light.zh-CN.webp" width="875" alt="Floret 的主窗口：左边是笔记列表，右边是其中一条笔记的 Markdown 与预览。前方的桌面上还有三条笔记，以彩色便笺的样子摊开。">
</picture>

**[下载](https://github.com/hulyhulyhuly/floret/releases/latest)** ·
[功能](docs/FEATURES.zh-CN.md) ·
[使用说明](docs/USAGE.zh-CN.md) ·
[更新内容（英文）](CHANGELOG.md)

</div>

Floret 把笔记存成你电脑里的纯 Markdown 文件，再放到你需要的地方：有实时预览的主窗口、随手记的小窗口，或是一张张花笺般的桌面便笺。

## 功能

- **笔记放在桌面上**：任何笔记都能变成一张便笺，有十二种纸张颜色，也能自己调色。便笺之间可以相连、叠进同一个窗口，也会互相靠齐。
- **快速笔记**：无论正在用什么程序，按一组快捷键就能记下想法。
- **Markdown 实时预览**：支持表格、可勾选的待办事项、提示框、可折叠的段落，以及带语法高亮的代码。
- **链接与白板**：写下 `[[另一条笔记]]` 就能链接；也能把笔记排在白板上，链接会画成线。
- **很快就能找到**：有搜索、标签、分类和命令面板。
- **不怕弄丢**：自动保存、保留先前的版本，删除的笔记会先进系统的回收站或废纸篓。
- **文件永远是你的**：一条笔记就是一个 Markdown 文件。不需要账号，也不收集数据；Floret 只会为了自己的新版本而联网。
- **需要时，也能交给脚本和 AI 工具**：附带命令行工具和 MCP 服务器。

完整的说明在[功能一览](docs/FEATURES.zh-CN.md)，包括[各系统的差异](docs/FEATURES.zh-CN.md#平台支持)。

## 安装

从[最新版本](https://github.com/hulyhulyhuly/floret/releases/latest)下载适合你电脑的文件：

| 系统 | 文件 | 接着 |
| --- | --- | --- |
| **Windows** 10 或 11，x64 | `…-windows-x64-setup.exe` | 直接打开，不需要管理员权限。想要免安装版，请下载 `.zip`。 |
| **macOS** 12 及以上，Apple 芯片 | `…-macos-arm64.dmg` | 把 Floret 拖到“应用程序”，再从那里打开。使用 Homebrew：`brew install --cask hulyhulyhuly/tap/floret` |
| **Linux**，x64 | `…-linux-x64.tar.gz` | 解压后运行 `./install.sh`。 |

Microsoft 和 Apple 都没有审查过 Floret，所以第一次打开时需要你允许：Windows 请选“更多信息 → 仍要运行”，macOS 请到“系统设置 → 隐私与安全性”点按“仍要打开”。

细节都在[安装说明](docs/INSTALL.zh-CN.md)，包括校验下载的文件、[更新](docs/INSTALL.zh-CN.md#更新)、[设置 AI 工具](docs/INSTALL.zh-CN.md#附加功能)和[卸载](docs/INSTALL.zh-CN.md#卸载)。

## 使用方式

第一次打开时，Floret 会用一条笔记带你认识它。下面这些快捷键值得先记住；在 macOS 上，请把 `Ctrl` 换成 `Cmd`：

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+Alt+N` | 新建快速笔记（在任何程序中） |
| `Ctrl+Alt+H` | 显示或隐藏桌面上的笔记（在任何程序中） |
| `Ctrl+N` | 新建笔记 |
| `Ctrl+Shift+T` | 把笔记放到桌面成为便笺，或收回来 |
| `Ctrl+J` | 查找笔记或命令 |
| `Ctrl+1` / `2` / `3` / `4` | 编辑／分栏／预览／白板 |
| `Ctrl+L` | 链接到另一条笔记 |
| `Ctrl+/` | 查看并修改所有快捷键 |

更多说明：
[所有快捷键](docs/USAGE.zh-CN.md#快捷键) ·
[搜索与标签](docs/USAGE.zh-CN.md#搜索与标签) ·
[数据存在哪里](docs/USAGE.zh-CN.md#数据存在哪里) ·
[命令行](docs/USAGE.zh-CN.md#命令行与-mcp-服务器) ·
[AI 工具（英文）](docs/AGENT_GUIDE.md)

## 从源代码构建

先装好 [rustup](https://rustup.rs) 和[你的系统需要的工具](docs/BUILDING.zh-CN.md#需要的工具)，再运行：

```sh
git clone https://github.com/hulyhulyhuly/floret.git
cd floret
cargo run              # try it
cargo xtask install    # install it for your account
```

其余请见[构建说明](docs/BUILDING.zh-CN.md)。[ARCHITECTURE.md](docs/ARCHITECTURE.md) 说明 Floret 的架构，[RELEASING.md](docs/RELEASING.md) 说明如何发布新版本，[SECURITY.md](SECURITY.md) 说明如何私下报告安全问题；这三份只有英文版。

## 致谢

Floret 的便笺与桌面体验，灵感来自 [@Achilng](https://github.com/Achilng) 以 MIT 许可证发布的 **[Floral Notepaper](https://github.com/Achilng/floral-notepaper)**（花笺）。谢谢你美好的设计，才有了这个项目。Floret 是从头独立写成的程序，不含其中的代码、图像或翻译，详见 [NOTICE](NOTICE)。

*Kohaku Gems* 主题的配色与名称来自 [Kohaku-Lab](https://github.com/Kohaku-Lab) 的 [KohakuTerrarium](https://github.com/Kohaku-Lab/KohakuTerrarium)。

Floret 也建立在这些项目之上：[GPUI](https://www.gpui.rs/)、[gpui-component](https://github.com/longbridge/gpui-component)（通过 [`gpui-kit`](https://crates.io/crates/gpui-kit)）、[markdown-rs](https://github.com/wooorm/markdown-rs)、[tray-icon](https://github.com/tauri-apps/tray-icon)、[global-hotkey](https://github.com/tauri-apps/global-hotkey)、[rfd](https://github.com/PolyMeilex/rfd)、[arboard](https://github.com/1Password/arboard) 与 [Lucide](https://lucide.dev) 图标。

## 许可证

[MIT](LICENSE)，版权所有 © 2026 Huly。所用库的许可条款在 [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)，每个安装包也都附有一份。
