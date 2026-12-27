# Changelog

What changed in Floret, for the people who use it. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The section of a version is also the text of its release on GitHub.

## [Unreleased]

### Added

- A second theme: *Kohaku Gems*, warm stone with seven gems for accents, in light and
  dark, with papers, code colors and fonts (Inter and JetBrains Mono) of its own.
  Choose it in *Settings → Appearance → Theme* or in the command palette. What used to
  be called *Theme* there, light or dark, is now *Color Mode*.
- Inter and JetBrains Mono come with Floret and can be chosen in every theme.
- Six more paper colors: orange, teal, indigo, red, brown and white. The first ten
  colors of the palette have number keys.
- Colors of your own. The + in every palette opens a window with sliders for hue,
  saturation and lightness, a field for the color code, and a view of the paper in
  light and dark windows. The note takes the color at once, and the color stays in the
  palette for other notes. Whatever you pick, Floret keeps the text readable.
- *Settings → Appearance → Paper Tint* makes the paper of all notes paler or stronger.
- `floret-cli`, the AI tools and the search take the new colors, too, and any other
  one by its code: `--color "#7c3aed"`, `color:#7c3aed`.
- Links between notes. Write `[[Title of a note]]` in the text of another one, or
  choose *Copy Link* in the menu of a note and paste it. A click in the preview, or in
  a tile, leads there.
- `Ctrl/Cmd+L`, *Link to a Note…* in the menu of a note and in the command palette:
  links the note to any other one without a change to its text.
- A button in the status bar shows how many notes the open one is linked with, in
  either direction, and leads to them.
- The search finds linked notes: `has:links`, and `links:<id>` for those linked with
  one note.
- Tiles that share a window, below each other or behind tabs. Right-click the title of
  a tile, or press `Ctrl/Cmd+Shift+A`, to add another note to its window. Tabs and
  headers can be dragged to another place, or out of the window to give a tile its own
  again. In a stack, each note collapses to its header. The window moves, rolls up and
  stays on top as a whole, and comes back like that after a restart.
- Dragging tiles together: hold a tile over another one for a moment and let go, and
  both share a window (Windows and macOS). The other one shows how: behind tabs in the
  middle, below each other at the top or the bottom.
- Links between tiles: drag the link icon at the bottom of a tile onto another one.
  Linked tiles light up together and open each other. A click on the icon links
  tiles without dragging, and gathers the linked ones side by side (Windows and
  macOS). A tile that is rolled up shows how many links it has.
- Snapping tiles: a tile that you let go near another one, or near the edge of the
  screen, lines up with it (Windows and macOS).
