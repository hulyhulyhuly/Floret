# Installing Floret

**English** · [繁體中文](INSTALL.zh-TW.md) · [简体中文](INSTALL.zh-CN.md)

How to install, update and uninstall Floret, and how to set up the command line and AI tools.

The [latest release](https://github.com/hulyhulyhuly/floret/releases/latest) has
the files, under *Assets*. `<version>` stands for its number, such as `1.1.0`.

| Your computer | File |
| --- | --- |
| Windows 10 version 1703 or newer, 64-bit (x64) | `floret-<version>-windows-x64-setup.exe` (installer) or `floret-<version>-windows-x64.zip` (portable) |
| Mac with Apple silicon (M1 or newer), macOS 12 or newer | `floret-<version>-macos-arm64.dmg` |
| Linux on a 64-bit PC (x64) | `floret-<version>-linux-x64.tar.gz` |

There is no package for Macs with an Intel processor; *About This Mac* in the Apple
menu says which kind you have. The `.app.tar.gz` and `latest.json` files are for
Floret's own updates. For other systems, see
[Building from source](BUILDING.md).

To check a download, compare its checksum with the one in `SHA256SUMS`, or run
`gh attestation verify <file> --repo hulyhulyhuly/floret`.
[SECURITY.md](../SECURITY.md#checking-a-download) says how.

## Windows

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

## macOS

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

With [Homebrew](https://brew.sh), one command takes the place of the first step:

```sh
brew install --cask hulyhulyhuly/tap/floret
```

It also puts `floret-cli` on your `PATH`. If you have installed Floret from the disk image
before, quit it and delete `Floret.app` first; your notes and settings stay.

## Linux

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

## Uninstall

- **Windows, with the installer**: remove Floret in the Windows settings, under
  *Apps*. You are asked whether to keep your notes and settings or to delete
  them for good. If you keep them, the folder `data` stays, and Floret finds it
  again when you install it in the same folder. This also takes back the add-ons
  and *Launch at Login*.
- **The zip on Windows**: in Floret's settings, switch off *Launch at Login* and
  undo what you set up under *Integrations*. Then quit Floret and delete its
  folder, or everything in it except `data` to keep your notes and settings.
- **macOS**: do the same in Floret's settings, quit Floret and delete
  `Floret.app`. Your notes and settings are kept. If you installed it with Homebrew, run
  `brew uninstall --cask floret` instead of deleting it.
- **Linux**: run `~/.local/share/doc/floret/install.sh --uninstall`. This also
  takes back the add-ons and *Launch at Login*. Your notes and settings are kept.
  With `--purge` instead, they are deleted as well, after a question.

To delete notes and settings that were kept, remove the folders in
[Where your data lives](USAGE.md#where-your-data-lives). While Floret is still installed,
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

[SECURITY.md](../SECURITY.md#what-protects-an-update) explains what the signature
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
  [install from source](BUILDING.md#install-from-source);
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
print it with `floret-cli setup mcp config`. The [agent guide](AGENT_GUIDE.md) has
the details, also on how to give a tool read-only access.
