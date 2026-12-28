# What Floret can do

**English** · [繁體中文](FEATURES.zh-TW.md) · [简体中文](FEATURES.zh-CN.md)

Everything in one place, with what differs between the systems and what Floret leaves
out on purpose. For how to use it, see [Using Floret](USAGE.md).

## Markdown workspace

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

## Desktop tiles and quick notes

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

## Local-first, plain-file storage

- **One Markdown file per note** (`notes/<uuid>.md`, body only, readable by
  any editor) plus a **JSON metadata sidecar** (`meta/<uuid>.json`: color,
  geometry, category, pin state and so on).
- **Crash-safe writes**: every file is written to a temp file in the same
  directory, `fsync`ed, then atomically renamed over the original. Reads are
  self-healing: a note whose sidecar is missing or damaged still loads.
- **Categories, pinning and search**: the sidebar filters by category and has
  a case-insensitive search with phrases, exclusions and filters (see
  [Search and tags](USAGE.md#search-and-tags)). Add a category in the sidebar or from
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
  <DIR>` and `FLORET_HOME` keep them in any other folder (see
  [Starting Floret from a terminal](USAGE.md#starting-floret-from-a-terminal)).

## Native OS integration

- **Command line and AI tools**: `floret-cli` lets scripts and AI tools work on
  the same notes. Set it up in *Settings → Integrations* (see
  [Add-ons](INSTALL.md#add-ons)).
- **Updates from inside the app**: Floret tells you about a new version, and
  installs it when you say so (see [Updates](INSTALL.md#updates)).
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
  [Extension points](ARCHITECTURE.md#extension-points).
- **No accounts, sync service or telemetry.** Floret is local-first and works
  offline. All it does on the network is to ask GitHub for a new version, which
  you can switch off, and to download one when you say so (see
  [Updates](INSTALL.md#updates)). Images on the web that a note links to are not loaded,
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
