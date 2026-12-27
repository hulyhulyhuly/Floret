//! Markdown rendering for note previews.
//!
//! Three things the stock `TextView` does not do on its own:
//!
//! - **GitHub alerts** (`> [!NOTE]` …) render as tinted callouts with an
//!   icon and a localized title ([`floret_markdown_extensions`]).
//! - **What only Floret knows**, such as images in its folder, links by title and tags, is
//!   written so that `TextView` knows it too ([`prepare`]), and images load from there
//!   ([`images`]).
//! - **Task checkboxes.** `TextView` reports clicks with byte ranges in the
//!   text it shows; [`PreparedMarkdown`] maps them back to the task index
//!   that `floret_core::markdown::toggle_task_checkbox` expects. The boxes are small, so
//!   a click right beside one counts, too ([`PreparedMarkdown::with_room_for_tasks`]).

mod images;
mod prepare;

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use floret_core::links::LinkTarget;
use floret_core::storage::IMAGES_DIR_NAME;
use gpui_kit::base::TextSelection;
use gpui_kit::component::text::{
    CaretAffinity, MarkdownExtensions, TextView, TextViewState, TextViewStyle,
};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, Div, ElementId, Empty, Entity, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Point, Rems, StatefulInteractiveElement as _, StyleRefinement,
    Styled as _, Window, div, px, rems,
};

use self::images::{DecodedImages, LocalImages, image_resolver};
pub use self::prepare::MarkdownOptions;
use self::prepare::Rendered;
use crate::assets::Lucide;
use crate::text::{AppText, tr_app};
use crate::theme::quote_line;

/// Called with the index of the clicked task checkbox, in document order.
pub type TaskToggleHandler = Arc<dyn Fn(usize, &mut Window, &mut App) + Send + Sync>;

/// How far left of its text a click still belongs to a task. `TextView` draws the box there,
/// with a gap of 0.5 rem; this leaves as much on the other side of it.
const TASK_ROOM: Rems = rems(1.9375);
/// And how far above and below the line: half of the gap between two tasks.
const TASK_GAP: Pixels = px(2.);

/// What `TextView` has in pixels: the space above and below the text in the cell of a table,
/// and in a block of code. The height of a line of code is a multiple of the size of its
/// text.
const CELL_PADDING: Rems = rems(0.4375);
const CODE_PADDING: Rems = rems(0.875);
const CODE_LINE: f32 = 1.6;

/// GitHub alert kinds, rendered as block surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AlertKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AlertKind {
    const ALL: [Self; 5] = [
        Self::Note,
        Self::Tip,
        Self::Important,
        Self::Warning,
        Self::Caution,
    ];

    /// The marker name (`[!NOTE]` matches case-insensitively).
    const fn name(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Tip => "tip",
            Self::Important => "important",
            Self::Warning => "warning",
            Self::Caution => "caution",
        }
    }

    const fn title(self) -> AppText {
        match self {
            Self::Note => AppText::AlertNote,
            Self::Tip => AppText::AlertTip,
            Self::Important => AppText::AlertImportant,
            Self::Warning => AppText::AlertWarning,
            Self::Caution => AppText::AlertCaution,
        }
    }

    const fn icon(self) -> Lucide {
        match self {
            Self::Note => Lucide::Info,
            Self::Tip => Lucide::Lightbulb,
            Self::Important => Lucide::MessageSquareWarning,
            Self::Warning => Lucide::TriangleAlert,
            Self::Caution => Lucide::OctagonAlert,
        }
    }

    /// Read at render time so theme switches need no re-parse.
    fn accent(self, cx: &App) -> Hsla {
        let colors = &cx.theme().colors;
        match self {
            Self::Note => colors.info,
            Self::Tip => colors.success,
            Self::Important => colors.magenta,
            Self::Warning => colors.warning,
            Self::Caution => colors.danger,
        }
    }
}

/// Markdown extensions for note previews: optional raw HTML, front matter
/// syntax (core parses it too, so titles and task indices agree) and GitHub
/// alert callouts.
pub fn floret_markdown_extensions(raw_html: bool) -> MarkdownExtensions {
    // The revision tells the view when a cached parse is stale; the HTML
    // switch changes how the source parses.
    let revision = if raw_html { 2 } else { 1 };
    let mut extensions = MarkdownExtensions::default()
        .raw_html(raw_html)
        .frontmatter()
        .parser_revision(revision);
    for kind in AlertKind::ALL {
        extensions = extensions.block_surface(kind.name(), move |_, cx: &mut App| {
            alert_container(kind, cx)
        });
    }
    extensions
}

fn alert_container(kind: AlertKind, cx: &App) -> Div {
    let accent = kind.accent(cx);
    v_flex()
        .w_full()
        .gap_1()
        .py_2()
        .px_3()
        .border_l_4()
        .border_color(accent)
        .bg(accent.opacity(0.08))
        .rounded_r(cx.theme().radius)
        .child(
            h_flex()
                .gap_1p5()
                .items_center()
                .text_color(accent)
                .font_semibold()
                .child(Icon::new(kind.icon()).small())
                .child(tr_app(cx, kind.title())),
        )
}

