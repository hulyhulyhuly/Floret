//! A text that is written differently at a few places, and where everything is in it.

use std::ops::Range;

/// The places that are written differently: sorted, and none of them over another one.
#[derive(Debug, Default)]
pub(super) struct Edits(Vec<Edit>);

#[derive(Debug)]
struct Edit {
    range: Range<usize>,
    text: String,
    /// Where `text` starts afterwards.
    start: usize,
}

impl Edit {
    /// Where `text` ends afterwards.
    const fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

impl Edits {
    pub fn new(mut edits: Vec<(Range<usize>, String)>) -> Self {
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        let mut all: Vec<Edit> = Vec::with_capacity(edits.len());
        for (range, text) in edits {
            let (end, end_afterwards) = all
                .last()
                .map_or((0, 0), |last| (last.range.end, last.end()));
            // Overlaps cannot happen for distinct nodes; stay safe.
            if let Some(kept) = range.start.checked_sub(end) {
                let start = end_afterwards + kept;
                all.push(Edit { range, text, start });
            }
        }
        Self(all)
    }

    pub fn apply(&self, source: &str) -> String {
        let added: usize = self.0.iter().map(|edit| edit.text.len()).sum();
        let mut out = String::with_capacity(source.len() + added);
        let mut copied = 0;
        for edit in &self.0 {
            out.push_str(&source[copied..edit.range.start]);
            out.push_str(&edit.text);
            copied = edit.range.end;
        }
        out.push_str(&source[copied..]);
        out
    }

    /// Where something is afterwards that was at `at`.
    pub fn moved(&self, at: usize) -> usize {
        let before = self.0.partition_point(|edit| edit.range.end <= at);
        match before.checked_sub(1).map(|ix| &self.0[ix]) {
            Some(edit) => edit.end() + (at - edit.range.end),
            None => at,
        }
    }

    /// Where something was that is at `at` afterwards. What is written differently was where
    /// the text starts that it stands for.
    pub fn origin(&self, at: usize) -> usize {
        let before = self.0.partition_point(|edit| edit.start <= at);
        match before.checked_sub(1).map(|ix| &self.0[ix]) {
            Some(edit) => match at.checked_sub(edit.end()) {
                Some(behind) => edit.range.end + behind,
                None => edit.range.start,
            },
            None => at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_found_in_both_directions() {
        let source = "one two three four";
        let edits = Edits::new(vec![
            // Left out, longer than before, and new.
            (14..18, String::new()),
            (4..7, "second".to_owned()),
            (0..0, "> ".to_owned()),
            // Over another one.
            (5..9, "no".to_owned()),
        ]);
        let shown = edits.apply(source);
        assert_eq!(shown, "> one second three ");
        for word in ["one", "three"] {
            let before = source.find(word).expect("there");
            let after = shown.find(word).expect("there");
            assert_eq!(edits.moved(before), after, "{word}");
            assert_eq!(edits.origin(after), before, "{word}");
        }
        // Anywhere in what is written differently.
        assert_eq!([0, 1].map(|at| edits.origin(at)), [0, 0]);
        assert_eq!([6, 8, 11].map(|at| edits.origin(at)), [4, 4, 4]);
        assert_eq!(edits.origin(shown.len()), source.len());
        assert_eq!(edits.moved(source.len()), shown.len());

        let nothing = Edits::default();
        assert_eq!(nothing.apply(source), source);
        assert_eq!((nothing.moved(5), nothing.origin(5)), (5, 5));
    }
}
