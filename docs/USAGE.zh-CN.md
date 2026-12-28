# 使用 Floret

[English](USAGE.md) · [繁體中文](USAGE.zh-TW.md) · **简体中文**

这里说明快捷键、搜索、笔记存放的位置，以及如何在终端中使用 Floret。Floret 能做什么，请见[功能一览](FEATURES.zh-CN.md)。

## 快捷键

在 Windows 和 Linux 上是 `Ctrl`，在 macOS 上是 `Cmd`。随时按 `Ctrl/Cmd+/`，就能在“设置 → 快捷键”看到全部。也可以在那里更改：点击命令的按键，再按下新的组合；用加号添加第二组，或移除其中一组。工具提示和命令面板会显示你选的按键。默认如下：

| 快捷键 | 作用 | 适用位置 |
| --- | --- | --- |
| `Ctrl/Cmd+N` | 在主窗口新建笔记 | 所有窗口 |
| `Ctrl/Cmd+Shift+N` | 新建快速笔记 | 所有窗口 |
| `Ctrl/Cmd+,` | 设置 | 所有窗口 |
| `Ctrl/Cmd+/` | 快捷键一览 | 所有窗口 |
| `F1` | 关于 | 所有窗口 |
| `Ctrl/Cmd+=`／`-`／`0` | 放大界面／缩小界面／恢复 100% | 所有窗口 |
| `Ctrl/Cmd+Q` | 退出 | 所有窗口 |
| `Ctrl/Cmd+J` | 命令面板与快速切换 | 主窗口 |
| `Ctrl/Cmd+1`／`2`／`3` | 编辑／分栏／预览 | 主窗口 |
| `Ctrl/Cmd+F` | 搜索笔记（焦点在正文或预览时，则在这条笔记中寻找） | 主窗口 |
| `Ctrl/Cmd+F` | 搜索设置 | 设置 |
| `Alt+Up`／`Alt+Down` | 侧边栏的上一条／下一条笔记 | 主窗口 |
| `Up`／`Down`，加上 `Shift` 或按 `Ctrl/Cmd+A` 可选中 | 在笔记之间移动 | 笔记列表 |
| `Enter`／`Delete` | 前往正文／删除选中的笔记 | 笔记列表 |
| `F2` | 前往笔记标题 | 主窗口 |
| `Ctrl/Cmd+\` | 显示／隐藏侧边栏 | 主窗口 |
| `Ctrl/Cmd+P` | 置顶／取消置顶 | 主窗口 |
| `Ctrl/Cmd+Shift+T` | 把笔记开成桌面便笺，或关闭便笺 | 主窗口 |
| `Ctrl/Cmd+Shift+C` | 复制 Markdown | 主窗口、便笺、快速笔记 |
| `Ctrl/Cmd+L` | 链接到笔记，或取消链接 | 主窗口、便笺 |
| `Ctrl/Cmd`+点击 | 在另一种窗口中打开链接的笔记 | 主窗口、便笺 |
| `Ctrl/Cmd+Alt+1`–`9`、`0` | 更改纸张颜色（色板的前十种） | 主窗口、便笺、快速笔记 |
| `Ctrl/Cmd+O`／`Ctrl/Cmd+E` | 导入／导出 Markdown | 主窗口 |
| `Ctrl/Cmd+Shift+Backspace` | 把笔记移到回收站或废纸篓 | 主窗口、便笺 |
| `Ctrl/Cmd+W` | 关闭窗口 | 主窗口、便笺、快速笔记 |
| `Enter`／`E` | 直接编辑便笺（查看时） | 桌面便笺 |
| `Ctrl/Cmd+E` | 开始／结束直接编辑 | 桌面便笺 |
| `Esc` | 完成编辑 | 桌面便笺 |
| `Ctrl/Cmd+Enter` | 在主窗口中打开 | 桌面便笺 |
| `Ctrl/Cmd+Shift+S` | 收起／展开便笺 | 桌面便笺 |
| `Ctrl/Cmd+Z`／`Ctrl/Cmd+Y` | 撤销／重做移动、缩放和链接（查看时） | 桌面便笺 |
| `Ctrl/Cmd+Shift+L` | 把相连的便笺并排收拢（查看时） | 桌面便笺 |
| `Ctrl/Cmd+Shift+K` | 把相连的便笺叠进同一个窗口（查看时） | 桌面便笺 |
| `Ctrl/Cmd+Shift+P` | 切换窗口置顶 | 桌面便笺 |
| `Ctrl/Cmd+Shift+D` | 切换窗口置底 | 桌面便笺 |
| `Ctrl/Cmd+Alt+=`／`-` | 提高／降低便笺不透明度 | 桌面便笺 |
| `Ctrl/Cmd+Shift+M` | 切换便笺是否渲染 Markdown | 桌面便笺 |
| `Ctrl/Cmd+Shift+A` | 将笔记加入此窗口 | 桌面便笺 |
| `Ctrl/Cmd+Shift+U` | 把便笺移到独立窗口 | 同一个窗口中的便笺 |
| `Ctrl/Cmd+Shift+G` | 切换上下排列／标签页 | 同一个窗口中的便笺 |
| `Ctrl+Tab`／`Ctrl+Shift+Tab` | 下一张／上一张便笺 | 同一个窗口中的便笺 |
| `Ctrl+Shift+Page Down`／`Page Up` | 把便笺往后／往前移 | 同一个窗口中的便笺 |
| `Ctrl/Cmd+Shift+W` | 关闭窗口中的所有便笺 | 同一个窗口中的便笺 |
| `Ctrl/Cmd+4` | 显示白板 | 主窗口 |
| `Tab`／`Shift+Tab` | 下一张／上一张卡片 | 白板 |
| `Enter` | 在白板旁编辑笔记，或编辑框架标题、连线文字 | 白板 |
| `Esc` | 关闭白板旁的笔记 | 主窗口 |
| `A`／`F` | 加入笔记／框起选中的卡片 | 白板 |
| `←` `→` `↑` `↓`，加上 `Shift` 移动更远 | 移动选中的项目；没有选中时移动白板 | 白板 |
| `Shift`+点击、`Shift`+拖动／`Ctrl/Cmd+A` | 选中多张卡片／全选 | 白板 |
| `Ctrl/Cmd+V` | 把复制的内容变成笔记 | 白板 |
| `Delete` | 从白板移除卡片，或移除框架、链接 | 白板 |
| `Ctrl/Cmd+Z`／`Ctrl/Cmd+Shift+Z` | 撤销／重做 | 白板 |
| `Ctrl/Cmd`+滚轮、`+`／`-`／`0`／`1` | 缩放、放大／缩小／原始大小／显示全部 | 白板 |
| `Ctrl/Cmd+Enter`／`Esc` | 保存并关闭（没有内容则丢弃） | 快速笔记 |
| `Ctrl/Cmd+Shift+T` | 把快速笔记固定为桌面便笺 | 快速笔记 |
| `Ctrl/Cmd+Shift+O` | 在主窗口中打开快速笔记 | 快速笔记 |
| `Ctrl/Cmd+Shift+Backspace` | 丢弃快速笔记 | 快速笔记 |
| `Enter`／`Tab`／`Shift+Tab` | 接续列表或引用／缩进项目／减少缩进 | 编辑器 |
| `Tab`／`Shift+Tab` | 表格的下一格／上一格 | 编辑器 |
| `Ctrl/Cmd+S` | 立即保存 | 编辑器、主窗口 |
| `Ctrl/Cmd+B`／`I`／`Shift+X` | 粗体／斜体／删除线 | 编辑器 |
| ``Ctrl+` ``／`Ctrl/Cmd+Shift+K` | 行内代码／代码块（行内代码在所有系统上都用 `Ctrl`） | 编辑器 |
| `Ctrl/Cmd+K`／`Shift+H` | 插入链接／切换标题 | 编辑器 |
| `Ctrl/Cmd+Shift+8`／`7`／`L`／`.` | 无序列表／有序列表／任务列表／引用 | 编辑器 |
| `Ctrl/Cmd+Shift+I`／`Shift+V` | 插入图片／粘贴剪贴板中的图片 | 编辑器 |