/// A note body ready for `TextView`, with what is needed to map task clicks
/// back and to load local images. Build it when the body changes, not on
/// every frame.
#[derive(Clone)]
pub struct PreparedMarkdown {
    options: MarkdownOptions,
    rendered: Arc<Rendered>,
    local_images: LocalImages,
    decoded_images: DecodedImages,
}

impl PreparedMarkdown {
    /// `is_link` says of a title in double brackets whether it is that of a note.
    pub fn new(
        markdown: &str,
        data_dir: &Path,
        options: MarkdownOptions,
        is_link: impl Fn(&LinkTarget) -> bool,
    ) -> Self {
        Self {
            options,
            rendered: Arc::new(Rendered::new(markdown, data_dir, options, is_link)),
            local_images: LocalImages::new(data_dir.join(IMAGES_DIR_NAME)),
            decoded_images: DecodedImages::default(),
        }
    }

    /// A selectable Markdown view of the note. Without a task handler the
    /// checkboxes are display-only.
    pub fn view(
        &self,
        id: impl Into<ElementId>,
        on_toggle_task: Option<TaskToggleHandler>,
        window: &Window,
        cx: &App,
    ) -> TextView {
        let view = TextView::markdown(id, self.rendered.text.clone());
        self.configured(view, on_toggle_task, window, cx)
    }

    /// [`Self::view`] with a `state` that is there also while nothing shows it. When it is
    /// shown again, the text is scrolled as far as it was.
    pub fn view_in(
        &self,
        state: &Entity<TextViewState>,
        on_toggle_task: Option<TaskToggleHandler>,
        window: &Window,
        cx: &mut App,
    ) -> TextView {
        state.update(cx, |state, cx| {
            state.set_text(&self.rendered.text, cx);
            state.set_hit_testable(on_toggle_task.is_some(), cx);
        });
        self.configured(TextView::new(state), on_toggle_task, window, cx)
    }

    /// An area for the text that `state` shows, see [`Self::view_in`], in which a click right
    /// beside a checkbox ticks it, too.
    pub fn with_room_for_tasks<T: IntoElement>(
        &self,
        text: T,
        state: &Entity<TextViewState>,
        on_toggle_task: TaskToggleHandler,
    ) -> impl IntoElement + use<T> {
        let rendered = Arc::clone(&self.rendered);
        let state = state.clone();
        div()
            .id("room-for-tasks")
            .size_full()
            .on_click(move |event, window, cx| {
                let ClickEvent::Mouse(click) = event else {
                    return;
                };
                let room = TASK_ROOM.to_pixels(window.rem_size());
                let view = state.read(cx);
                let task_at = |point| task_beside(&rendered, view, point, room);
                let task = task_at(click.down.position);
                // Whoever goes on from there with the button held down selects text.
                if let Some(index) = task
                    && task_at(click.up.position) == task
                {
                    TextSelection::end(window, cx);
                    on_toggle_task(index, window, cx);
                }
            })
            .child(text)
    }

    fn configured(
        &self,
        view: TextView,
        on_toggle_task: Option<TaskToggleHandler>,
        window: &Window,
        cx: &App,
    ) -> TextView {
        let mut view = view
            .markdown_extensions(floret_markdown_extensions(self.options.raw_html))
            .style(text_view_style(window))
            .blockquote_style(StyleRefinement {
                border_color: quote_line(cx),
                ..StyleRefinement::default()
            })
            .selectable(true)
            // Installed for every note, not only ones with local images: the
            // resolver is what keeps any other `file:` URL from being loaded.
            .image_source(image_resolver(
                self.local_images.clone(),
                self.decoded_images.clone(),
            ));
        if let Some(handler) = on_toggle_task {
            let rendered = Arc::clone(&self.rendered);
            view = view.on_task_toggle(move |event, window, cx| {
                if let Some(index) = rendered.task_index(event) {
                    handler(index, window, cx);
                }
            });
        }
        view
    }

