//! Which notes and commands a palette lists for what is typed, the best ones first.
//!
//! The names of notes and commands are matched by any of their letters in the right order,
//! which forgives typing. What notes say is searched as in the sidebar.

use std::cmp::Reverse;
use std::collections::HashSet;

use floret_core::fuzzy::fuzzy_score;
use floret_core::model::NoteId;
use gpui_kit::SharedString;

use super::commands::{CommandEntry, PaletteCommand};

/// How much more a match counts the more it says about what is meant.
const IN_TITLE: i32 = 120;
const IN_ENGLISH_TITLE: i32 = 100;
const IN_CATEGORY: i32 = 40;
const ACROSS_BOTH: i32 = 20;

/// A note that is offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NoteEntry {
    pub id: NoteId,
    /// What it is offered for is the case already.
    pub is_checked: bool,
    pub title: SharedString,
    pub category: SharedString,
}

/// Index into the notes or the commands of a palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MatchRef {
    Note(usize),
    Command(usize),
}

/// What a row stands for, independent of where the row currently is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ItemId {
    Note(NoteId),
    Command(PaletteCommand),
}

pub(super) fn item_id(entry: MatchRef, notes: &[NoteEntry], commands: &[CommandEntry]) -> ItemId {
    match entry {
        MatchRef::Note(ix) => ItemId::Note(notes[ix].id),
        MatchRef::Command(ix) => ItemId::Command(commands[ix].command.clone()),
    }
}

/// The row to select after the list was rebuilt: the row now showing
/// `selected`, so Enter still acts on what was highlighted, or else the old
/// `index` clamped to the list.
pub(super) fn reselect(
    matches: &[MatchRef],
    notes: &[NoteEntry],
    commands: &[CommandEntry],
    selected: Option<ItemId>,
    index: usize,
) -> usize {
    selected
        .and_then(|id| {
            matches
                .iter()
                .position(|&entry| item_id(entry, notes, commands) == id)
        })
        .unwrap_or_else(|| index.min(matches.len().saturating_sub(1)))
}

/// Splits `raw` into `(commands_only, search_text)`.
/// A leading `>` switches to commands-only mode.
fn parse_query(raw: &str) -> (bool, &str) {
    let trimmed = raw.trim_start();
    if let Some(rest) = trimmed.strip_prefix('>') {
        (true, rest.trim())
    } else {
        (false, raw.trim())
    }
}

/// What the notes are searched for if `raw` is typed.
pub(super) fn note_query(raw: &str, has_commands: bool) -> &str {
    match parse_query(raw) {
        (true, _) if has_commands => "",
        _ => raw.trim(),
    }
}

/// Why something is offered, the better reasons last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reason {
    /// Its name has the letters of the query somewhere.
    Letters,
    /// The search finds the note.
    Text,
    /// Its name has the query as it is.
    Name,
}

/// How good a match is. Of those with the same reason, a higher number is better.
type Rank = (Reason, i32);

/// What is typed, trimmed and not empty.
struct Query<'a> {
    text: &'a str,
    lowercase: String,
}

impl<'a> Query<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            lowercase: text.to_lowercase(),
        }
    }

    /// `bonus` tells how much more a match in this name counts than one in others.
    fn rank_name(&self, name: &str, bonus: i32) -> Option<Rank> {
        let score = fuzzy_score(self.text, name)?;
        let has_it = name.to_lowercase().contains(&self.lowercase);
        let reason = if has_it {
            Reason::Name
        } else {
            Reason::Letters
        };
        Some((reason, score.saturating_add(bonus)))
    }

    /// `is_found` tells whether the search finds the note.
    fn rank_note(&self, note: &NoteEntry, is_found: bool) -> Option<Rank> {
        let both = format!("{} {}", note.title, note.category);
        // What is not in both of them together is in none of them, which is quickly said.
        let by_name = self.rank_name(&both, ACROSS_BOTH).and_then(|rank| {
            let title = self.rank_name(&note.title, IN_TITLE);
            let category = self.rank_name(&note.category, IN_CATEGORY);
            title.max(category).max(Some(rank))
        });
        by_name.max(is_found.then_some((Reason::Text, 0)))
    }

    fn rank_command(&self, command: &CommandEntry) -> Option<Rank> {
        let localized = self.rank_name(&command.title, IN_TITLE);
        let english = (command.title != command.english_title)
            .then(|| self.rank_name(&command.english_title, IN_ENGLISH_TITLE));
        localized.max(english.flatten())
    }
}

/// Filters and ranks notes and commands for `raw_query`. `search` tells which notes say
/// something.
pub(super) fn filter_entries(
    raw_query: &str,
    notes: &[NoteEntry],
    commands: &[CommandEntry],
    search: impl FnOnce(&str) -> Vec<NoteId>,
) -> Vec<MatchRef> {
    let (commands_only, query) = if commands.is_empty() {
        (false, raw_query.trim())
    } else {
        parse_query(raw_query)
    };
    let notes = if commands_only { &[] } else { notes };

    if query.is_empty() {
        let notes = (0..notes.len()).map(MatchRef::Note);
        return notes
            .chain((0..commands.len()).map(MatchRef::Command))
            .collect();
    }

    let found: HashSet<_> = if notes.is_empty() {
        HashSet::new()
    } else {
        search(query).into_iter().collect()
    };
    let query = Query::new(query);
    let notes = notes.iter().enumerate().filter_map(|(ix, note)| {
        let rank = query.rank_note(note, found.contains(&note.id))?;
        Some((rank, MatchRef::Note(ix)))
    });
    let commands = commands.iter().enumerate().filter_map(|(ix, command)| {
        let rank = query.rank_command(command)?;
        Some((rank, MatchRef::Command(ix)))
    });
    let mut ranked: Vec<_> = notes.chain(commands).collect();
    // Stable sort preserves note recency / command declaration order on ties.
    ranked.sort_by_key(|(rank, _)| Reverse(*rank));
    ranked.into_iter().map(|(_, entry)| entry).collect()
}

