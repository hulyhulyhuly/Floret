# Changelog

What changed in Floret, for the people who use it. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

The section of a version is also the text of its release on GitHub.

## [Unreleased]

## [1.1.0] - 2026-12-28

Notes can be linked, laid out on boards, and put into one window as tiles. Much that got
in the way of people who are new to Floret is gone, and it stays quick with thousands of
notes. On Windows, notes and settings have a new place; see *Changed* below.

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
  tiles without dragging. `Ctrl/Cmd+Shift+L` gathers the linked ones side by side
  (Windows and macOS), and `Ctrl/Cmd+Shift+K` stacks them in one window. A tile that is
  rolled up shows how many links it has.
- Snapping tiles: a tile that you let go near another one, or near the edge of the
  screen, lines up with it (Windows and macOS).
- Undo for tiles: `Ctrl/Cmd+Z` takes back that you have moved, resized or rolled up a
  tile, put it into a window with others, or taken it out again, and that you have
  linked, gathered or stacked tiles. `Ctrl/Cmd+Y` does it again. While you edit the note,
  the keys are about its text. (On Linux, a tile gets its size back, but stays where it
  is.)
- Boards: lay notes out in the main window, with `Ctrl/Cmd+4` or the button beside the
  three views. Drag notes there from the list. Each has a card, the links between them
  are lines, and a line that you drag from the dot of a card to another one links the
  two. Frames keep cards together, and can be opened as tiles in one window. *Tidy Up*
  arranges cards by their links. Double-click a card to edit its note next to the
  board, or its lower right corner to make it as large as the note, and once more to go
  back. Such a card grows and shrinks with its text. Tasks can be ticked and links
  followed on the cards. Text, images and files that you paste or drop there become
  notes. A right click on one of several selected cards has the menu for all of them.
  A board goes to Obsidian and other programs, and comes back, as a
  [JSON Canvas](https://jsoncanvas.org) file with the notes as Markdown files.
- Sections that can be folded: `<details>` with a `<summary>`, and callouts as in Obsidian,
  such as `> [!NOTE]- Title`. A click on the heading opens and closes them in the preview,
  on tiles and on boards. The toolbar has a button that puts lines into one. If you search
  for something that is in a closed section, it opens.
- Callouts can have a title of their own, and the kinds that Obsidian has, such as
  `> [!faq] Title`.
- Tasks can be added where a note is shown: a plus appears below a list, and `Enter` goes on
  with the next one. *Tasks* in the menu of a note takes out the ones that are done, or
  unticks all of them. Both can be undone.
- Links, snapping and dragging tiles together can be switched off under *Settings →
  Desktop Tiles*, and boards under *Settings → General*.
- Every keyboard shortcut can be changed in *Settings → Shortcuts*, not only those that
  work in every program. Click the keys of a command and press others, add a second
  combination, or take one away. If something else has the keys, Floret says what, and
  asks before it takes them.
- Undo after deleting. The message that a note is in the trash has a button that brings
  it back with its category, its color, its tile and its earlier versions. Whoever
  restores it from the trash of the system gets all of that back, too.
- Several notes at once: select them in the list with `Ctrl/Cmd`, `Shift` or
  `Ctrl/Cmd+A`, to color, file, pin, export or delete them. Notes can be dragged onto a
  category.
- Several files can be imported at a time, or dropped into the window. *Export All Notes*
  writes them into folders by category, with their images. An image that is dropped into
  a text goes there.
- `Ctrl/Cmd+F` finds something in the preview as well. What you search all notes for is
  marked in the list and in the text.
- `[[` offers the notes to link to.
- *Version History* shows what is different in the note now, line by line and with the
  words marked. The whole text of a version is one click away.
- The settings have a search, which also finds a shortcut by its keys.
- *Duplicate* in the menu of a note.
- Quick notes can be discarded, with a button or with `Ctrl/Cmd+Shift+Backspace`.
- The command palette searches the whole text of the notes. It can delete the open one,
  give it a color and file it.
- The toolbar has all levels of headings.
- *Help* in the menu of the main window, and in *About*.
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
- `floret-cli note create` takes the text that is piped in, also without `--stdin`. It
  made an empty note before.
- `floret-cli tile open` and the MCP tool `open_tile` bring back all tiles of a window that
  was closed with several of them.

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
- A line break in a note is one in the preview and on tiles, too. *Settings → Editor →
  Keep Line Breaks* switches that off.
- `Enter` goes on with a list, a task or a quote, and ends it on an empty item. `Tab` and
  `Shift+Tab` move an item in and out, and walk through the cells of a table.
- In the split view, the text and the preview scroll together.
- The main window opens the way it was left: where and how large it was, the width of the
  sidebar, the view and the note.
- More room for the list of notes. Categories and tags can be folded, and leave most of
  the sidebar to the list. It has a button in the title bar, and does not get wider with
  the window.
- The title bar only has the buttons that are used most. The rest is in a menu.
- The list of notes, the categories, the tags and the toolbar can be used with the
  keyboard: each is one stop for `Tab`, and the arrow keys go on from there. `Enter` in the
  search opens the first note that was found.
- Tiles and quick notes that are opened one after the other no longer lie on top of each
  other. A quick note is called what its first line says.
- In the header of a tile, the title gets its room first. Buttons that do not fit are in a
  menu, which a right click on the title or the text opens as well. It has everything
  that can be done with a tile.
- A window that was closed with several tiles in it comes back with all of them.
- When you close the main window for the first time, Floret asks whether to go on in the
  tray. After the first tile, it offers to start with the computer.
- Floret names what is to be deleted before it asks whether it may, and asks before it
  resets a page of the settings.
- What was called *Pin to Desktop* is *Keep at Bottom*, because that is what it does. In
  the tray menu and among the global shortcuts, *New Note* is *New Quick Note*.
- A new note is gone when you leave it without having written anything.
- A click right beside the box of a task ticks it, too.
- If an update fails, Floret says in plain words why, and what to do now.
- The first note that a new user finds names the keys for a quick note.
- The menu of a note shows each color next to its name.
- In Chinese, tiles are called 便箋 (便笺) instead of 磁貼 (磁贴).
- Floret stays quick with thousands of notes. Typing and searching no longer take longer
  with each of them, and it starts sooner.
- Building Floret from source needs [rustup](https://rustup.rs), which downloads the
  nightly version of Rust that Floret is now written for.

### Fixed

- What was typed right after a new note was made could be lost, or end up in the search.
  The cursor is in the text of the note now.
- After a double click on a tile, one can type at once. It took another click before.
- The title of a note is saved together with its text, also with `Ctrl/Cmd+S`. The status
  bar said *Saved* before it was.
- Every note keeps its cursor, its place and its steps for *Undo* while another one is
  open.
- The numbers next to the tags follow the search, and a tag is shown the way it was
  written.
- With an interface scale of 150 % and more, all buttons stay in the window, and the list
  of notes keeps its room.
- Tables no longer break the longest text of a column into two lines when the UI scale
  is not 100 %.
- The heads of tables can be read in dark windows. They were dark gray on black.
- A tile on a second monitor comes back to its place after a restart. It opened in the
  middle of the main screen before, and far too big.
- Windows that open on a second monitor with another scale have the right size.
- A tile no longer gets narrower with every time that it is rolled up, once it has been
  moved to a monitor with another scale (Windows).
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

[Unreleased]: https://github.com/hulyhulyhuly/floret/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/hulyhulyhuly/floret/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/hulyhulyhuly/floret/releases/tag/v1.0.0
