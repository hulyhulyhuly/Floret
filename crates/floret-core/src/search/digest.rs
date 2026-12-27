//! What has to be read out of a note before it can be searched.

use jiff::Timestamp;
use markdown::mdast::Node;

use super::extract_tags_from_ast;
use crate::markdown::{parse, title_of};
use crate::model::Note;

/// What a search needs to know about a note. Finding that out takes nearly all the time of
/// a search, so whoever searches the same notes again and again keeps it until they change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteDigest {
    /// Of the note that was read.
    updated_at: Timestamp,
    title_override: Option<String>,
    body_len: usize,
    /// See [`Note::display_title`]; empty if there is none.
    pub title: String,
    /// See [`extract_tags`](super::extract_tags).
    pub tags: Vec<String>,
    pub(super) tasks: TaskSummary,
    /// The rest is in lower case, to be compared.
    tag_keys: Vec<String>,
    title_key: String,
    body_key: String,
}

impl NoteDigest {
    pub fn of(note: &Note) -> Self {
        let root = parse(&note.body);
        let root = root.as_ref();
        let given = note.title_override.as_deref().map_or("", str::trim);
        let title = if given.is_empty() {
            root.and_then(title_of).unwrap_or_default()
        } else {
            given.to_owned()
        };
        let tags = root.map_or_default(|root| extract_tags_from_ast(root, &note.body));
        Self {
            updated_at: note.updated_at,
            title_override: note.title_override.clone(),
            body_len: note.body.len(),
            tasks: root.map_or_default(TaskSummary::from_ast),
            tag_keys: tags.iter().map(|tag| tag.to_lowercase()).collect(),
            title_key: title.to_lowercase(),
            body_key: note.body.to_lowercase(),
            title,
            tags,
        }
    }

    /// Whether `note` still says the same as when it was read.
    pub fn is_current(&self, note: &Note) -> bool {
        self.updated_at == note.updated_at
            && self.title_override == note.title_override
            && self.body_len == note.body.len()
    }

    /// Whether `needle`, which is in lower case, is in the title or the text. It never
    /// matches across both.
    pub fn has_text(&self, needle: &str) -> bool {
        self.title_key.contains(needle) || self.body_key.contains(needle)
    }

    /// The names of the tags in lower case, by which they are the same.
    pub fn tag_keys(&self) -> &[String] {
        &self.tag_keys
    }
}

/// Which tasks a note has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct TaskSummary {
    pub has_open: bool,
    pub has_done: bool,
}

impl TaskSummary {
    fn from_ast(root: &Node) -> Self {
        fn walk(node: &Node, summary: &mut TaskSummary) {
            if summary.has_open && summary.has_done {
                return;
            }
            if let Node::ListItem(item) = node {
                match item.checked {
                    Some(false) => summary.has_open = true,
                    Some(true) => summary.has_done = true,
                    None => {}
                }
            }
            for child in node.children().into_iter().flatten() {
                walk(child, summary);
            }
        }

        let mut summary = Self::default();
        walk(root, &mut summary);
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digest_has_what_the_note_says_of_itself() {
        let mut note = Note::new("---\ntags: [Old]\n---\n# My *Title*\n\n- [ ] #Work\n");
        let digest = NoteDigest::of(&note);
        assert_eq!(digest.title, note.display_title(""));
        assert_eq!(digest.tags, note.tags());
        assert_eq!(digest.tag_keys(), ["old", "work"]);
        assert!(digest.tasks.has_open && !digest.tasks.has_done);
        for (needle, is_there) in [("title", true), ("# my", true), ("title---", false)] {
            assert_eq!(digest.has_text(needle), is_there, "{needle}");
        }
        assert!(digest.is_current(&note));

        note.title_override = Some(" Given ".into());
        assert!(!digest.is_current(&note));
        assert_eq!(NoteDigest::of(&note).title, "Given");
        note.title_override = Some(" ".into());
        assert_eq!(NoteDigest::of(&note).title, "My Title");
        assert_eq!(NoteDigest::of(&Note::new("")).title, "");
    }
}