    /// Whether the two are the same one, which costs less than to compare them.
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.rendered, &other.rendered)
    }

    /// Whether `state` has read this text already. Until then it shows what it had before.
    pub fn is_shown_by(&self, state: &TextViewState) -> bool {
        *state.rendered_text().source() == *self.rendered.text
    }

    /// How many blocks the text has, which are the items of the list that a view shows if it
    /// can be scrolled.
    pub fn block_count(&self) -> usize {
        self.rendered.blocks.len()
    }

    /// The bytes of a block in the text that is shown.
    pub fn block_range(&self, ix: usize) -> Option<Range<usize>> {
        self.rendered
            .blocks
            .get(ix)
            .map(|block| block.range.clone())
    }

    /// The line of the note at `part` of the height of a block, from 0 to 1. It is counted
    /// from zero, and also says how far through it that is.
    pub fn line_in(&self, block: usize, part: f64) -> f64 {
        self.rendered.line_in(block, part)
    }

    /// The other way round. `None` if there are no blocks.
    pub fn block_at(&self, line: f64) -> Option<(usize, f64)> {
        self.rendered.block_at(line)
    }

    /// How many lines the note has.
    pub fn line_count(&self) -> usize {
        self.rendered.line_count
    }

    /// The blocks that `new` has others for, and how many it has there.
    pub fn replaced_blocks(&self, new: &Self) -> (Range<usize>, usize) {
        self.rendered.replaced_blocks(&new.rendered)
    }

    /// Where a block is in `new`: the nearest one that has the same text.
    pub fn find_block_in(&self, new: &Self, block: usize) -> Option<usize> {
        self.rendered.find_block_in(&new.rendered, block)
    }
}

/// The task whose box is at `point`, or within `room` of it. `view` shows `rendered`.
fn task_beside(
    rendered: &Rendered,
    view: &TextViewState,
    point: Point<Pixels>,
    room: Pixels,
) -> Option<usize> {
    let nearest = view.source_offset_for_point(point)?;
    let (index, text_start) = rendered.task_before(nearest.offset())?;
    let text = view.bounds_for_source_offset(text_start, CaretAffinity::Downstream)?;
    let is_beside = (text.left() - room..text.left()).contains(&point.x)
        && (text.top() - TASK_GAP..text.bottom() + TASK_GAP).contains(&point.y);
    is_beside.then_some(index)
}

/// What the theme says, plus the padding of table cells, which it does not name.
///
/// They have the same one without this, but then `TextView` does not leave enough room
/// for it at most UI scales, and the end of the longest cell in a column wraps to
/// another line. It takes it for the one at 100 % when it works out how wide the columns
/// are, and does not expect that GPUI rounds it to whole pixels of the screen.
fn text_view_style(window: &Window) -> TextViewStyle {
    let scale_factor = window.scale_factor();
    let padding = rems(0.75).to_pixels(window.rem_size());
    let padding = (padding * scale_factor).round() / scale_factor;
    let cell = StyleRefinement::default().px(padding).py(CELL_PADDING);
    TextViewStyle::default().table_cell(cell)
}

/// `view` the way it is on a [board](crate::views::board), which is shown larger or smaller
/// by changing the size of a rem. Blocks of code would not follow that.
pub(crate) fn zoomed(view: TextView, window: &Window, cx: &App) -> TextView {
    let theme = cx.theme();
    let zoom = window.rem_size() / theme.font_size;
    let line = (theme.mono_font_size * CODE_LINE).round();
    let code = StyleRefinement::default()
        .py(CODE_PADDING)
        .text_size(theme.mono_font_size * zoom)
        // Rounded down, so that no zoom makes the code higher than its card has room for.
        .line_height((line * zoom).floor());
    view.style(text_view_style(window).code_block(code))
        // Without this, there is the name of the language, as large as ever.
        .code_block_actions(|_, _, _| Empty)
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::Root;
    use gpui_kit::{AnyWindowHandle, AppContext as _, Context, Render, TestAppContext};

    use super::*;
    use crate::state::FloretAppGlobal;
    use crate::test_app::{TestApp, bounds};
    use crate::theme::note_text_size;

    /// A note that takes the height it needs.
    struct Page(PreparedMarkdown);

    impl Render for Page {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let state = FloretAppGlobal::state(cx);
            let text_size = note_text_size(state.read(cx).config());
            let markdown = self
                .0
                .view("page-markdown", None, window, cx)
                .text_size(text_size);
            div().child(div().debug_selector(|| "page".into()).child(markdown))
        }
    }

    #[gpui_kit::test]
    fn cells_of_a_table_keep_to_one_line_at_every_ui_scale(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        let [table, single_letters] = [
            "| Key | Does |\n|---|---|\n| Ctrl+N | opens a new note |\n",
            "| a | b |\n|---|---|\n| c | d |\n",
        ]
        .map(|markdown| -> AnyWindowHandle {
            let options = MarkdownOptions {
                raw_html: false,
                keeps_lines: true,
            };
            let data_dir = Path::new("/home/ann/.local/share/floret");
            let page = Page(PreparedMarkdown::new(markdown, data_dir, options, |_| {
                false
            }));
            cx.add_window(|window, cx| Root::new(cx.new(|_| page), window, cx))
                .into()
        });
        for ui_scale in [0.7, 0.9, 1., 1.1, 1.15, 1.2, 1.25, 1.4, 1.5, 2.] {
            app.zoom(ui_scale, cx);
            let mut height = |window| bounds(window, "page", cx).expect("drawn").size.height;
            // Nothing in the other table can wrap.
            assert_eq!(height(table), height(single_letters), "at {ui_scale}");
        }
    }
}
