<div align="center">

# Floret

**A lightweight, local-first native Markdown sticky-note and desktop tile application,
built with pure Rust and [GPUI](https://www.gpui.rs/).**

No WebView. No Electron. No Tauri.

[![CI](https://github.com/hulyhulyhuly/floret/actions/workflows/ci.yml/badge.svg)](https://github.com/hulyhulyhuly/floret/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-informational)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/floret-dark.png">
  <img src="docs/images/floret-light.png" width="875" alt="The main window of Floret: a list of notes, and one of them as Markdown next to its preview. In front of it lie three other notes as colored paper tiles on the desktop.">
</picture>

</div>

Floret keeps your notes as plain Markdown files on your own disk and puts them
where you need them: in a three-pane workspace, in quick-capture windows, or
as floral paper tiles on your desktop. The whole UI is rendered natively by
GPUI (Direct3D 11 on Windows, Metal on macOS, wgpu on Linux) through
[`gpui-kit`](https://crates.io/crates/gpui-kit) 1.0.0. There is no embedded
browser engine anywhere in the stack.

**[Download the latest release](https://github.com/hulyhulyhuly/floret/releases/latest)**
and see [Install](#install) for what to do with it.

## Contents

- [Features](#features)
- [Scope and non-goals](#scope-and-non-goals)
- [Platform support](#platform-support)
- [Install](#install)
- [Updates](#updates)
- [Add-ons](#add-ons)
- [Building from source](#building-from-source)
- [Usage](#usage)
- [Where your data lives](#where-your-data-lives)
- [Architecture](#architecture)
- [Development](#development)
- [Acknowledgements](#acknowledgements)
- [License](#license)

## Features

### Markdown workspace

- **Three view modes**: *Edit*, *Split* (the preview follows your typing, and both
  sides scroll together) and *Preview*, switchable with `Ctrl/Cmd+1`, `+2` and `+3`.
- **Help while typing**: `Enter` goes on with lists, tasks and quotes, `Tab` moves items
  in and walks through the cells of a table, and `[[` offers the notes to link to.
  Every note keeps its own cursor, place and steps for undo.
- **GitHub-Flavored Markdown** parsed by [markdown-rs](https://crates.io/crates/markdown):
  tables, task lists, strikethrough and autolinks. YAML/TOML front matter is
  hidden from the preview and from derived note titles. A line break in a note is
  shown as one, unless you turn off *Settings → Editor → Keep Line Breaks*.
- **Tasks without the editor**: clicking a checkbox in the preview, on a tile or on a
  board flips `[ ]` ⇄ `[x]` in the source. Only that single byte changes, so your
  indentation, list markers and `\r\n` line endings survive untouched. The plus below a
  list adds tasks to it, one after the other. *Tasks* in the menu of a note takes out
  what is done, or unticks everything.
- **Callouts**: GitHub's alerts (`> [!NOTE]`, `> [!TIP]`, `> [!IMPORTANT]`,
  `> [!WARNING]` and `> [!CAUTION]`) and those of Obsidian, such as
  `> [!faq] A title`, render as tinted boxes with an icon and a title.
- **Sections that can be folded**: `<details>` with a `<summary>`, or a callout with a
  sign behind its kind: `> [!NOTE]- Title` is closed at first, and `> [!NOTE]+ Title` is
  open. A click on the heading opens and closes it in the preview, on tiles and on
  boards, and leaves the note as it is. The toolbar has a button that puts lines into a
  section.
- **Links between notes**: write `[[Title of a note]]`, or `[[Title|other words]]`,
  or paste what *Copy Link* in the menu of a note gives you, which keeps leading there
  when the title changes. `Ctrl/Cmd+L` links a note to any other one without a change
  to its text. The status bar shows the linked notes, in both directions.
- **Boards**: lay notes out in the main window (`Ctrl/Cmd+4`). Each one has a card,
  the links between notes are lines, and a line dragged from the dot of a card to
  another one links the two. Double-click a card to edit its note, or its lower right
  corner to make it as large as the note, and it stays that way when the text changes.
  Text, images and files that you paste or drop there become notes. Frames keep cards
  together, and *Tidy Up* arranges them by their links. Boards go to Obsidian and other
  programs, and come back, as [JSON Canvas](https://jsoncanvas.org) files.
- **Command palette / quick switcher** (`Ctrl/Cmd+J`): fuzzy search over the names of
  notes and built-in commands, and the whole text of all notes. Start with `>` to list
  commands only.
- **Task progress badges**: notes with checklists show how many tasks are done,
  in the sidebar and, where there is room, in tile headers.
- **Syntax-highlighted code blocks** powered by [syntect](https://crates.io/crates/syntect).
- **Optional raw HTML rendering** (on by default, toggle in *Settings →
  Editor*).
- **Copyable rendered text**: preview text is selectable across blocks, not
  just inside one paragraph. `Ctrl/Cmd+F` finds something in it.
- **Formatting toolbar**: bold, italic, strikethrough, inline code, headings,
  bullet/ordered/task lists, blockquotes, code blocks, links, tables and sections.
  Inline and line formats toggle, so applying one again removes it.
- **Auto-save** after a configurable idle delay (150–5000 ms), plus on blur,
  on `Ctrl/Cmd+S`, when switching notes, when a window closes and on quit.
- A CJK-aware live **word count** in the status bar.

### Desktop tiles and quick notes

- **Desktop tiles**: any note can open in its own small window with a compact
  drag header. It shows the live title, the note's color, layer toggles, *open
  in main window* and *close*. In a narrow tile, the title comes first, and a menu has
  the rest. A right click opens it, too.
- **Floral stationery palette**: twelve paper colors, from Buttercup and Sage
  leaf to Poppy and Lily of the valley, each with light and dark variants. Tiles
  and quick notes show the color as a single dot: rest the pointer on it, or
  click it, to pick another one.
- **Your own colors**: the + in every palette opens a window with sliders for
  hue, saturation and lightness, and a field for the color code. Text stays
  readable on any color, in light and in dark windows, and the colors you make
  stay in the palette. *Settings → Appearance → Paper Tint* makes all papers
  paler or stronger.
- **Translucency**: tile opacity is adjustable from 40 % to 100 %.
- **Window layers**: keep a tile *always on top*, or *at the bottom*, beneath your other
  windows (Windows and macOS, see [Platform support](#platform-support)).
- **Geometry persistence**: tiles remember their position and size, and the
  tiles that were open when you quit reopen at the next launch. A new one goes where
  there is room, and never right on top of another.
- **Inline editing**: double-click a tile to edit it in place (configurable).
  Tiles show rendered Markdown with clickable tasks, or plain text if you
  prefer.
- **Roll-up**: shrink a tile to its header bar by double-clicking the title or
  pressing `Ctrl/Cmd+Shift+S`; the same again restores its height.
- **Undo for tiles, too**: `Ctrl/Cmd+Z` brings a tile back to where it was before you
  moved, resized or rolled it up, or put it into a window with others, and
  `Ctrl/Cmd+Y` does it again. That you have linked, gathered or stacked tiles can be
  taken back from each of them. Every window has a history of its own until Floret
  quits. While you edit the note, the keys are about its text. On Linux, a tile gets its
  size back, but stays where it is.
- **Several tiles in one window**, below each other or behind tabs. Hold a tile over
  another one for a moment and let go (Windows and macOS): in the middle for tabs, at
  the top or the bottom for a stack; the other tile shows what would happen. Or
  right-click the title of a tile and choose *Add a Note to This Window…*. Drag a tab
  or the header of a note to another place, or out of the window to give it its own
  again. The button with the two shapes switches between a stack and tabs. A window that
  is closed as a whole comes back as a whole.
- **Links between tiles**: drag the link icon at the bottom of a tile onto another
  one. Linked tiles light up together and open each other. `Ctrl/Cmd+Shift+L` gathers
  them side by side (Windows and macOS), and `Ctrl/Cmd+Shift+K` stacks them in one
  window. Both are in the menu of the icon, too. A rolled-up tile has a badge with the
  number of its links instead.
- **Snapping**: a tile that you let go near another one, or near the edge of the
  screen, lines up with it (Windows and macOS).
- **Quick notes**: a small capture window, opened from the tray, a global
  shortcut or `Ctrl/Cmd+Shift+N`, with the note's color and category in its
  header. It is named after its first line. One that you leave empty is gone when its
  window closes, and `Ctrl/Cmd+Shift+Backspace` discards any other.

What you do not want, you can switch off: links, snapping and dragging tiles together
under *Settings → Desktop Tiles*, boards under *Settings → General*.

### Local-first, plain-file storage

- **One Markdown file per note** (`notes/<uuid>.md`, body only, readable by
  any editor) plus a **JSON metadata sidecar** (`meta/<uuid>.json`: color,
  geometry, category, pin state and so on).
- **Crash-safe writes**: every file is written to a temp file in the same
  directory, `fsync`ed, then atomically renamed over the original. Reads are
  self-healing: a note whose sidecar is missing or damaged still loads.
- **Categories, pinning and search**: the sidebar filters by category and has
  a case-insensitive search with phrases, exclusions and filters (see
  [Search and tags](#search-and-tags)). Add a category in the sidebar or from
  the category menu of any note. Pinned notes sort first.
- **Several notes at once**: select them in the list with `Ctrl/Cmd`, `Shift` or
  `Ctrl/Cmd+A` to color, file, pin, export or delete them. Drag notes onto a category
  to file them.
- **Tags**: write `#tag` in a note or list `tags:` in its front matter. The
  sidebar lists the tags in use; click one there, or in a note, to filter by it.
- **Live reload**: edits made to the files by other programs (an editor, Git, a
  sync tool) show up in the running app.
- **Import and export**: import `.md`, `.markdown` or `.txt` files, as many as you like:
  choose them, drop them into the window, or pass one on the command line. Export any
  note as pure Markdown, or all of them into folders by category, with their images.
- **Images**: paste an image from the clipboard (`Ctrl/Cmd+Shift+V`) or drop it into the
  text, and it is stored as `images/<uuid>.<ext>` and linked with a relative path.
  *Settings → Storage* can move images that no note references any more to the OS trash.
- **Version history**: changing a note keeps the text it replaces, so an
  overwritten note can be brought back, also after an edit by a script or an AI
  agent. Open it from a note's context menu or the command palette. It marks what is
  different in the note now. The 50 newest versions of each note are kept (at most
  4 MiB); while you type, Floret keeps one every 10 minutes.
- **Deleting is recoverable**: a button brings a deleted note back at once. Later, it is
  in the OS trash or Recycle Bin, in a folder with its title. Restore that, and Floret has
  the note again, with its category, its color and its earlier versions.
- **Data folder migration**: move the whole library to another folder from
  *Settings → Storage*. Every file is copied and verified byte for byte, and
  the original is left untouched.
- **Everything in one place**: on Windows, settings and notes are in Floret's
  folder, next to the program. Install it on another drive, or unpack the zip on
  a USB stick, and nothing stays in your user profile. On every system, `--home
  <DIR>` and `FLORET_HOME` keep them in any other folder (see [Usage](#usage)).

### Native OS integration

- **Command line and AI tools**: `floret-cli` lets scripts and AI tools work on
  the same notes. Set it up in *Settings → Integrations* (see
  [Add-ons](#add-ons)).
- **Updates from inside the app**: Floret tells you about a new version, and
  installs it when you say so (see [Updates](#updates)).
- **System tray** menu: *Open Floret*, *New Quick Note*, *Show Notes*,
  *Hide Notes*, *Settings* and *Quit*. Closing the main window can hide Floret
  to the tray. It asks the first time.
- **Goes on where you were**: the main window opens where it was, as large as it was, and
  with the note and the view that it had.
- **Keyboard shortcuts of your choice.** Every one can be changed in *Settings →
  Shortcuts*: the global ones, which work in every program, and those inside
  Floret. If something else has the keys, Floret says what, and asks before it
  takes them.
- **Launch at login**: the login entry starts Floret with `--hidden`, plus
  `--home` for a portable folder. An entry you switch off in Task Manager or
  your desktop's startup tool stays off until you turn the setting off and on
  again.
- **Single instance**: launching Floret again activates the running instance
  and forwards the file to open, if any.
- **Trilingual UI**: English (`en`), 繁體中文 (`zh-TW`) and 简体中文
  (`zh-CN`). The language follows the OS by default and can be overridden in
  Settings. Every UI string is checked at compile time to exist in all three
  languages.
- **Two themes**, each light, dark or following the system: *Floret*, and
  *Kohaku Gems* with warm stone colors, gem accents, papers of its own, and the
  fonts Inter and JetBrains Mono.
- **Interface scaling (75 %–200 %)** and **custom interface / editor fonts** in
  *Settings → Appearance*, with live `Ctrl/Cmd+=`, `-` and `0` zoom shortcuts
  for high-DPI and 4K displays.

## Scope and non-goals

These are deliberate choices, not oversights:

- **No TeX math rendering yet.** Inline `$…$` shows as literal text, and a
  `$$` block on its own lines shows as a code block of its TeX source. The
  renderer has a plugin interface (`MarkdownPlugin` in `gpui-component`), so
  math can be added later as an optional feature. See
  [Extension points](docs/ARCHITECTURE.md#extension-points).
- **No accounts, sync service or telemetry.** Floret is local-first and works
  offline. All it does on the network is to ask GitHub for a new version, which
  you can switch off, and to download one when you say so (see
  [Updates](#updates)). Images on the web that a note links to are not loaded,
  and links open in your browser. An AI tool that you connect is a program of
  its own: what it reads in your notes goes to the service it uses.
- **No built-in sync.** Notes are plain files. Back them up or version them
  with the tools you already trust.

## Platform support

| Capability | Windows | macOS | Linux (X11) | Linux (Wayland) |
| --- | :---: | :---: | :---: | :---: |
| Rendering backend | Direct3D 11 | Metal | wgpu (Vulkan / GLES) | wgpu (Vulkan / GLES) |
| Main window, editor, preview | ✅ | ✅ | ✅ | ✅ |
| Desktop tiles and quick notes | ✅ | ✅ | ✅ | ✅ |
| Translucent tiles | ✅ | ✅ | ⚠️ needs a compositor | ✅ |
| Tile *always on top* | ✅ | ✅ | ❌ | ❌ |
| Tile *pinned to desktop* | ✅ | ✅ | ❌ | ❌ |
| Tiles hidden from taskbar | ✅ | ✅ ¹ | ❌ | ❌ |
| Linking tiles | ✅ | ✅ | ✅ in the menu | ✅ in the menu |
| Several tiles in one window | ✅ | ✅ | ✅ | ✅ |
| Gathering, snapping and dragging tiles together | ✅ | ✅ | ❌ | ❌ |
| Boards | ✅ | ✅ | ✅ | ✅ |
| System tray | ✅ | ✅ menu bar | ✅ SNI ² | ✅ SNI ² |
| Global shortcuts | ✅ | ✅ | ✅ | ⚠️ XWayland focus only ³ |
| Launch at login | ✅ `HKCU\…\Run` | ✅ LaunchAgent | ✅ XDG autostart | ✅ XDG autostart |
| Single instance + file forwarding | ✅ | ✅ | ✅ | ✅ |
| OS language detection | ✅ | ✅ | ✅ `LC_*` / `LANG` | ✅ `LC_*` / `LANG` |
| Native file dialogs | ✅ | ✅ | ✅ XDG portal ⁴ | ✅ XDG portal ⁴ |

1. macOS has no per-window Dock entry. Tiles leave the `` Cmd+` `` window cycle
   and the *Window* menu instead.
2. StatusNotifierItem over D-Bus (the pure-Rust `ksni` backend, no GTK). This
   needs an SNI host: KDE Plasma and most wlroots panels have one built in,
   and GNOME needs the AppIndicator extension. Without a tray, Floret keeps the
   main window reachable: a hidden start opens it (after waiting up to 15
   seconds for a panel that is still starting), and closing it quits.
3. Shortcuts use X11 key grabs. Under Wayland they only fire while an XWayland
   window has focus. A `GlobalShortcuts` portal backend is planned.
4. File dialogs go through the XDG Desktop Portal, so `xdg-desktop-portal` and
   a backend (GTK, KDE or GNOME) must be running.

On Linux, the window-layer and taskbar hints are reported as unsupported, and
the UI hides those toggles rather than offering controls that do nothing.

## Install

The [latest release](https://github.com/hulyhulyhuly/floret/releases/latest) has
the files, under *Assets*. `<version>` stands for its number, such as `1.0.0`.

| Your computer | File |
| --- | --- |
| Windows 10 version 1703 or newer, 64-bit (x64) | `floret-<version>-windows-x64-setup.exe` (installer) or `floret-<version>-windows-x64.zip` (portable) |
| Mac with Apple silicon (M1 or newer), macOS 12 or newer | `floret-<version>-macos-arm64.dmg` |
| Linux on a 64-bit PC (x64) | `floret-<version>-linux-x64.tar.gz` |

There is no package for Macs with an Intel processor; *About This Mac* in the Apple
menu says which kind you have. The `.app.tar.gz` and `latest.json` files are for
Floret's own updates. For other systems, see
[Building from source](#building-from-source).

To check a download, compare its checksum with the one in `SHA256SUMS`, or run
`gh attestation verify <file> --repo hulyhulyhuly/floret`.
[SECURITY.md](SECURITY.md#checking-a-download) says how.

### Windows

Open the installer and follow it. It installs Floret for your account only and
needs no administrator rights. Your notes and settings go into the same folder,
so choose one on another drive if you do not want them on drive C. On the way you
can also choose an icon on the desktop and the [add-ons](#add-ons). None of them
is chosen beforehand.

If you have used Floret 1.0, your notes are still in your user profile. The
installer offers to move them, and does so unless you object.

The files are not signed with a certificate that Windows knows. If Windows says
*Windows protected your PC*, choose *More info* and then *Run anyway*. On some
Windows 11 computers, Smart App Control blocks unknown programs without such a
button, and
[allows no exception for a single program](https://support.microsoft.com/en-us/windows/smart-app-control-frequently-asked-questions-285ea03d-fa88-4d56-882e-6698afdb7003).

Without the installer: unpack the zip into a new folder that you can keep, and
open `floret.exe` there. Your notes and settings go into the folder `data` next to
it, which is not in the zip. So you can also quit Floret and unpack a newer version
over the old one.

### macOS

1. Open the disk image and drag Floret onto *Applications*.
2. Open Floret from the Applications folder. Do not skip the first step: macOS
   otherwise runs Floret from a temporary place, where it can neither update
   itself nor start at login.
3. The first time, macOS refuses, because Apple has not checked (*notarized*)
   Floret. Choose *Done*, not *Move to Trash*.
4. Open *System Settings → Privacy & Security*, scroll down to *Security* and
   click *Open Anyway*. The button is there for about an hour after you tried to
   open Floret. Confirm that you want to open it; macOS may ask for your
   password.

You need to do this only once. Apple describes it in
[Open a Mac app from an unknown developer](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac).

### Linux

Unpack the archive, open a terminal in the folder `floret` that comes out of it,
and run:

```sh
./install.sh
```

This installs Floret into `~/.local` for your account, without root rights, and
adds it to the menu of your desktop. `./install.sh --prefix DIR` installs it
somewhere else.

Floret needs glibc 2.35 or newer (`ldd --version` prints yours). Ubuntu 22.04,
Debian 12, Fedora 36, openSUSE Leap 15.6, AlmaLinux 10 and their later versions
have it; Debian 11 and AlmaLinux 9 do not. It also needs a Vulkan or OpenGL ES
driver, which desktop systems usually have.

### Uninstall

- **Windows, with the installer**: remove Floret in the Windows settings, under
  *Apps*. You are asked whether to keep your notes and settings or to delete
  them for good. If you keep them, the folder `data` stays, and Floret finds it
  again when you install it in the same folder. This also takes back the add-ons
  and *Launch at Login*.
- **The zip on Windows**: in Floret's settings, switch off *Launch at Login* and
  undo what you set up under *Integrations*. Then quit Floret and delete its
  folder, or everything in it except `data` to keep your notes and settings.
- **macOS**: do the same in Floret's settings, quit Floret and delete
  `Floret.app`. Your notes and settings are kept.
- **Linux**: run `~/.local/share/doc/floret/install.sh --uninstall`. This also
  takes back the add-ons and *Launch at Login*. Your notes and settings are kept.
  With `--purge` instead, they are deleted as well, after a question.

To delete notes and settings that were kept, remove the folders in
[Where your data lives](#where-your-data-lives). While Floret is still installed,
`floret-cli setup data delete` does it, too.

## Updates

Floret asks GitHub whether there is a new version: half a minute after it starts,
and then once a day while it runs. If that fails, it tries again every hour. It
fetches two small files of the latest release: the list of its packages and the
signature of that list. The request names the version of Floret that asks, and
says nothing about you or your notes.

To switch this off, use *Settings → General → Updates → Check Automatically*.
*Check Now*, in the same place, works either way.

The rest is up to you:

1. If there is a new version, the status bar of the main window shows *New
   Version*, which leads to the settings. *Update* downloads it.
2. Floret checks the signature, the size and the SHA-256 checksum, and tries
   whether the new version starts on your computer.
3. *Restart Now* saves your notes, replaces the old version and starts the new
   one. If replacing it fails, the old files are put back.

[SECURITY.md](SECURITY.md#what-protects-an-update) explains what the signature
protects. If Floret cannot replace itself, for example because you may not write
to its folder, it says so and leads to the download page. Then install the new
version over the old one; notes and settings stay.

A copy that was built with plain `cargo build`, or packaged by somebody else, such
as a Linux distribution, never asks by itself. *Check Now* tells you about a new
version there too, but you update such a copy the way you got it.

## Add-ons

Your notes can also be used outside the app, in two ways. Both are the program
`floret-cli`, which comes with every download, so there is nothing more to
download, only something to set up:

- **Command line**: type `floret-cli` in a terminal to read and change notes.
  Setting it up puts it on your `PATH`.
- **AI tools (MCP)**: let an AI tool search, read and change your notes. Setting
  it up registers `floret-cli mcp` with the tool. What the tool reads goes to the
  AI service it uses.

There are three ways to set them up:

- in the Windows installer, or when you
  [install from source](#install-from-source);
- in *Settings → Integrations*, at any time;
- with `floret-cli setup path add` and `floret-cli setup mcp add`.

The last two can also undo it (`remove` instead of `add`) and show how things are
(`status`). As long as `floret-cli` is not on your `PATH`, start it with its full
path:

| | `floret-cli` |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Programs\Floret\floret-cli.exe`, or in the folder you chose |
| macOS | `/Applications/Floret.app/Contents/MacOS/floret-cli` |
| Linux | `~/.local/bin/floret-cli`; many systems have this folder on the `PATH` already |

On macOS and Linux, Floret never edits the files of your shell. If a line is
missing there, it shows you which one to add.

Floret knows **Claude Code**, **Codex CLI**, **Antigravity CLI** and **Gemini CLI**,
and sets them up through their own commands. For any other tool that supports MCP,
such as Claude Desktop, copy the configuration from *Other Tools* in the settings, or
print it with `floret-cli setup mcp config`. The [agent guide](docs/AGENT_GUIDE.md) has
the details, also on how to give a tool read-only access.

## Building from source

### Prerequisites

- **[rustup](https://rustup.rs)**. Floret is written for the newest nightly version of
  Rust. `rust-toolchain.toml` names the exact one, and `rustup` downloads it the first
  time you run `cargo` in this folder; your default toolchain stays as it is. A `cargo`
  that did not come from `rustup`, such as the package of a Linux distribution, does
  not work.
- **Windows**: the MSVC toolchain (Visual Studio 2022 or its Build Tools, with
  the *Desktop development with C++* workload) and a Windows SDK. GPUI compiles
  its HLSL shaders with the SDK's `fxc.exe`. If the build cannot find it, set
  `GPUI_FXC_PATH` to its full path.
- **macOS**: the Xcode Command Line Tools (`xcode-select --install`).
- **Linux**: a C toolchain, `pkg-config` and the development headers of the
  libraries the dependency graph links. Wayland, Vulkan and EGL are loaded at
  runtime, so they need no `-dev` packages to build.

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

  To *run* Floret you also need a working Vulkan driver (for example
  `mesa-vulkan-drivers`) or OpenGL ES through EGL. Desktop distributions
  usually ship these already.

### Build and run

```sh
git clone https://github.com/hulyhulyhuly/floret.git
cd floret

cargo run                        # debug build of the `floret` binary
cargo run -- --help              # pass arguments after `--`
cargo build --release            # optimized binary: target/release/floret(.exe)
cargo build --release -p floret-app -p floret-cli    # the same with floret-cli
cargo test --workspace           # all unit and integration tests
```

`floret-app` is the workspace's default member, so `cargo run` and
`cargo build` from the repository root build the `floret` binary. Even debug
builds compile GPUI's rendering and layout crates at `opt-level = 3`, so the
app stays responsive while your own crates still rebuild incrementally.

### Install from source

```sh
cargo xtask install              # build Floret and install it for your account
cargo xtask uninstall            # undo that; notes and settings are kept
```

This puts Floret into the same folders as the packages do (see
[Add-ons](#add-ons)). On macOS, it uses `~/Applications` if you may not write to
`/Applications`. In a terminal, `install` first asks whether to set up the two
add-ons.

| Option of `install` | Description |
| --- | --- |
| `--cli`, `--no-cli` | Set up the command line, or do not, without asking. |
| `--mcp`, `--no-mcp` | Set up the AI tools, or do not, without asking. |
| `--yes` | Ask nothing, and set up only what the other options name. |
| `--dir <DIR>` | Install somewhere else: the program folder on Windows, the folder for `Floret.app` on macOS, the prefix on Linux. `uninstall` takes it too. |

### Build the packages

```sh
cargo xtask package              # writes the packages to target/package
```

`--out <DIR>` chooses another folder. The Windows installer needs
[Inno Setup 6](https://jrsoftware.org/isinfo.php); without it, you get only the
zip.

Both commands work on the computers that Floret is released for: Windows and Linux
on x64, and Macs with Apple silicon. They differ from a plain `cargo build --release`
in three ways:

- They build `floret` and `floret-cli`, and add the icon, the menu entry and the
  licenses. *Settings → Integrations* needs both programs in one folder.
- They compile in that this copy belongs to a package (`FLORET_SELF_UPDATE=1`).
  Such a copy looks for [updates](#updates) and can replace itself with a release;
  any other copy leaves that to you.
- On Windows, they link the C runtime into the programs, so that nobody needs the
  Visual C++ Redistributable. On macOS, they make an app that runs from macOS 12 on
  and is signed ad hoc.

## Usage

```text
floret [OPTIONS] [FILE]
```

| Argument / option | Description |
| --- | --- |
| `[FILE]` | A Markdown (`.md`, `.markdown`) or text (`.txt`) file to import and open. If Floret is already running, the file is forwarded to the running instance. |
| `--hidden` | Start in the tray without opening the main window. Used by *Launch at login*, and ignored when `FILE` is given. If neither a tray nor a restored tile would keep Floret reachable, the main window opens anyway. |
| `--home <DIR>` | Keep config, notes and images under `DIR`, as `FLORET_HOME` does; it wins over the variable. |
| `--quit` | Make the running Floret save everything and quit, and wait until it has. Fails after 15 seconds; succeeds at once if none is running. |
| `-h`, `--help` | Print help and exit. |
| `-V`, `--version` | Print the version and exit. |
| `--` | End option parsing, for example `floret -- --odd-name.md`. |

Unknown options and extra positional arguments are rejected with exit
status `2`.

| Environment variable | Description |
| --- | --- |
| `FLORET_HOME` | Keep everything under one folder: config at `$FLORET_HOME/config/config.json`, notes, metadata and images under `$FLORET_HOME/data/`. Useful for trying Floret without touching your real library, and for a portable copy on macOS or Linux. Use an absolute path. |
| `RUST_LOG` | Log filter for the diagnostics written to stderr (default `info`), for example `RUST_LOG=floret=debug`. |

```sh
# A throwaway library inside the repository (ignored by .gitignore)
FLORET_HOME="$PWD/.floret" cargo run
```

```powershell
# PowerShell
$env:FLORET_HOME = "$PWD\.floret"; cargo run
```

### Search and tags

The sidebar search box takes space-separated clauses, and a note must match all
of them. Matching ignores case. The same syntax works in
`floret-cli note search`, `floret-cli note list --search` and the MCP
`search_notes` and `list_notes` tools.

| Clause | Matches notes that |
| --- | --- |
| `milk eggs` | contain each word in the title, body or category, in any order |
| `"buy milk"` | contain the exact phrase |
| `-draft`, `-"old plan"`, `-#tag` | do not match the clause after the `-` |
| `#rust`, `tag:rust`, `tag:"my tag"` | have this tag (whole name) |
| `color:blue` | have this paper color: `yellow`, `green`, `blue`, `pink`, `purple`, `gray`, `orange`, `teal`, `indigo`, `red`, `brown`, `white`, or the code of your own, such as `color:#7c3aed` |
| `is:pinned` | are pinned |
| `is:tile` | are open as a desktop tile |
| `has:todo` | have any task item |
| `has:open` / `has:done` | have an unchecked / a checked task item |
| `has:links` | are linked with another note, in either direction |
| `links:01a2b31f` | are linked with the note of this id (or a unique prefix of at least 4 digits) |
| `cat:work`, `category:"my work"` | are in this category (whole name) |
| `cat:""` | have no category |

A `key:value` clause that is not listed, such as `12:30` or `std::io`, is
searched as plain text.

The words are marked in the list, in the text and in the preview of the notes that were
found. `Enter` opens the first one, and `Down` leads to the list.

Tags are part of the note's Markdown, not of the metadata sidecar:

- **Inline**: `#tag` in prose, made of letters, digits, `-`, `_` and `/`,
  starting with a letter or digit. The `#` must start the line or follow a
  space, an opening bracket, CJK punctuation or one of `) ] } ! , ;`. Code, links, raw
  HTML, an escaped `\#` and hex colors such as `#fff` are not tags.
- **Front matter**: a top-level YAML `tags:` entry, as `[a, b]`, as a `- a`
  list or as comma-separated text.

### CLI and MCP server (`floret-cli`)

`floret-cli` comes with Floret. [Add-ons](#add-ons) says how to put it on your
`PATH` (`floret-cli setup path add`) and how to connect AI tools
(`floret-cli setup mcp add`). It works on the same notes as the app, whether the
app runs or not, and a running app shows every change at once.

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

- **For scripts**: `--json` prints results on stdout and errors on stderr as JSON,
  and the [exit code](docs/AGENT_GUIDE.md#6-shared-error-codes) says what kind of
  error it was.
- **Text from other programs**: `note create` takes what is piped in, but waits no longer
  than two seconds for it to begin. With `--stdin` it waits for as long as it takes.
- **Ids**: a note is named by its UUID or by a unique prefix of at least 4 hex
  digits. Store the full `id`, not the `short_id`.
- **No lost edits**: with `--if-unmodified-since`, a command refuses to change a
  note that was edited since you read it. An editor in the app with unsaved text
  still wins over a change made elsewhere (see
  [Cross-process concurrency](docs/ARCHITECTURE.md#cross-process-concurrency)).
- **Links between notes**: `link list` shows those in both directions, and also those
  in the text of notes. `link add` and `link remove` leave the text alone.
- **Boards**: `board export <name-or-id> <folder>` writes a board as a JSON Canvas file
  with the Markdown files and images of its notes, and `board import <file>` makes a
  board, and notes, of such a file.

**[docs/AGENT_GUIDE.md](docs/AGENT_GUIDE.md)** describes the setup of each AI tool
and compares the CLI with the MCP server.
**[skills/floret-notes/SKILL.md](skills/floret-notes/SKILL.md)** is a ready-to-use
Agent Skill.

### Keyboard shortcuts

`Ctrl` on Windows and Linux, `Cmd` on macOS. Press `Ctrl/Cmd+/` at any time to see
all of them in *Settings → Shortcuts*. That is also where to change them: click the
keys of a command and press others, add a second combination with the plus, or take
one away. The tooltips and the command palette show the keys that you chose. By
default they are:

| Shortcut | Action | Where |
| --- | --- | --- |
| `Ctrl/Cmd+N` | New note in the main window | Anywhere |
| `Ctrl/Cmd+Shift+N` | New quick note | Anywhere |
| `Ctrl/Cmd+,` | Settings | Anywhere |
| `Ctrl/Cmd+/` | Keyboard shortcuts reference | Anywhere |
| `F1` | About | Anywhere |
| `Ctrl/Cmd+=` / `-` / `0` | Zoom interface in / out / reset to 100 % | Anywhere |
| `Ctrl/Cmd+Q` | Quit | Anywhere |
| `Ctrl/Cmd+J` | Command palette / quick switcher | Main window |
| `Ctrl/Cmd+1` / `2` / `3` | Edit / Split / Preview | Main window |
| `Ctrl/Cmd+F` | Search notes (find in the note while its text or preview has the focus) | Main window |
| `Ctrl/Cmd+F` | Search the settings | Settings |
| `Alt+Up` / `Alt+Down` | Previous / next note in sidebar | Main window |
| `Up` / `Down`, with `Shift` or `Ctrl/Cmd+A` to select | Go through the notes | List of notes |
| `Enter` / `Delete` | Go on to the text / delete what is selected | List of notes |
| `F2` | Focus note title | Main window |
| `Ctrl/Cmd+\` | Toggle sidebar | Main window |
| `Ctrl/Cmd+P` | Pin or unpin note | Main window |
| `Ctrl/Cmd+Shift+T` | Open or close note as a desktop tile | Main window |
| `Ctrl/Cmd+Shift+C` | Copy Markdown | Main window, tile, quick note |
| `Ctrl/Cmd+L` | Link to a note, or take the link back | Main window, tile |
| `Ctrl/Cmd`+click | Follow a link to a note in the other kind of window | Main window, tile |
| `Ctrl/Cmd+Alt+1`–`9`, `0` | Change note paper color (the first ten in the palette) | Main window, tile, quick note |
| `Ctrl/Cmd+O` / `Ctrl/Cmd+E` | Import / export Markdown | Main window |
| `Ctrl/Cmd+Shift+Backspace` | Move note to the trash | Main window, tile |
| `Ctrl/Cmd+W` | Close window | Main window, tile, quick note |
| `Enter` / `E` | Edit tile in place (when viewing) | Desktop tile |
| `Ctrl/Cmd+E` | Toggle inline editing | Desktop tile |
| `Esc` | Finish inline editing | Desktop tile |
| `Ctrl/Cmd+Enter` | Open in main window | Desktop tile |
| `Ctrl/Cmd+Shift+S` | Roll tile up or down | Desktop tile |
| `Ctrl/Cmd+Z` / `Ctrl/Cmd+Y` | Undo / redo moving, resizing and linking (when viewing) | Desktop tile |
| `Ctrl/Cmd+Shift+L` | Gather linked tiles side by side (when viewing) | Desktop tile |
| `Ctrl/Cmd+Shift+K` | Stack linked tiles in one window (when viewing) | Desktop tile |
| `Ctrl/Cmd+Shift+P` | Toggle always on top | Desktop tile |
| `Ctrl/Cmd+Shift+D` | Toggle keep at bottom | Desktop tile |
| `Ctrl/Cmd+Alt+=` / `-` | Increase / decrease tile opacity | Desktop tile |
| `Ctrl/Cmd+Shift+M` | Toggle Markdown rendering on tiles | Desktop tile |
| `Ctrl/Cmd+Shift+A` | Add a note to the window | Desktop tile |
| `Ctrl/Cmd+Shift+U` | Move the tile to its own window | Tiles in one window |
| `Ctrl/Cmd+Shift+G` | Switch between stack and tabs | Tiles in one window |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tile | Tiles in one window |
| `Ctrl+Shift+Page Down` / `Page Up` | Move the tile forward / backward | Tiles in one window |
| `Ctrl/Cmd+Shift+W` | Close all tiles in the window | Tiles in one window |
| `Ctrl/Cmd+4` | Show the board | Main window |
| `Tab` / `Shift+Tab` | Next / previous card | Board |
| `Enter` | Edit the note next to the board, the title of a frame or the label of a link | Board |
| `Esc` | Close the note next to the board | Main window |
| `A` / `F` | Add notes / put a frame around the selection | Board |
| `←` `→` `↑` `↓`, with `Shift` further | Move the selection, or the board if nothing is selected | Board |
| `Shift`+click, `Shift`+drag / `Ctrl/Cmd+A` | Select several cards / everything | Board |
| `Ctrl/Cmd+V` | Make a note of what was copied | Board |
| `Delete` | Take cards off the board, remove a frame or a link | Board |
| `Ctrl/Cmd+Z` / `Ctrl/Cmd+Shift+Z` | Undo / redo | Board |
| `Ctrl/Cmd`+wheel, `+` / `-` / `0` / `1` | Zoom / larger / smaller / natural size / show everything | Board |
| `Ctrl/Cmd+Enter` / `Esc` | Save & close (discards if empty) | Quick note |
| `Ctrl/Cmd+Shift+T` | Pin quick note as a desktop tile | Quick note |
| `Ctrl/Cmd+Shift+O` | Open quick note in main window | Quick note |
| `Ctrl/Cmd+Shift+Backspace` | Discard the quick note | Quick note |
| `Enter` / `Tab` / `Shift+Tab` | Go on with a list or a quote / move an item in / out | Editor |
| `Tab` / `Shift+Tab` | Next / previous cell of a table | Editor |
| `Ctrl/Cmd+S` | Save now | Editor, main window |
| `Ctrl/Cmd+B` / `I` / `Shift+X` | Bold / italic / strikethrough | Editor |
| ``Ctrl+` `` / `Ctrl/Cmd+Shift+K` | Inline code / code block (inline code uses `Ctrl` on every OS) | Editor |
| `Ctrl/Cmd+K` / `Shift+H` | Insert link / toggle heading | Editor |
| `Ctrl/Cmd+Shift+8` / `7` / `L` / `.` | Bullet / ordered / task list / blockquote | Editor |
| `Ctrl/Cmd+Shift+I` / `Shift+V` | Insert image / paste image from clipboard | Editor |

Global shortcuts work even when Floret is in the background:

| Default | Action |
| --- | --- |
| `Ctrl/Cmd+Alt+N` | New quick note |
| `Ctrl/Cmd+Alt+H` | Show or hide all note windows |
| *(unbound)* | Show or hide the main window |

## Where your data lives

| | Windows | macOS | Linux |
| --- | --- | --- | --- |
| Settings | `data\config.json` in Floret's folder | `~/Library/Application Support/floret/config.json` | `$XDG_CONFIG_HOME/floret/config.json` (`~/.config/floret`) |
| Notes and images | `data\` in Floret's folder | `~/Library/Application Support/floret/` | `$XDG_DATA_HOME/floret/` (`~/.local/share/floret`) |

*Settings → Storage* and `floret-cli setup data status` show where yours are.

On Windows, Floret's folder is the one with `floret.exe`: the folder of the zip, or
`%LOCALAPPDATA%\Programs\Floret` if you have not told the installer another one.
Everybody who starts this copy of Floret works on the same notes. Two kinds of
copies use `%APPDATA%\floret` instead:

- one that finds settings or notes there, because Floret 1.0 kept them there. It
  goes on with them until you move them with *Settings → Storage → Move to
  Floret's Folder*, with the installer or with `floret-cli setup data move`. Every
  file is copied and compared before the old ones go to the Recycle Bin;
- one that may not write to its own folder, or that you have built with `cargo
  build`. An empty folder `data` next to the program changes the latter.

`FLORET_HOME` overrides both rows of the table. You can also move the notes alone to
any folder, in *Settings → Storage*. Next to the settings, `session.json` has what
Floret remembers of the last time, such as the place of the main window. Inside the data
folder:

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

Note ids are UUIDv7, so files sort by creation time. Both the settings file and
the sidecars carry a `schema_version` for future migrations.

## Architecture

Floret is a Cargo workspace of seven crates with strictly one-directional
dependencies:

```text
floret-app  (bin: floret)       GPUI + gpui-kit UI, app state, windows, commands
├── floret-core                 GUI-free domain model, storage, config, i18n, Markdown helpers
├── floret-platform             OS integration: tray, hotkeys, autostart, single instance, PATH, AI tools
└── floret-update               finds, checks and installs new releases

floret-cli  (bin: floret-cli)   GUI-free CLI + `floret-cli mcp` (depends on floret-core, floret-platform & floret-mcp)
floret-mcp                      GUI-free stdio MCP server for AI agents, as a library (depends on floret-core)
xtask                           `cargo xtask`: packages, and installing from source
```

`floret-core`, `floret-platform` and `floret-update` do not depend on each other,
and none of them depends on GPUI. All of their logic is unit-tested on a headless
CI runner.
See **[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)** for the dependency
diagram, crate boundaries, the on-disk write protocol, per-OS integration
mechanisms and extension points.

## Development

```sh
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

[GitHub Actions](.github/workflows/ci.yml) runs `rustfmt`, then Clippy (with
warnings denied), the full test suite and release builds of `floret` and
`floret-cli` on Windows and Linux for every pull request that changes more than
documentation, and on macOS, too, once it is in `main`. No test needs a display, so
Linux CI runs headless without `xvfb`. How Rust is written here is in
[.claude/rules/rust-modern.md](.claude/rules/rust-modern.md).

- [CHANGELOG.md](CHANGELOG.md): what changed in each version.
- [docs/RELEASING.md](docs/RELEASING.md): how a release is made.
- [SECURITY.md](SECURITY.md): how to report a security problem in private.

## Acknowledgements

Floret's floral sticky-note and desktop-tile experience is inspired by
**[Floral Notepaper](https://github.com/Achilng/floral-notepaper)** (花笺) by
[@Achilng](https://github.com/Achilng), released under the MIT License. Thank
you for the lovely design and workflow that sparked this project.

Floret is an independent, ground-up rewrite in pure Rust on GPUI, with no
WebView. It contains no source code, stylesheets, artwork or translations from
Floral Notepaper. See [NOTICE](NOTICE) for details and for third-party
attributions, such as the bundled [Lucide](https://lucide.dev) icons.

The *Kohaku Gems* theme takes its colors and its name from
[KohakuTerrarium](https://github.com/Kohaku-Lab/KohakuTerrarium) by
[Kohaku-Lab](https://github.com/Kohaku-Lab).

Floret also stands on the shoulders of [GPUI](https://www.gpui.rs/) and
[gpui-component](https://github.com/longbridge/gpui-component) (through
[`gpui-kit`](https://crates.io/crates/gpui-kit)), and of
[markdown-rs](https://github.com/wooorm/markdown-rs),
[tray-icon](https://github.com/tauri-apps/tray-icon),
[global-hotkey](https://github.com/tauri-apps/global-hotkey),
[rfd](https://github.com/PolyMeilex/rfd) and
[arboard](https://github.com/1Password/arboard).

## License

Floret is released under the [MIT License](LICENSE).
Copyright © 2026 Huly. The licenses of the libraries in it are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt), which every package contains.
