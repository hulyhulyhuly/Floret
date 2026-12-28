# 安装 Floret

[English](INSTALL.md) · [繁體中文](INSTALL.zh-TW.md) · **简体中文**

这里说明如何安装、更新和卸载 Floret，以及如何设置命令行和 AI 工具。

文件在[最新版本](https://github.com/hulyhulyhuly/floret/releases/latest)的 *Assets* 下方。`<version>` 代表版本号，例如 `1.1.0`。

| 你的电脑 | 文件 |
| --- | --- |
| Windows 10 1703 版及以上，64 位（x64） | `floret-<version>-windows-x64-setup.exe`（安装程序）或 `floret-<version>-windows-x64.zip`（免安装版） |
| 使用 Apple 芯片（M1 及以上）的 Mac，macOS 12 及以上 | `floret-<version>-macos-arm64.dmg` |
| 64 位 PC（x64）上的 Linux | `floret-<version>-linux-x64.tar.gz` |

没有提供 Intel 处理器 Mac 的安装包；苹果菜单的“关于本机”会显示你的 Mac 是哪一种。`.app.tar.gz` 和 `latest.json` 是 Floret 自动更新时使用的文件。其他系统请见[从源代码构建](BUILDING.zh-CN.md)。

要验证下载的文件，请和 `SHA256SUMS` 中的校验和比对，或运行 `gh attestation verify <file> --repo hulyhulyhuly/floret`。做法请见 [SECURITY.md](../SECURITY.md#checking-a-download)（英文）。

## Windows

打开安装程序，照着步骤进行。Floret 只会安装到你的账号，不需要管理员权限。笔记和设置也会放在同一个文件夹，如果不想放在 C 盘，请选择其他磁盘上的文件夹。过程中还可以选择是否创建桌面图标，以及是否加入[附加功能](#附加功能)，这些默认都不会勾选。

如果你用过 Floret 1.0，笔记还在你的用户配置文件中。安装程序会提议移过来，除非你取消，否则就会移动。

这些文件没有使用 Windows 认可的证书签名。如果出现“Windows 已保护你的电脑”，请按“更多信息”，再按“仍要运行”。在部分 Windows 11 电脑上，智能应用控制会阻止未知程序，而且没有这个按钮，也[无法为单个程序设置例外](https://support.microsoft.com/zh-cn/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003)。

不使用安装程序：把 zip 解压到一个会长期保留的新文件夹，再打开其中的 `floret.exe`。笔记和设置会放在旁边的 `data` 文件夹，而 zip 里不含这个文件夹，所以更新时也可以先退出 Floret，再把新版本直接解压覆盖旧版本。

## macOS

1. 打开磁盘映像，把 Floret 拖到“应用程序”。
2. 从“应用程序”文件夹打开 Floret。请不要跳过第一步，否则 macOS 会从临时位置运行 Floret，既无法更新，也无法在登录时启动。
3. 第一次打开时，macOS 会拒绝，因为 Apple 没有审查（“公证”）过 Floret。请按“完成”，不要把它移到废纸篓。
4. 打开“系统设置 → 隐私与安全性”，向下滚动到“安全性”，按“仍要打开”。这个按钮在你尝试打开 Floret 后，大约会保留一小时。接着确认要打开；macOS 可能会要求输入密码。

这个步骤只需要做一次。Apple 的说明在[打开来自未知开发者的 Mac App](https://support.apple.com/zh-cn/guide/mac-help/mh40616/mac)。

使用 [Homebrew](https://brew.sh) 的话，一行命令就能代替第一步：

```sh
brew install --cask hulyhulyhuly/tap/floret
```

它也会把 `floret-cli` 加入 `PATH`。如果之前用磁盘映像安装过，请先退出 Floret 并删除 `Floret.app`，笔记和设置都会留着。

## Linux

解压文件，在解压出来的 `floret` 文件夹中打开终端，运行：

```sh
./install.sh
```

Floret 会安装到你账号的 `~/.local`，不需要 root 权限，也会加入桌面环境的菜单。`./install.sh --prefix DIR` 可以安装到其他地方。

Floret 需要 glibc 2.35 及以上（用 `ldd --version` 查看你的版本）。Ubuntu 22.04、Debian 12、Fedora 36、openSUSE Leap 15.6、AlmaLinux 10 和它们之后的版本都符合；Debian 11 和 AlmaLinux 9 则不符合。另外还需要 Vulkan 或 OpenGL ES 驱动程序，桌面系统通常已经有了。

## 卸载

- **Windows，使用安装程序**：在 Windows 设置的“应用”中卸载 Floret。过程中会问你要保留笔记和设置，还是永久删除。如果保留，`data` 文件夹会留着，之后安装到同一个文件夹，Floret 就会再找到它。附加功能和“开机时自动启动”也会一并移除。
- **Windows 的 zip**：在 Floret 的设置中关闭“开机时自动启动”，并移除你在“集成”中设置的项目。然后退出 Floret，删除整个文件夹；要保留笔记和设置，就只留下 `data`。
- **macOS**：同样先在 Floret 的设置中关闭和移除，再退出 Floret，删除 `Floret.app`。笔记和设置会保留。用 Homebrew 安装的，请改为运行 `brew uninstall --cask floret`，不要直接删除。
- **Linux**：运行 `~/.local/share/doc/floret/install.sh --uninstall`。附加功能和“开机时自动启动”也会一并移除，笔记和设置会保留。改用 `--purge` 则会在询问后一并删除。

要删除保留下来的笔记和设置，请移除[数据存在哪里](USAGE.zh-CN.md#数据存在哪里)所列的文件夹。Floret 还没卸载时，也可以用 `floret-cli setup data delete`。

## 更新

Floret 会向 GitHub 询问是否有新版本：启动半分钟后一次，之后运行期间每天一次；失败时每小时再试一次。它会获取最新版本的两个小文件：安装包列表，以及这份列表的签名。请求中会包含目前的 Floret 版本，不会包含任何关于你或笔记的信息。

要关闭的话，请到“设置 → 常规 → 更新 → 自动检查”。不论是否关闭，都可以用同一处的“立即检查”。

其余由你决定：

1. 有新版本时，主窗口的状态栏会显示“有新版本”，点击后会前往设置。按“更新”就会下载。
2. Floret 会检查签名、大小和 SHA-256 校验和，并试着启动新版本，确认它能在你的电脑上运行。
3. 按“立即重新启动”后，Floret 会保存笔记、换掉旧版本，再启动新版本。如果替换失败，就会把旧文件放回去。

签名的作用请见 [SECURITY.md](../SECURITY.md#what-protects-an-update)（英文）。如果 Floret 无法自行替换，例如你没有权限写入它的文件夹，它会告诉你，并带你前往下载页面。这时请把新版本安装到旧版本上，笔记和设置都会留着。

用一般的 `cargo build` 构建的版本，或由他人打包的版本（例如 Linux 发行版），不会自动检查。“立即检查”仍会告诉你有没有新版本，但请用当初获取它的方式更新。

## 附加功能

在 Floret 以外的地方也能使用你的笔记，方式有两种。两种用的都是 `floret-cli` 这个程序，每个下载文件里都有，不需要另外下载，只要设置：

- **命令行**：在终端输入 `floret-cli`，就能读取和修改笔记。设置时会把它加入你的 `PATH`。
- **AI 工具（MCP）**：让 AI 工具搜索、读取和修改你的笔记。设置时会向该工具注册 `floret-cli mcp`。工具读取的内容会发送到它所使用的 AI 服务。

有三种设置方式：

- 在 Windows 安装程序中，或[从源代码安装](BUILDING.zh-CN.md#从源代码安装)时选择；
- 随时在“设置 → 集成”中设置；
- 运行 `floret-cli setup path add` 和 `floret-cli setup mcp add`。

后两种也可以移除（把 `add` 换成 `remove`）和查看状态（`status`）。`floret-cli` 还没加入 `PATH` 时，请用完整路径运行：

| | `floret-cli` |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Programs\Floret\floret-cli.exe`，或你选择的文件夹 |
| macOS | `/Applications/Floret.app/Contents/MacOS/floret-cli` |
| Linux | `~/.local/bin/floret-cli`；许多系统的 `PATH` 已经包含这个文件夹 |

在 macOS 和 Linux 上，Floret 不会修改 shell 的设置文件。如果缺少某一行，它会告诉你要加入什么。

Floret 能识别 **Claude Code**、**Codex CLI**、**Antigravity CLI** 和 **Gemini CLI**，会通过它们自己的命令来设置。其他支持 MCP 的工具，例如 Claude Desktop，请从设置的“其他工具”复制设置内容，或用 `floret-cli setup mcp config` 打印出来。细节请见 [AI 工具指南](AGENT_GUIDE.md)（英文），包括如何只给工具读取权限。
