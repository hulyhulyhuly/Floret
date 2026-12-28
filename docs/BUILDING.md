# Building Floret from source

**English** · [繁體中文](BUILDING.zh-TW.md) · [简体中文](BUILDING.zh-CN.md)

What you need, how to build and install Floret yourself, and how to work on it. How it
is put together is in [ARCHITECTURE.md](ARCHITECTURE.md).

## Prerequisites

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

## Build and run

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

## Install from source

```sh
cargo xtask install              # build Floret and install it for your account
cargo xtask uninstall            # undo that; notes and settings are kept
```

This puts Floret into the same folders as the packages do (see
[Add-ons](INSTALL.md#add-ons)). On macOS, it uses `~/Applications` if you may not write to
`/Applications`. In a terminal, `install` first asks whether to set up the two
add-ons.

| Option of `install` | Description |
| --- | --- |
| `--cli`, `--no-cli` | Set up the command line, or do not, without asking. |
| `--mcp`, `--no-mcp` | Set up the AI tools, or do not, without asking. |
| `--yes` | Ask nothing, and set up only what the other options name. |
| `--dir <DIR>` | Install somewhere else: the program folder on Windows, the folder for `Floret.app` on macOS, the prefix on Linux. `uninstall` takes it too. |

## Build the packages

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
  Such a copy looks for [updates](INSTALL.md#updates) and can replace itself with a release;
  any other copy leaves that to you.
- On Windows, they link the C runtime into the programs, so that nobody needs the
  Visual C++ Redistributable. On macOS, they make an app that runs from macOS 12 on
  and is signed ad hoc.

## Development

```sh
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

[GitHub Actions](../.github/workflows/ci.yml) runs `rustfmt`, then Clippy (with
warnings denied), the full test suite and release builds of `floret` and
`floret-cli` on Windows and Linux for every pull request that changes more than
documentation, and on macOS, too, once it is in `main`. No test needs a display, so
Linux CI runs headless without `xvfb`. How Rust is written here is in
[.claude/rules/rust-modern.md](../.claude/rules/rust-modern.md).

- [CHANGELOG.md](../CHANGELOG.md): what changed in each version.
- [RELEASING.md](RELEASING.md): how a release is made.
- [SECURITY.md](../SECURITY.md): how to report a security problem in private.

The README exists in three languages, and so do `FEATURES`, `INSTALL`, `USAGE` and `BUILDING`
in this folder. Whoever changes one of them changes the other two languages as well (`.md`,
`.zh-TW.md` and `.zh-CN.md`), with the terms that the program uses there. All other documents
are in English only.
