//! What is different between an earlier text of a note and the one it has now, line by line.

use std::ops::Range;
use std::time::{Duration, Instant};

use gpui_kit::component::{ActiveTheme as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, HighlightStyle, IntoElement as _, ParentElement as _, SharedString,
    Styled as _, StyledText, div,
};
use similar::{ChangeTag, InlineChange, TextDiff};

use crate::text::{AppText, tr_app_fmt};
use crate::theme::ui_rems;

/// How many lines around a change are shown that are the same.
const CONTEXT: usize = 2;
/// How long the user waits at most. What is found by then is right, but it can say of more
/// lines than necessary that they are different.
const PATIENCE: Duration = Duration::from_millis(100);

/// In which of the texts a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    Both,
    /// Only in the earlier one: whoever restores that has the line back.
    Back,
    /// Only in the one of now: it goes away then.
    Gone,
}

#[derive(Debug, PartialEq, Eq)]
enum Row {
    Line {
        fate: Fate,
        text: SharedString,
        /// The words that make the difference, if most of the line is the same.
        words: Vec<Range<usize>>,
    },
    /// So many lines that are the same.
    LeftOut(usize),
}

/// What it would do to a note to restore an earlier text of it.
#[derive(Debug, Default)]
pub(super) struct Changes {
    rows: Vec<Row>,
    /// How many lines would be there again.
    pub back: usize,
    /// How many would not be there any more.
    pub gone: usize,
}

impl Changes {
    /// Whether a line ends with a line break, and with which one, is no difference.
    pub fn between(now: &str, then: &str) -> Self {
        let now: Vec<_> = now.lines().collect();
        let then: Vec<_> = then.lines().collect();
        let deadline = Instant::now() + PATIENCE;
        let diff = TextDiff::configure()
            .deadline(deadline)
            .diff_slices(&now, &then);
        let mut changes = Self::default();
        let mut done = 0;
        for op in diff.grouped_ops(CONTEXT).iter().flatten() {
            let lines = op.old_range();
            changes.leave_out(&now[done..lines.start]);
            done = lines.end;
            for change in diff.iter_inline_changes_deadline(op, Some(deadline)) {
                changes.push(&change);
            }
        }
        if !changes.is_empty() {
            changes.leave_out(&now[done..]);
        }
        changes
    }

    pub const fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub const fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// Says how many lines are the same there. A single one takes no more room than that.
    fn leave_out(&mut self, lines: &[&str]) {
        match lines {
            [] => {}
            [line] => self.rows.push(Row::Line {
                fate: Fate::Both,
                text: SharedString::new(*line),
                words: Vec::new(),
            }),
            _ => self.rows.push(Row::LeftOut(lines.len())),
        }
    }

    fn push(&mut self, change: &InlineChange<str>) {
        let fate = match change.tag() {
            ChangeTag::Equal => Fate::Both,
            ChangeTag::Delete => {
                self.gone += 1;
                Fate::Gone
            }
            ChangeTag::Insert => {
                self.back += 1;
                Fate::Back
            }
        };
        let mut text = String::new();
        let mut words = Vec::new();
        for (is_different, part) in change.values() {
            let start = text.len();
            text.push_str(part);
            if *is_different {
                words.push(start..text.len());
            }
        }
        self.rows.push(Row::Line {
            fate,
            text: text.into(),
            words,
        });
    }