#[cfg(test)]
mod tests {
    use floret_core::config::ThemePreference;
    use floret_core::i18n::Locale;

    use super::*;
    use crate::assets::Lucide;

    fn note(title: &str, category: &str) -> NoteEntry {
        NoteEntry {
            id: NoteId::new(),
            is_checked: false,
            title: title.to_owned().into(),
            category: category.to_owned().into(),
        }
    }

    fn command(
        command: PaletteCommand,
        title: &'static str,
        english_title: &'static str,
    ) -> CommandEntry {
        let title = |locale| match locale {
            Locale::English => english_title.into(),
            _ => title.into(),
        };
        CommandEntry::new(command, Lucide::Command, Locale::TraditionalChinese, title)
    }

    /// [`filter_entries`] where no note says anything but its name.
    fn by_name(query: &str, notes: &[NoteEntry], commands: &[CommandEntry]) -> Vec<MatchRef> {
        filter_entries(query, notes, commands, |_| Vec::new())
    }

    #[test]
    fn parse_query_detects_commands_only_prefix() {
        assert_eq!(parse_query(""), (false, ""));
        assert_eq!(parse_query("  notes  "), (false, "notes"));
        assert_eq!(parse_query(">"), (true, ""));
        assert_eq!(parse_query("  >  dark  "), (true, "dark"));
        assert_eq!(parse_query(">theme"), (true, "theme"));
        assert_eq!(note_query(" >theme", true), "");
        assert_eq!(note_query(" >theme", false), ">theme");
    }

    #[test]
    fn empty_query_lists_notes_then_commands_unless_prefixed() {
        let notes = [note("First", ""), note("Second", "")];
        let commands = [
            command(PaletteCommand::NewNote, "New Note", "New Note"),
            command(PaletteCommand::OpenSettings, "Settings", "Settings"),
        ];

        assert_eq!(
            by_name("", &notes, &commands),
            [
                MatchRef::Note(0),
                MatchRef::Note(1),
                MatchRef::Command(0),
                MatchRef::Command(1),
            ]
        );
        assert_eq!(
            by_name(">", &notes, &commands),
            [MatchRef::Command(0), MatchRef::Command(1)]
        );
    }

    #[test]
    fn names_are_found_by_their_letters_and_in_english() {
        let notes = [note("Shopping List", "Home"), note("專案規劃", "工作")];
        let commands = [
            command(
                PaletteCommand::SetTheme(ThemePreference::Dark),
                "深淺模式：深色",
                "Color Mode: Dark",
            ),
            command(PaletteCommand::OpenSettings, "設定", "Settings"),
        ];
        for (query, found) in [
            ("shplst", MatchRef::Note(0)),
            ("專案", MatchRef::Note(1)),
            ("工作", MatchRef::Note(1)),
            ("設定", MatchRef::Command(1)),
            ("dark", MatchRef::Command(0)),
            ("> dark", MatchRef::Command(0)),
        ] {
            assert_eq!(by_name(query, &notes, &commands), [found], "{query}");
        }
    }

    #[test]
    fn what_a_note_says_counts_less_than_a_name() {
        let notes = [
            note("Dry ark", ""),
            note("Shopping", ""),
            note("Walls", "Darkroom"),
        ];
        let commands = [command(
            PaletteCommand::SetTheme(ThemePreference::Dark),
            "深淺模式：深色",
            "Color Mode: Dark",
        )];
        let search = |query: &str| {
            assert_eq!(query, "Dark");
            vec![notes[1].id, notes[2].id]
        };
        let found = filter_entries(" Dark", &notes, &commands, search);
        assert_eq!(
            found,
            [
                MatchRef::Note(2),
                MatchRef::Command(0),
                MatchRef::Note(1),
                // But it counts more than a name that only has the letters.
                MatchRef::Note(0),
            ]
        );

        // Only commands are looked for, so there is no need to search.
        let found = filter_entries("> dark", &notes, &commands, |_| unreachable!());
        assert_eq!(found, [MatchRef::Command(0)]);
    }

    #[test]
    fn selection_follows_the_item_across_a_catalog_refresh() {
        let notes = [note("First", ""), note("Second", "")];
        let commands = [command(PaletteCommand::TogglePin, "Pin", "Pin")];
        let selected = item_id(MatchRef::Note(1), &notes, &commands);

        // The note moved to the top, e.g. because it was just saved.
        let reordered = [notes[1].clone(), notes[0].clone()];
        let matches = by_name("", &reordered, &commands);
        assert_eq!(
            reselect(&matches, &reordered, &commands, Some(selected), 1),
            0
        );

        // A command keeps its identity when its title changes.
        let selected = item_id(MatchRef::Command(0), &notes, &commands);
        let renamed = [
            command(PaletteCommand::NewNote, "New Note", "New Note"),
            command(PaletteCommand::TogglePin, "Unpin", "Unpin"),
        ];
        let matches = by_name("", &notes, &renamed);
        assert_eq!(reselect(&matches, &notes, &renamed, Some(selected), 2), 3);

        // A vanished item leaves the old row, clamped to the list.
        let gone = Some(ItemId::Note(NoteId::new()));
        let matches = by_name("", &notes, &commands);
        assert_eq!(reselect(&matches, &notes, &commands, gone.clone(), 1), 1);
        assert_eq!(reselect(&matches, &notes, &commands, gone.clone(), 9), 2);
        assert_eq!(reselect(&[], &notes, &commands, gone, 9), 0);
    }
}
