//! Scrolls the editor and the preview together while both are shown.
//!
//! The same line takes more room in one of them than in the other, so only one line can be
//! level in both ([`Level`]). While the user scrolls that is the one at the top, and once
//! the end comes into sight it moves down, so that both reach their ends together. While
//! the user types it is the line with the cursor, as they want to see what becomes of that.
//!
//! Whichever pane the user touched last leads, and the other one follows.

use gpui_kit::component::input::EditorState;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ListOffset, ListState,
    ParentElement as _, ScrollEvent, Styled as _, Window, canvas, div, px,
};

use super::MainWindow;
use crate::markdown_plugins::PreparedMarkdown;

/// Smaller differences are only from rounding. In pixels.
const TOLERANCE: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pane {
    Editor,
    Preview,
}

/// A place in the note that is level in both panes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Level {
    /// The line, counted from zero, and how far through it.
    line: f64,
    /// From 0 at the top of a pane to 1 at its bottom.
    height: f64,
}

/// How far a pane is scrolled. In pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Scroll {
    offset: f64,
    /// The height of all of the text.
    content: f64,
    viewport: f64,
}

impl Scroll {
    fn furthest(self) -> f64 {
        (self.content - self.viewport).max(0.)
    }

    /// How far down in the pane the line is that has to be level; see [`Level::height`].
    fn height(self) -> f64 {
        let furthest = self.furthest();
        let last_page = furthest.min(self.viewport);
        if last_page <= 0. {
            return 0.;
        }
        ((self.offset - (furthest - last_page)) / last_page).clamp(0., 1.)
    }
}

pub(super) struct SplitScroll {
    leader: Pane,
    /// The user has typed something since they touched a pane.
    follows_cursor: bool,
    level: Level,
    /// What `level` was worked out from. `None` if that has to be done again.
    seen: Option<Scroll>,
    /// Where the other pane was scrolled to for `level`.
    applied: Option<f64>,
}

impl SplitScroll {
    pub const fn new() -> Self {
        Self {
            leader: Pane::Editor,
            follows_cursor: false,
            level: Level {
                line: 0.,
                height: 0.,
            },
            seen: None,
            applied: None,
        }
    }

    /// The user is about to do something in `pane`.
    fn lead(&mut self, pane: Pane) {
        if self.leader != pane {
            self.leader = pane;
            self.seen = None;
            self.applied = None;
        }
        self.follows_cursor = false;
    }

    pub fn follow_cursor(&mut self) {
        self.lead(Pane::Editor);
        self.follows_cursor = true;
        self.seen = None;
    }

    /// Another note is shown, with the editor where it was left.
    pub fn start_over(&mut self) {
        self.lead(Pane::Editor);
        self.seen = None;
        self.applied = None;
    }
}

