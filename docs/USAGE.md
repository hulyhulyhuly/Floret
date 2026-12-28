# Using Floret

**English** · [繁體中文](USAGE.zh-TW.md) · [简体中文](USAGE.zh-CN.md)

The keys, the search, where your notes are, and Floret in a terminal. For what Floret can do, see
[What Floret can do](FEATURES.md).

## Keyboard shortcuts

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

## Search and tags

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

## Starting Floret from a terminal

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

## CLI and MCP server (`floret-cli`)

`floret-cli` comes with Floret. [Add-ons](INSTALL.md#add-ons) says how to put it on your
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
  and the [exit code](AGENT_GUIDE.md#6-shared-error-codes) says what kind of
  error it was.
- **Text from other programs**: `note create` takes what is piped in, but waits no longer
  than two seconds for it to begin. With `--stdin` it waits for as long as it takes.
- **Ids**: a note is named by its UUID or by a unique prefix of at least 4 hex
  digits. Store the full `id`, not the `short_id`.
- **No lost edits**: with `--if-unmodified-since`, a command refuses to change a
  note that was edited since you read it. An editor in the app with unsaved text
  still wins over a change made elsewhere (see
  [Cross-process concurrency](ARCHITECTURE.md#cross-process-concurrency)).
- **Links between notes**: `link list` shows those in both directions, and also those
  in the text of notes. `link add` and `link remove` leave the text alone.
- **Boards**: `board export <name-or-id> <folder>` writes a board as a JSON Canvas file
  with the Markdown files and images of its notes, and `board import <file>` makes a
  board, and notes, of such a file.

**[AGENT_GUIDE.md](AGENT_GUIDE.md)** describes the setup of each AI tool
and compares the CLI with the MCP server.
**[SKILL.md](../skills/floret-notes/SKILL.md)** is a ready-to-use
Agent Skill.
