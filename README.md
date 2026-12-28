<div align="center">

# Floret

**Markdown sticky notes for your desktop: light, local and native.**

Built with pure Rust and [GPUI](https://www.gpui.rs/). No WebView. No Electron. No Tauri.

**English** · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md)

[![CI](https://github.com/hulyhulyhuly/floret/actions/workflows/ci.yml/badge.svg)](https://github.com/hulyhulyhuly/floret/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-informational)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/floret-dark.webp">
  <img src="docs/images/floret-light.webp" width="875" alt="The main window of Floret: a list of notes, and one of them as Markdown next to its preview. In front of it lie three other notes as colored paper tiles on the desktop.">
</picture>

**[Download](https://github.com/hulyhulyhuly/floret/releases/latest)** ·
[Features](docs/FEATURES.md) ·
[User guide](docs/USAGE.md) ·
[What's new](CHANGELOG.md)

</div>

Floret keeps your notes as plain Markdown files on your own disk and puts them where you
need them: in a workspace with a live preview, in quick-capture windows, or as floral
paper tiles on your desktop.

## Features

- **Notes on the desktop.** Any note can be a paper tile, in twelve colors or your own.
  Tiles can be linked, stacked in one window, and snapped to each other.
- **Quick notes.** One shortcut opens a small window for a thought, whatever program you
  are in.
- **Markdown with a live preview**: tables, tasks you can tick, callouts, sections that
  fold, and highlighted code.
- **Links and boards.** Write `[[Another note]]`, or lay notes out on a board, where the
  links between them are lines.
- **Everything is found quickly**, with search, tags, categories and a command palette.
- **Nothing gets lost.** Floret saves by itself, keeps earlier versions, and puts deleted
  notes into the system's trash.
- **Your files stay yours.** One Markdown file per note. No account and no telemetry: all
  that Floret goes online for is a new version of itself.
- **For scripts and AI tools, if you want**: a command line and an MCP server come with it.

[What Floret can do](docs/FEATURES.md) has all of it, with
[what differs between the systems](docs/FEATURES.md#platform-support).

## Install

Get the file for your computer from the
[latest release](https://github.com/hulyhulyhuly/floret/releases/latest):

| System | File | Then |
| --- | --- | --- |
| **Windows** 10 or 11, x64 | `…-windows-x64-setup.exe` | Open it. No administrator rights are needed. For a portable copy, take the `.zip`. |
| **macOS** 12 or newer, Apple silicon | `…-macos-arm64.dmg` | Drag Floret onto *Applications* and open it there. With Homebrew: `brew install --cask hulyhulyhuly/tap/floret` |
| **Linux**, x64 | `…-linux-x64.tar.gz` | Unpack it and run `./install.sh`. |

Neither Microsoft nor Apple has checked Floret, so the first start needs your permission:
*More info → Run anyway* on Windows, *System Settings → Privacy & Security → Open Anyway*
on macOS.

[Installing Floret](docs/INSTALL.md) has the details, also on checking a download,
[updates](docs/INSTALL.md#updates), [AI tools](docs/INSTALL.md#add-ons) and
[uninstalling](docs/INSTALL.md#uninstall).

## Usage

<!-- "Help" in the program opens this section (HELP_URL in floret-core). Keep the heading. -->

The first note in Floret shows you around. These keys are good to know; on macOS, press
`Cmd` instead of `Ctrl`:

| Keys | What they do |
| --- | --- |
| `Ctrl+Alt+N` | New quick note, from any program |
| `Ctrl+Alt+H` | Show or hide your notes on the desktop, from any program |
| `Ctrl+N` | New note |
| `Ctrl+Shift+T` | Put the note on the desktop as a tile, or take it back |
| `Ctrl+J` | Find a note or a command |
| `Ctrl+1` / `2` / `3` / `4` | Edit / split / preview / board |
| `Ctrl+L` | Link to another note |
| `Ctrl+/` | See and change all shortcuts |

More about using Floret:
[all shortcuts](docs/USAGE.md#keyboard-shortcuts) ·
[search and tags](docs/USAGE.md#search-and-tags) ·
[where your data lives](docs/USAGE.md#where-your-data-lives) ·
[command line](docs/USAGE.md#cli-and-mcp-server-floret-cli) ·
[AI tools](docs/AGENT_GUIDE.md)

## Building from source

With [rustup](https://rustup.rs) and the
[prerequisites of your system](docs/BUILDING.md#prerequisites):

```sh
git clone https://github.com/hulyhulyhuly/floret.git
cd floret
cargo run              # try it
cargo xtask install    # install it for your account
```

[Building Floret from source](docs/BUILDING.md) has the rest.
[ARCHITECTURE.md](docs/ARCHITECTURE.md) explains how Floret is put together,
[RELEASING.md](docs/RELEASING.md) how a release is made, and
[SECURITY.md](SECURITY.md) how to report a security problem in private.

## Acknowledgements

Floret's floral sticky notes and desktop tiles are inspired by
**[Floral Notepaper](https://github.com/Achilng/floral-notepaper)** (花笺) by
[@Achilng](https://github.com/Achilng), released under the MIT License. Thank you for the
lovely design and workflow that sparked this project. Floret is an independent rewrite from
the ground up and contains no code, artwork or translations from it; see [NOTICE](NOTICE).

The *Kohaku Gems* theme takes its colors and its name from
[KohakuTerrarium](https://github.com/Kohaku-Lab/KohakuTerrarium) by
[Kohaku-Lab](https://github.com/Kohaku-Lab).

Floret stands on the shoulders of [GPUI](https://www.gpui.rs/),
[gpui-component](https://github.com/longbridge/gpui-component) (through
[`gpui-kit`](https://crates.io/crates/gpui-kit)),
[markdown-rs](https://github.com/wooorm/markdown-rs),
[tray-icon](https://github.com/tauri-apps/tray-icon),
[global-hotkey](https://github.com/tauri-apps/global-hotkey),
[rfd](https://github.com/PolyMeilex/rfd),
[arboard](https://github.com/1Password/arboard) and the
[Lucide](https://lucide.dev) icons.

## License

[MIT](LICENSE), copyright © 2026 Huly. Every package contains the licenses of the libraries
in it, in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