- Boards: lay notes out in the main window, with `Ctrl/Cmd+4` or the button beside the
  three views. Drag notes there from the list. Each has a card, the links between them
  are lines, and a line that you drag from the dot of a card to another one links the
  two. Frames keep cards together, and can be opened as tiles in one window. *Tidy Up*
  arranges cards by their links. Double-click a card to edit its note next to the
  board. A board goes to Obsidian and other programs, and comes back, as a
  [JSON Canvas](https://jsoncanvas.org) file with the notes as Markdown files.
- Links, snapping and dragging tiles together can be switched off under *Settings →
  Desktop Tiles*, and boards under *Settings → General*.
- Every keyboard shortcut can be changed in *Settings → Shortcuts*, not only those that
  work in every program. Click the keys of a command and press others, add a second
  combination, or take one away. If something else has the keys, Floret says what, and
  asks before it takes them.
- On Windows and Linux, text fields also know Ctrl+Insert for copying, Shift+Insert for
  pasting, and Shift+Delete for cutting.

**For scripts and AI tools**

- `floret-cli link` and the MCP tools `list_links`, `link_notes` and `unlink_notes`
  work with links between notes. They list the links in the text of notes as well.
- `floret-cli tile group`, `ungroup` and `groups`, and the MCP tools `group_tiles`,
  `ungroup_tile` and `list_tile_groups`, put tiles into one window and apart again.
- `floret-cli board list`, `board export` and `board import` take boards to JSON Canvas
  files and back.
- *Settings → Integrations* and `floret-cli setup mcp` know Antigravity CLI (`agy`), which
  has replaced Gemini CLI for most people. Gemini CLI is shown where it is installed.
- `floret-cli setup data status` says where notes and settings are, `setup data move`
  brings them into Floret's folder (Windows), and `setup data delete` deletes them.
- The Windows installer takes `/TASKS=movedata` to move notes and settings, and its
  uninstaller `/DELETEDATA` to delete them, both for use with `/SILENT`.

### Changed

- On Windows, notes and settings are now with the program, in the folder `data`. So
  everything of Floret is in the one folder that you choose when you install it, also on
  another drive. If you have used Floret 1.0, yours stay in `%APPDATA%\floret` until they
  are moved: the installer offers it, and so does *Settings → Storage → Move to Floret's
  Folder*. Every file is compared before the old ones go to the Recycle Bin.
- Uninstalling Floret on Windows asks whether to keep your notes and settings or to
  delete them for good. (If you update from inside Floret 1.0, run the new installer
  once. The uninstaller of 1.0 stays otherwise: it does not ask, and keeps them.) On
  Linux, `install.sh --purge` uninstalls Floret and deletes them.
- The menu of a note shows each color next to its name.
- The main window stays quick with hundreds of notes. Typing no longer takes longer with
  every note in the list.
- Building Floret from source needs [rustup](https://rustup.rs), which downloads the
  nightly version of Rust that Floret is now written for.

### Fixed

- Tables no longer break the longest text of a column into two lines when the UI scale
  is not 100 %.
- The heads of tables can be read in dark windows. They were dark gray on black.
- A tile on a second monitor comes back to its place after a restart. It opened in the
  middle of the main screen before, and far too big.
- Windows that open on a second monitor with another scale have the right size.
- The shortcuts of a tile still work after it was rolled up while its text had the focus.
- *Yesterday* in the list of notes means yesterday. It was also there for notes from the
  evening before that.
- Shift with a digit or a symbol can be part of a shortcut that works in every program,
  such as Ctrl+Shift+5.

## [1.0.0] - 2026-12-25

The first release. Floret keeps your notes as Markdown files on your own disk, and
shows them where you need them: in a main window, in small windows for quick
notes, or as paper tiles on the desktop. It runs on Windows, macOS and Linux.

### Added

**Writing**

- Edit, split and preview modes. The preview follows while you type.
- GitHub's Markdown: tables, task lists, alerts such as `> [!NOTE]`, and code
  blocks with colors.
- Task boxes that you can tick in the preview, and a count of finished tasks for
  each note.
- A toolbar and keyboard shortcuts for formatting, and images pasted from the
  clipboard.
- Notes are saved while you type.

**On the desktop**

- Any note can be a tile on the desktop, in one of six paper colors and as
  see-through as you like.
- Tiles roll up to their title, can be edited in place, and come back where they
  were after a restart. On Windows and macOS they can stay on top of other
  windows or lie beneath them.
- Quick notes from the tray, or with a shortcut that works in every program (on
  Linux only under X11).

**Finding things**

- Search with phrases, exclusions and filters, for example for open tasks.
- Categories, `#tags` in the text, and pinned notes at the top.
- A command palette (`Ctrl+J`, or `Cmd+J` on macOS) that jumps to any note or
  command.

**Your files**

- Every note is a plain Markdown file that other programs can read and change.
  Floret shows such changes at once.
- Earlier versions of each note, to bring back a text that was overwritten.
- Deleted notes go to the trash of your system.
- Import and export of Markdown, and a notes folder that you can move.
- No account and no telemetry.

**Around it**

- English, Traditional Chinese and Simplified Chinese; light and dark; a text and
  interface size from 75 % to 200 %; your own fonts.
- Start at login, an icon in the tray, and shortcuts that you can change.

**Installing and updating**

- An installer for Windows that needs no administrator rights, a portable version,
  a disk image for Macs with Apple silicon, and an archive with an install script for
  Linux.
- Floret looks for new versions once a day, unless you switch that off, and
  installs one when you say so. Every update is signed.
- Two add-ons that you can choose in the Windows installer or, on every system, in
  the settings: `floret-cli`, a command line for scripts, and an MCP server that
  lets AI tools such as Claude Code, Codex and Gemini work with your notes.

[Unreleased]: https://github.com/hulyhulyhuly/floret/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/hulyhulyhuly/floret/releases/tag/v1.0.0