impl MainWindow {
    /// `child` as one of the two panes. It leads as soon as the user does something there.
    pub(super) fn render_pane(
        &self,
        pane: Pane,
        child: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        // Before the pane itself hears of it, which does not pass it on.
        let wheel = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    if phase.capture() && bounds.contains(&event.position) {
                        this.update(cx, |this, _| this.split.lead(pane)).ok();
                    }
                });
            },
        );
        div()
            .size_full()
            .relative()
            .capture_any_mouse_down(cx.listener(move |this, _, _, _| this.split.lead(pane)))
            .capture_key_down(cx.listener(move |this, _, _, _| this.split.lead(pane)))
            .child(child)
            .child(wheel.absolute().size_full())
            .into_any_element()
    }

    /// Has the other pane follow the leading one, in the frame that is about to be drawn.
    pub(super) fn sync_panes(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.level_panes(cx);
        let this = cx.entity().downgrade();
        window.defer(cx, move |_, cx| {
            this.update(cx, |this, cx| {
                // Only now it is known how much room a new text takes.
                if this.level_panes(cx) {
                    cx.notify();
                }
            })
            .ok();
        });
    }

    /// Returns whether one of them has to be drawn at another place now.
    fn level_panes(&mut self, cx: &mut Context<Self>) -> bool {
        let preview = self.preview.read(cx);
        let editor = self.editor.read(cx).state().clone();
        let Some(markdown) = preview.laid_out() else {
            return false;
        };
        let blocks = PreviewScroll {
            markdown: markdown.clone(),
            list: preview.list(cx).clone(),
        };
        let split = &mut self.split;
        let Some((lines, blocks_scroll)) = EditorScroll::of(editor.read(cx)).zip(blocks.scroll())
        else {
            return false;
        };

        let scroll = match split.leader {
            Pane::Editor => lines.scroll,
            Pane::Preview => blocks_scroll,
        };
        if split.seen != Some(scroll) {
            split.seen = Some(scroll);
            split.level = match split.leader {
                Pane::Editor if split.follows_cursor => lines.level_of_cursor(editor.read(cx)),
                Pane::Editor => lines.level(editor.read(cx)),
                Pane::Preview => blocks.level(scroll),
            };
        }
        let target = match split.leader {
            Pane::Editor => match blocks.scroll_to(split.level, blocks_scroll) {
                Some(target) => target,
                None => return false,
            },
            Pane::Preview => {
                let target = lines.offset_for(split.level, editor.read(cx));
                if (lines.scroll.offset - target).abs() >= TOLERANCE {
                    editor.update(cx, |editor, cx| editor.set_scroll_y_f64(-target, cx));
                }
                target
            }
        };
        let applied = split.applied.replace(target);
        applied.is_none_or(|applied| (applied - target).abs() >= TOLERANCE)
    }
}

/// The editor shows rows of the same height. A line that is too long takes several.
struct EditorScroll {
    scroll: Scroll,
    row_height: f64,
}

impl EditorScroll {
    /// `None` before the editor has been drawn.
    fn of(editor: &EditorState) -> Option<Self> {
        let row_height = f64::from(editor.line_height()?);
        let rows = editor.display_map().display_row_count();
        Some(Self {
            scroll: Scroll {
                offset: -editor.scroll_y_f64(),
                // Without the empty space below the text, into which one can scroll.
                content: rows as f64 * row_height,
                viewport: f64::from(editor.input_bounds().size.height),
            },
            row_height,
        })
    }

    fn level(&self, editor: &EditorState) -> Level {
        let height = self.scroll.height();
        let row = (self.scroll.offset + height * self.scroll.viewport) / self.row_height;
        let map = editor.display_map();
        let last = map.display_row_count().saturating_sub(1);
        let whole = (row.max(0.) as usize).min(last);
        let line = map.display_row_to_buffer_line(whole);
        let rows = map.buffer_line_to_display_row_range(line);
        let part = rows.map_or(0., |rows| {
            ((row - rows.start as f64) / rows.len().max(1) as f64).clamp(0., 1.)
        });
        Level {
            line: line as f64 + part,
            height,
        }
    }

    fn level_of_cursor(&self, editor: &EditorState) -> Level {
        let line = editor.cursor_position().line as usize;
        let rows = editor.display_map().buffer_line_to_display_row_range(line);
        let row = rows.map_or(0., |rows| rows.start as f64);
        let height = (row * self.row_height - self.scroll.offset) / self.scroll.viewport.max(1.);
        Level {
            line: line as f64,
            height: height.clamp(0., 1.),
        }
    }

    fn offset_for(&self, level: Level, editor: &EditorState) -> f64 {
        let map = editor.display_map();
        let row = match map.buffer_line_to_display_row_range(level.line as usize) {
            Some(rows) => rows.start as f64 + level.line.fract() * rows.len() as f64,
            // Behind the last one.
            None => map.display_row_count() as f64,
        };
        let offset = row * self.row_height - level.height * self.scroll.viewport;
        offset.clamp(0., self.scroll.furthest())
    }
}

/// The preview shows a list of blocks, each as high as it needs to be.
struct PreviewScroll {
    markdown: PreparedMarkdown,
    list: ListState,
}