全局快捷键在 Floret 位于背景时也有效：

| 默认 | 作用 |
| --- | --- |
| `Ctrl/Cmd+Alt+N` | 新建快速笔记 |
| `Ctrl/Cmd+Alt+H` | 显示／隐藏所有笔记窗口 |
| （未设置） | 显示／隐藏主窗口 |

## 搜索与标签

侧边栏的搜索框可以输入多个条件，以空格分隔，笔记必须符合全部条件。搜索不区分大小写。`floret-cli note search`、`floret-cli note list --search`，以及 MCP 的 `search_notes` 和 `list_notes` 工具都用相同的语法。

| 条件 | 符合的笔记 |
| --- | --- |
| `牛奶 鸡蛋` | 标题、正文或分类含有每一个词，顺序不限 |
| `"买 牛奶"` | 含有完全相同的词组 |
| `-草稿`、`-"旧 计划"`、`-#标签` | 不符合 `-` 后面的条件 |
| `#rust`、`tag:rust`、`tag:"我的 标签"` | 有这个标签（完整名称） |
| `color:blue` | 是这个纸张颜色：`yellow`、`green`、`blue`、`pink`、`purple`、`gray`、`orange`、`teal`、`indigo`、`red`、`brown`、`white`，或自定义颜色的颜色代码，例如 `color:#7c3aed` |
| `is:pinned` | 已置顶 |
| `is:tile` | 已开成桌面便笺 |
| `has:todo` | 有待办事项 |
| `has:open`／`has:done` | 有未勾选／已勾选的待办事项 |
| `has:links` | 与其他笔记相连，不论方向 |
| `links:01a2b31f` | 与这个 id 的笔记相连（也可以用至少 4 位、不重复的开头） |
| `cat:工作`、`category:"我的 工作"` | 在这个分类中（完整名称） |
| `cat:""` | 没有分类 |