    pub fn render_row(&self, index: usize, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let (fate, text, words) = match self.rows.get(index) {
            Some(Row::Line { fate, text, words }) => (*fate, text, words),
            Some(Row::LeftOut(count)) => {
                return div()
                    .py_1()
                    .text_xs()
                    .text_center()
                    .text_color(theme.muted_foreground)
                    .child(tr_app_fmt(cx, AppText::SameLines, &[("count", count)]))
                    .into_any_element();
            }
            None => return div().into_any_element(),
        };
        // Not only colors tell them apart, which not everybody can see. The space keeps an
        // empty line as high as the others.
        let (sign, color) = match fate {
            Fate::Both => ("\u{a0}", None),
            Fate::Back => ("+", Some(theme.success)),
            Fate::Gone => ("−", Some(theme.danger)),
        };
        let marks = words.iter().map(|word| {
            let mark = HighlightStyle {
                background_color: color.map(|color| color.opacity(0.3)),
                ..HighlightStyle::default()
            };
            (word.clone(), mark)
        });
        h_flex()
            .w_full()
            .items_start()
            .when_some(color, |this, color| this.bg(color.opacity(0.1)))
            .child(
                div()
                    .flex_none()
                    .w(ui_rems(22.))
                    .text_center()
                    .text_color(color.unwrap_or(theme.muted_foreground))
                    .child(sign),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pr_3()
                    .child(StyledText::new(text.clone()).with_highlights(marks)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows as text: `+` and `-` in front of lines, brackets around marked words, and how
    /// many lines are left out.
    fn between(now: &str, then: &str) -> Vec<String> {
        let changes = Changes::between(now, then);
        let show = |row: &Row| match row {
            Row::LeftOut(count) => count.to_string(),
            Row::Line { fate, text, words } => {
                let mut shown = text.to_string();
                for word in words.iter().rev() {
                    shown.insert(word.end, ']');
                    shown.insert(word.start, '[');
                }
                let sign = match fate {
                    Fate::Both => ' ',
                    Fate::Back => '+',
                    Fate::Gone => '-',
                };
                format!("{sign}{shown}")
            }
        };
        changes.rows.iter().map(show).collect()
    }

    fn lines(count: usize) -> String {
        let lines: Vec<_> = (1..=count).map(|n| format!("line {n}\n")).collect();
        lines.concat()
    }

    #[test]
    fn only_the_surroundings_of_a_change_are_shown() {
        let then = lines(20);
        let now = then.replace("line 9\n", "").replace("line 20\n", "end\n");
        assert_eq!(
            between(&now, &then),
            [
                "6", " line 7", " line 8", "+line 9", " line 10", " line 11", "6", " line 18",
                " line 19", "-end", "+line 20",
            ]
        );
        let changes = Changes::between(&now, &then);
        assert_eq!((changes.back, changes.gone), (2, 1));
        // To say of one line that it is left out would take as much room as the line.
        let now = lines(8).replace("line 1\n", "").replace("line 7\n", "");
        assert_eq!(between(&now, &lines(8)).len(), 8);
    }

    #[test]
    fn the_words_that_differ_are_marked() {
        assert_eq!(
            between(
                "Buy milk and three eggs today",
                "Buy milk and two eggs today"
            ),
            [
                "-Buy milk and [three] eggs today",
                "+Buy milk and [two] eggs today"
            ]
        );
        // Chinese has no spaces between the words.
        assert_eq!(
            between("明天下午要去買票和訂位", "明天上午要去買票和訂位"),
            ["-明天[下]午要去買票和訂位", "+明天[上]午要去買票和訂位"]
        );
        // Lines with nothing in common are not compared word by word.
        assert_eq!(between("apples", "oranges"), ["-apples", "+oranges"]);
    }

    #[test]
    fn a_line_break_is_no_difference() {
        for (now, then) in [
            ("", ""),
            ("same", "same"),
            ("one\ntwo", "one\ntwo\n"),
            ("one\r\ntwo\r\n", "one\ntwo"),
        ] {
            assert!(Changes::between(now, then).is_empty(), "{now:?} {then:?}");
        }
        assert_eq!(between("one\n\ntwo", "one\ntwo"), [" one", "-", " two"]);
        assert_eq!(between("", "one\ntwo"), ["+one", "+two"]);
    }

    #[test]
    fn long_texts_do_not_take_long() {
        let text = |step: usize| {
            let lines: Vec<_> = (0..60_000)
                .map(|n| (n * step % 7_919).to_string())
                .collect();
            lines.join("\n")
        };
        let start = Instant::now();
        let changes = Changes::between(&text(3), &text(5));
        assert!(!changes.is_empty());
        assert!(start.elapsed() < PATIENCE * 20, "{:?}", start.elapsed());
    }
}