impl PreviewScroll {
    /// `None` before the text has been drawn.
    fn scroll(&self) -> Option<Scroll> {
        let viewport = f64::from(self.list.viewport_bounds().size.height);
        (viewport > 0.).then(|| Scroll {
            offset: -f64::from(self.list.scroll_px_offset_for_scrollbar().y),
            content: f64::from(self.list.max_offset_for_scrollbar().y) + viewport,
            viewport,
        })
    }

    fn level(&self, scroll: Scroll) -> Level {
        let height = scroll.height();
        let top = self.list.viewport_bounds().top();
        let at = top + px((height * scroll.viewport) as f32);
        let first = self.list.logical_scroll_top().item_ix;
        let block = (first..self.markdown.block_count())
            .map_while(|ix| Some((ix, self.list.bounds_for_item(ix)?)))
            .find(|(_, bounds)| at < bounds.bottom());
        let line = match block {
            _ if scroll.offset <= 0. => 0.,
            Some((ix, bounds)) => {
                let part = (at - bounds.top()) / bounds.size.height;
                self.markdown.line_in(ix, f64::from(part.clamp(0., 1.)))
            }
            None => self.markdown.line_count() as f64,
        };
        Level { line, height }
    }

    /// Scrolls there, and returns the offset. `None` if the block has not been drawn yet.
    /// Only the height of the one at the top is known, so it has to go there first.
    fn scroll_to(&self, level: Level, before: Scroll) -> Option<f64> {
        let (block, part) = self.markdown.block_at(level.line)?;
        let place = self.list.logical_scroll_top();
        self.list.scroll_to(ListOffset {
            item_ix: block,
            offset_in_item: px(0.),
        });
        let Some(bounds) = self.list.bounds_for_item(block) else {
            self.list.scroll_to(place);
            return None;
        };
        let top = -f64::from(self.list.scroll_px_offset_for_scrollbar().y);
        let into_block = part * f64::from(bounds.size.height);
        let offset = top + into_block - level.height * before.viewport;
        let offset = offset.clamp(0., before.furthest());
        if (offset - before.offset).abs() < TOLERANCE {
            self.list.scroll_to(place);
        } else {
            self.list.scroll_by(px((offset - top) as f32));
        }
        Some(offset)
    }
}