不在表中的 `key:value`，例如 `12:30` 或 `std::io`，会当成一般文字搜索。

找到的笔记会在列表、正文和预览中标出搜索的字词。`Enter` 会打开第一条，`Down` 会移到列表。

标签是笔记 Markdown 的一部分，不在元数据文件里：

- **写在文字中**：`#标签` 由文字、数字、`-`、`_` 和 `/` 组成，以文字或数字开头。`#` 必须在行首，或接在空格、左括号、中日韩标点，或 `) ] } ! , ;` 其中一个字符后面。代码、链接、原始 HTML、转义的 `\#`，以及 `#fff` 这类颜色代码都不算标签。
- **front matter**：YAML 顶层的 `tags:`，可以写成 `[a, b]`、`- a` 列表，或以逗号分隔的文字。

## 数据存在哪里

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| 设置 | Floret 文件夹中的 `data\config.json` | `~/Library/Application Support/floret/config.json` | `$XDG_CONFIG_HOME/floret/config.json`（`~/.config/floret`） |
| 笔记和图片 | Floret 文件夹中的 `data\` | `~/Library/Application Support/floret/` | `$XDG_DATA_HOME/floret/`（`~/.local/share/floret`） |

“设置 → 存储”和 `floret-cli setup data status` 会显示你的数据在哪里。

在 Windows 上，Floret 的文件夹就是 `floret.exe` 所在的地方：zip 解压后的文件夹；使用安装程序时，如果没有另外指定，则是 `%LOCALAPPDATA%\Programs\Floret`。所有启动这一份 Floret 的人，用的都是同一批笔记。有两种情况会改用 `%APPDATA%\floret`：

- 那里已经有设置或笔记，因为 Floret 1.0 把数据存在那里。Floret 会继续使用，直到你用“设置 → 存储 → 移到 Floret 的文件夹”、安装程序或 `floret-cli setup data move` 移动。每个文件都会先复制并比对，旧文件才会移到回收站；
- Floret 无法写入自己的文件夹，或是你用 `cargo build` 构建的版本。如果是后者，在程序旁边放一个空的 `data` 文件夹，就会改用那里。

`FLORET_HOME` 会覆盖表中的两行。也可以在“设置 → 存储”只把笔记移到任何文件夹。设置文件旁边的 `session.json` 记录 Floret 上次的状态，例如主窗口的位置。数据文件夹的内容如下：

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

笔记 id 是 UUIDv7，所以文件会按创建时间排序。设置文件和元数据文件都有 `schema_version`，供日后转换格式使用。

## 从终端启动 Floret

```text
floret [OPTIONS] [FILE]
```

| 参数／选项 | 说明 |
| --- | --- |
| `[FILE]` | 要导入并打开的 Markdown（`.md`、`.markdown`）或文本文件（`.txt`）。如果 Floret 已在运行，文件会交给运行中的那一份。 |
| `--hidden` | 启动后只留在系统托盘，不打开主窗口。“开机时自动启动”会使用它；有指定 `FILE` 时则会忽略。如果没有系统托盘，也没有恢复的便笺能让你找到 Floret，仍会打开主窗口。 |
| `--home <DIR>` | 把设置、笔记和图片放在 `DIR` 下，和 `FLORET_HOME` 相同，而且优先于该变量。 |
| `--quit` | 让运行中的 Floret 保存所有内容后退出，并等到它退出。超过 15 秒视为失败；没有运行中的 Floret 则立即成功。 |
| `-h`、`--help` | 显示说明后退出。 |
| `-V`、`--version` | 显示版本后退出。 |
| `--` | 之后的内容不再当成选项，例如 `floret -- --odd-name.md`。 |

遇到无法识别的选项或多余的参数时，会以退出代码 `2` 拒绝运行。

| 环境变量 | 说明 |
| --- | --- |
| `FLORET_HOME` | 把所有东西放在同一个文件夹：设置在 `$FLORET_HOME/config/config.json`，笔记、元数据和图片在 `$FLORET_HOME/data/`。适合在不动到真正笔记的情况下试用，或在 macOS 和 Linux 上做成便携版本。请使用绝对路径。 |
| `RUST_LOG` | 写到 stderr 的诊断记录筛选条件（默认 `info`），例如 `RUST_LOG=floret=debug`。 |

```sh
# A throwaway library inside the repository (ignored by .gitignore)
FLORET_HOME="$PWD/.floret" cargo run
```

```powershell
# PowerShell
$env:FLORET_HOME = "$PWD\.floret"; cargo run
```

## 命令行与 MCP 服务器

`floret-cli` 随 Floret 提供。[附加功能](INSTALL.zh-CN.md#附加功能)说明如何把它加入 `PATH`（`floret-cli setup path add`），以及如何连接 AI 工具（`floret-cli setup mcp add`）。它使用的笔记和 Floret 相同，不论 Floret 是否在运行；运行中的 Floret 会立刻显示每项变更。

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

- **给脚本使用**：`--json` 会以 JSON 把结果写到 stdout、错误写到 stderr；[退出代码](AGENT_GUIDE.md#6-shared-error-codes)（英文）会说明是哪一种错误。
- **来自其他程序的文字**：`note create` 会接收通过管道传入的内容，但最多只等两秒让它开始。加上 `--stdin` 则会一直等下去。
- **Id**：可以用 UUID，或至少 4 位十六进制数字、不重复的开头来指定笔记。请保存完整的 `id`，不要保存 `short_id`。
- **不会覆盖别人的修改**：加上 `--if-unmodified-since` 后，如果笔记在你读取之后被改过，命令就会拒绝修改。如果 Floret 的编辑器中有尚未保存的文字，仍以编辑器为准（见[跨进程并发](ARCHITECTURE.md#cross-process-concurrency)，英文）。
- **笔记之间的链接**：`link list` 会列出两个方向的链接，包括写在正文中的。`link add` 和 `link remove` 不会改动正文。
- **白板**：`board export <name-or-id> <folder>` 会把白板写成 JSON Canvas 文件，并附上笔记的 Markdown 文件和图片；`board import <file>` 则会从这种文件创建白板和笔记。

**[AGENT_GUIDE.md](AGENT_GUIDE.md)**（英文）说明每种 AI 工具的设置方式，并比较 CLI 与 MCP 服务器。**[SKILL.md](../skills/floret-notes/SKILL.md)**（英文）是可以直接使用的 Agent Skill。