#[cfg(test)]
mod tests {
    use floret_core::model::ViewMode;
    use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext, size};

    use super::*;
    use crate::test_app::{TestApp, resize, view};

    #[test]
    fn the_level_line_moves_down_on_the_last_page() {
        let height = |offset: f64, content: f64| {
            Scroll {
                offset,
                content,
                viewport: 100.,
            }
            .height()
        };
        // Long enough: at the top until the last page.
        assert_eq!([0., 400., 800.].map(|at| height(at, 1_000.)), [0., 0., 0.]);
        assert_eq!(
            [850., 900., 950.].map(|at| height(at, 1_000.)),
            [0.5, 1., 1.]
        );
        // Less than a page to scroll, or nothing at all.
        assert_eq!([0., 25., 50.].map(|at| height(at, 150.)), [0., 0.5, 1.]);
        assert_eq!(height(0., 80.), 0.);
    }

    /// Lines and headings, so that the preview takes more room than the editor.
    fn chapters(count: usize) -> String {
        let chapter = |n| format!("# Chapter {n}\n\nSome text of chapter {n}.\n");
        (0..count).map(chapter).collect::<Vec<_>>().join("\n")
    }

    fn open_split(app: &TestApp, cx: &mut TestAppContext) -> AnyWindowHandle {
        app.state
            .update(cx, |state, cx| state.set_view_mode(ViewMode::Split, cx));
        let window = app.open_main(cx);
        resize(window, size(px(1_100.), px(700.)), cx);
        window
    }

    /// The offsets of editor and preview, and how far each could be scrolled.
    fn offsets(window: AnyWindowHandle, cx: &mut TestAppContext) -> [(f64, f64); 2] {
        view::<MainWindow>(window, cx).read_with(cx, |main, cx| {
            let editor = EditorScroll::of(main.editor.read(cx).state().read(cx));
            let preview = main.preview.read(cx);
            let blocks = PreviewScroll {
                markdown: preview.laid_out().expect("laid out").clone(),
                list: preview.list(cx).clone(),
            };
            [
                editor.expect("drawn").scroll,
                blocks.scroll().expect("drawn"),
            ]
            .map(|scroll| (scroll.offset, scroll.furthest()))
        })
    }

    /// Scrolls one of the panes as if the user did it there.
    fn scroll(window: AnyWindowHandle, pane: Pane, offset: f64, cx: &mut TestAppContext) {
        view::<MainWindow>(window, cx).update(cx, |main, cx| {
            main.split.lead(pane);
            match pane {
                Pane::Editor => {
                    let editor = main.editor.read(cx).state().clone();
                    editor.update(cx, |editor, cx| editor.set_scroll_y_f64(-offset, cx));
                }
                Pane::Preview => {
                    let list = main.preview.read(cx).list(cx);
                    let now = -f64::from(list.scroll_px_offset_for_scrollbar().y);
                    list.scroll_by(px((offset - now) as f32));
                }
            }
            cx.notify();
        });
        cx.run_until_parked();
    }

    /// The lines at the top of editor and preview.
    fn top_lines(window: AnyWindowHandle, cx: &mut TestAppContext) -> [f64; 2] {
        view::<MainWindow>(window, cx).read_with(cx, |main, cx| {
            let editor = main.editor.read(cx).state().read(cx);
            let lines = EditorScroll::of(editor).expect("drawn");
            let preview = main.preview.read(cx);
            let top = preview.list(cx).logical_scroll_top().item_ix;
            [
                lines.level(editor).line,
                preview.laid_out().expect("laid out").line_in(top, 0.),
            ]
        })
    }

    #[gpui_kit::test]
    fn the_preview_follows_the_editor_and_the_other_way_round(cx: &mut TestAppContext) {
        let app = TestApp::start(&[&chapters(80)], cx);
        let window = open_split(&app, cx);
        for pane in [Pane::Editor, Pane::Preview] {
            scroll(window, pane, 1_500., cx);
            let [editor, preview] = top_lines(window, cx);
            assert!(editor > 20., "{editor}");
            assert!((editor - preview).abs() < 4., "{editor} {preview}");

            // Both reach their ends together.
            scroll(window, pane, 0., cx);
            assert_eq!(offsets(window, cx).map(|(offset, _)| offset), [0., 0.]);
            scroll(window, pane, 1e6, cx);
            let [editor, preview] = offsets(window, cx);
            assert!((preview.0 - preview.1).abs() < 2., "{preview:?}");
            assert!(editor.0 > editor.1 - 2., "{editor:?}");
        }
    }

    #[gpui_kit::test]
    fn what_is_typed_stays_in_sight(cx: &mut TestAppContext) {
        let text = chapters(60);
        let app = TestApp::start(&[&text], cx);
        let window = open_split(&app, cx);
        let main = view::<MainWindow>(window, cx);
        // At the end, in the middle, and at the start.
        for place in [text.len(), text.find("# Chapter 30").expect("in it"), 0] {
            cx.update_window(window, |_, window, cx| {
                main.update(cx, |main, cx| {
                    main.focus_text(window, cx);
                    let editor = main.editor.read(cx).state().clone();
                    editor.update(cx, |editor, cx| {
                        editor.set_selected_range(place..place, cx);
                    });
                });
            })
            .expect("open");
            cx.simulate_input(window, "typed ");
            cx.run_until_parked();
            main.read_with(cx, |main, cx| {
                let line = text[..place].matches('\n').count();
                let preview = main.preview.read(cx);
                let markdown = preview.laid_out().expect("laid out");
                let (block, _) = markdown.block_at(line as f64).expect("a block");
                let list = preview.list(cx);
                let bounds = list.bounds_for_item(block).expect("in sight");
                let viewport = list.viewport_bounds();
                assert!(
                    viewport.top() <= bounds.top() && bounds.bottom() <= viewport.bottom(),
                    "line {line} at {bounds:?} in {viewport:?}"
                );
            });
        }
    }
}
