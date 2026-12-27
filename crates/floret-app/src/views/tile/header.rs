//! The header of a window with tiles, and the one that each note has in a stack: the title,
//! badges that tell something about the note, and buttons.
//!
//! Where room is short, the title comes first, because it is what somebody looks for who has
//! many tiles. Buttons without room are left to the menu ([`super::menu`]), which gets a
//! button of its own then. A rolled-up window is too low for a menu, and goes without them.

use floret_core::groups::GroupLayout;
use floret_core::i18n::TextKey;
use floret_core::model::{Note, NoteId};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Pixels, SharedString, Styled as _, Window, div, px, rems,
};

use super::{TILE_BORDERS, TileView, group};
use crate::actions::ShortcutId;
use crate::assets::Lucide;
use crate::state::{TileFrame, TileLayer};
use crate::text::{AppText, tr, tr_app};
use crate::theme::{note_palette_for, px_at_100, scaled_px};
use crate::views::TITLE_BAR_START_PADDING;
use crate::views::color_orb::{PaletteSide, color_orb};
use crate::views::color_palette::ColorTarget;
use crate::views::tile_links::{link_arrow, shows_links};
use crate::views::widgets::{
    task_progress_badge, title_bar, title_bar_controls, title_bar_row, title_bar_separator,
};

/// The header's own close button. macOS tiles close with the traffic
/// lights (the title bar keeps them), so a second close button would only
/// duplicate the red one.
const SHOW_CLOSE_BUTTON: bool = !cfg!(target_os = "macos");

/// Sizes at 100 % UI scale.
const TOOL_WIDTH: f32 = 20.;
const TOOL_GAP: f32 = 2.;
/// With the gap after it.
const LINE_WIDTH: f32 = 7.;
const TASK_BADGE_WIDTH: f32 = 45.;
const LINK_BADGE_WIDTH: f32 = 36.;
/// Between the title, the badges and the buttons, and at the end.
const PART_GAP: f32 = 6.;
/// What is left to a long title before anything that can do without gets room.
const TITLE_WIDTH: f32 = 110.;
const LINK_ARROW_WIDTH: f32 = 18.;
/// The size of the title, in rems.
const TITLE_SIZE: f32 = 0.875;

/// The narrowest tile at `scale`: it has room for a title, the menu and the buttons that
/// stay. They grow with the UI scale, the padding before the title does not.
pub(super) fn tile_min_width(scale: f32) -> Pixels {
    let tools = tools_width(FIXED_TOOLS + 1);
    let content = TITLE_WIDTH + PART_GAP + tools + PART_GAP + TILE_BORDERS;
    px(TITLE_BAR_START_PADDING) + scaled_px(content, scale)
}

/// The buttons that roll the window up and close it.
const FIXED_TOOLS: usize = if SHOW_CLOSE_BUTTON { 2 } else { 1 };

fn tools_width(count: usize) -> f32 {
    count as f32 * TOOL_WIDTH + count.saturating_sub(1) as f32 * TOOL_GAP
}

/// A button that a header can do without, because the menu has the same. In the order in
/// which they stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tool {
    Color,
    Join,
    Layout,
    // Here, a line follows.
    Link,
    OnTop,
    AtBottom,
    Edit,
    OpenMain,
    Detach,
}

impl Tool {
    fn is_before_line(self) -> bool {
        self < Self::Link
    }
}

/// What a header could hold, with lengths at 100 % UI scale.
#[derive(Debug, Clone, Default)]
struct Wanted {
    /// How long the title is.
    title: f32,
    /// The most important one first.
    tools: Vec<Tool>,
    /// How many buttons there are in any case.
    fixed_tools: usize,
    progress: bool,
    link_badge: bool,
    is_rolled_up: bool,
}

/// What of that there is room for.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct HeaderPlan {
    tools: Vec<Tool>,
    /// Some buttons have no room, and the menu can be opened to get at them.
    has_more: bool,
    progress: bool,
    link_badge: bool,
    /// All of the title can be read, so nothing below has to repeat it.
    pub(super) shows_title: bool,
}

impl HeaderPlan {
    fn new(wanted: &Wanted, room: f32) -> Self {
        let mut plan = Self::default();
        let least_title = wanted.title.min(TITLE_WIDTH);
        let mut room = Room(room - least_title - PART_GAP - tools_width(wanted.fixed_tools));
        if wanted.is_rolled_up {
            // They tell what is in a note that shows nothing else of it.
            plan.take_badges(wanted, &mut room);
        }
        let mut tools = wanted.tools.clone();
        let width = |tools: &[Tool]| {
            let has_line = tools.iter().any(|tool| tool.is_before_line());
            let line = if has_line { LINE_WIDTH } else { 0. };
            tools.len() as f32 * (TOOL_WIDTH + TOOL_GAP) + line
        };
        if !room.take(width(&tools)) {
            if !wanted.is_rolled_up {
                plan.has_more = true;
                room.0 -= TOOL_WIDTH + TOOL_GAP;
            }
            while tools.pop().is_some() {
                if room.take(width(&tools)) {
                    break;
                }
            }
        }
        tools.sort_unstable();
        plan.tools = tools;
        if !wanted.is_rolled_up {
            plan.take_badges(wanted, &mut room);
        }
        // Lengths are rounded to the pixels of the screen, so one more has to be left.
        plan.shows_title = wanted.title - least_title + 1. <= room.0;
        plan
    }

    fn take_badges(&mut self, wanted: &Wanted, room: &mut Room) {
        self.progress = wanted.progress && room.take(TASK_BADGE_WIDTH + PART_GAP);
        self.link_badge = wanted.link_badge && room.take(LINK_BADGE_WIDTH + PART_GAP);
    }
}

/// How much is still free.
struct Room(f32);

impl Room {
    /// Whether there is room for something this wide, which gets it then.
    fn take(&mut self, width: f32) -> bool {
        let fits = width <= self.0;
        if fits {
            self.0 -= width;
        }
        fits
    }
}

/// How long `title` is in a header, at 100 % UI scale.
fn title_length(title: &str, window: &Window) -> f32 {
    let rem = window.rem_size();
    let mut style = window.text_style();
    style.font_weight = FontWeight::SEMIBOLD;
    let run = style.to_run(title.len());
    // Only a script gives a note a title with more than one line.
    let title = SharedString::from(title.replace(['\r', '\n'], " "));
    let font_size = rems(TITLE_SIZE).to_pixels(rem);
    let line = window
        .text_system()
        .shape_line(title, font_size, &[run], None);
    px_at_100(line.width(), rem)
}

/// A button in a header.
pub(super) fn tool(id: &'static str, icon: Lucide, tooltip: SharedString) -> Button {
    Button::new(id).icon(icon).ghost().xsmall().tooltip(tooltip)
}

impl TileView {
    /// The buttons that depend on what this desktop and the settings allow.
    fn window_wide_tools(&self, cx: &App) -> Vec<Tool> {
        let link = self.app.read(cx).config().tile_links && !self.shows_strip(cx);
        let layers = self.capabilities;
        let possible = [
            (Tool::Link, link),
            (Tool::OnTop, layers.always_on_top),
            (Tool::AtBottom, layers.desktop_layer),
        ];
        possible
            .into_iter()
            .filter_map(|(tool, is_possible)| is_possible.then_some(tool))
            .collect()
    }

    /// What the header of the window has room for, whose note in front is `note`.
    pub(super) fn plan_header(
        &self,
        note: &Note,
        frame: &TileFrame,
        window: &Window,
        cx: &App,
    ) -> HeaderPlan {
        let layout = self.contents.layout;
        // The title is that of all notes, so nothing next to it is about just one.
        let is_about_all = group::names_all(layout, frame.shaded);
        let is_stack = layout == Some(GroupLayout::Stack);
        let is_edited = !is_stack && self.is_edited(note.id);
        let mut tools = if is_stack {
            vec![Tool::Join, Tool::Layout]
        } else if is_edited {
            vec![Tool::Color, Tool::OpenMain]
        } else {
            vec![Tool::Color, Tool::Edit, Tool::OpenMain]
        };
        tools.extend(self.window_wide_tools(cx));
        // In a stack, each note has its own. A rolled-up window is too low for the menu of this
        // one, and leaves the room to the title and to the palette that opens over it.
        if is_stack || frame.shaded {
            tools.retain(|tool| *tool != Tool::Link);
        }
        let state = self.app.read(cx);
        let has_links = state.config().tile_links && !state.linked_with(note.id).is_empty();
        let has_arrow = !is_about_all && link_arrow(note, cx).is_some();
        let arrow = if has_arrow { LINK_ARROW_WIDTH } else { 0. };
        let width = window.viewport_size().width - px(TITLE_BAR_START_PADDING + TILE_BORDERS);
        let wanted = Wanted {
            title: title_length(&self.window_title, window) + arrow,
            tools,
            fixed_tools: FIXED_TOOLS + usize::from(is_edited),
            progress: !is_about_all && self.has_tasks(note.id),
            link_badge: frame.shaded && has_links,
            is_rolled_up: frame.shaded,
        };
        HeaderPlan::new(&wanted, px_at_100(width, window.rem_size()) - PART_GAP)
    }

    /// What the header of `note` has room for in a stack. The buttons of notes that are not
    /// in front would only be in the way of their titles.
    pub(super) fn plan_card_header(&self, note: &Note, window: &Window, cx: &App) -> HeaderPlan {
        /// Its padding, and the two buttons before the title.
        const START_AND_END: f32 = 8. + 2. * (TOOL_WIDTH + 4.);
        let is_front = note.id == self.note_id;
        let is_edited = self.is_edited(note.id);
        let mut tools = Vec::new();
        if is_front {
            tools.extend((!is_edited).then_some(Tool::Edit));
            tools.extend([Tool::OpenMain, Tool::Detach]);
            let has_handle = self.window_wide_tools(cx).contains(&Tool::Link);
            tools.extend(has_handle.then_some(Tool::Link));
        }
        let untitled = tr(cx, TextKey::Untitled);
        let has_arrow = link_arrow(note, cx).is_some();
        let arrow = if has_arrow { LINK_ARROW_WIDTH } else { 0. };
        let wanted = Wanted {
            title: title_length(&note.display_title(untitled), window) + arrow,
            tools,
            fixed_tools: usize::from(is_front) + usize::from(is_edited),
            progress: self.has_tasks(note.id),
            ..Wanted::default()
        };
        let width = window.viewport_size().width - px(TILE_BORDERS);
        let room = px_at_100(width, window.rem_size()) - START_AND_END;
        HeaderPlan::new(&wanted, room)
    }

    fn has_tasks(&self, note_id: NoteId) -> bool {
        let card = self.cards.get(&note_id);
        card.is_some_and(|card| card.progress.has_tasks())
    }

    /// How many tasks of `note` are done, if `plan` has room for that.
    pub(super) fn progress_badge(
        &self,
        note: &Note,
        plan: &HeaderPlan,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let card = self.cards.get(&note.id).filter(|_| plan.progress)?;
        let palette = note_palette_for(note.color, cx);
        Some(task_progress_badge(card.progress, &palette, true, cx))
    }

    pub(super) fn render_header(
        &self,
        note: &Note,
        frame: &TileFrame,
        plan: &HeaderPlan,
        opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let note_id = note.id;
        let shaded = frame.shaded;
        let palette = note_palette_for(note.color, cx);
        let has_links = self.app.read(cx).config().tile_links;
        let is_about_all = group::names_all(self.contents.layout, shaded);
        let (link_badge, links) = if plan.link_badge {
            self.link_strip.update(cx, |strip, cx| {
                (strip.render_badge(cx), strip.render_over_title(cx))
            })
        } else {
            (None, None)
        };

        let title = h_flex()
            .id("tile-title")
            .debug_selector(|| "tile-title".into())
            .flex_1()
            .min_w_0()
            .gap_1()
            .text_sm()
            .font_semibold()
            .text_color(palette.accent)
            .when(has_links, |this| shows_links(this, note_id, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if event.click_count == 2 {
                        window.prevent_default();
                        cx.stop_propagation();
                        this.toggle_shaded(window, cx);
                    }
                }),
            )
            .when_some(
                link_arrow(note, cx).filter(|_| !is_about_all),
                |this, arrow| this.child(Icon::new(arrow).small()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(&self.window_title)),
            );

        let (before_line, after_line): (Vec<_>, Vec<_>) =
            plan.tools.iter().partition(|tool| tool.is_before_line());
        let has_line = !before_line.is_empty();
        let mut render = |tools: Vec<Tool>| -> Vec<AnyElement> {
            let tools = tools.into_iter();
            tools
                .map(|tool| self.render_tool(tool, note, frame, window, cx))
                .collect()
        };
        let (before_line, after_line) = (render(before_line), render(after_line));
        let is_edited = self.contents.layout != Some(GroupLayout::Stack) && self.is_edited(note_id);
        let controls = title_bar_controls()
            .gap_0p5()
            .children(before_line)
            .when(has_line, |this| this.child(title_bar_separator(&palette)))
            .children(after_line)
            .when(is_edited, |this| this.child(self.edit_tool(note_id, cx)))
            .when(plan.has_more, |this| {
                this.child(self.menu_tool(note_id, cx))
            })
            .children(self.window_tools(shaded, cx));

        // A touch more opaque than the paper so the header reads as a band.
        let header_bg = palette.header_bg.opacity((opacity + 0.15).min(1.0));
        let has_tabs = self.contents.layout == Some(GroupLayout::Tabs);
        title_bar()
            .window_controls(false)
            // The tabs belong to it, and end with a line.
            .when(shaded || has_tabs, |this| this.border_b_0())
            .bg(header_bg)
            .border_color(palette.border)
            .text_color(palette.foreground)
            .child(
                title_bar_row()
                    .pr_1p5()
                    .gap_1p5()
                    .map(|this| match links {
                        // Occluded, or else the system takes the clicks for the title bar.
                        Some(links) => this.child(links.occlude().text_xs()),
                        None => this.child(self.with_menu(title, note_id, shaded, cx)),
                    })
                    .children(self.progress_badge(note, plan, cx))
                    .when_some(link_badge, |this, badge| {
                        let badge = div().occlude().child(badge);
                        this.child(badge.text_color(palette.accent))
                    })
                    .child(controls),
            )
    }

    /// The buttons of `plan` for a note in a stack, with those that it always has.
    pub(super) fn card_tools(
        &self,
        note: &Note,
        frame: &TileFrame,
        plan: &HeaderPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = note.id;
        let tools: Vec<_> = plan
            .tools
            .iter()
            .map(|tool| self.render_tool(*tool, note, frame, window, cx))
            .collect();
        h_flex()
            .debug_selector(|| "card-tools".into())
            .gap_0p5()
            .children(tools)
            .when(self.is_edited(id), |this| {
                this.child(self.edit_tool(id, cx))
            })
            .when(plan.has_more, |this| this.child(self.menu_tool(id, cx)))
            .child(self.close_tool(id, cx))
    }

    fn render_tool(
        &self,
        which: Tool,
        note: &Note,
        frame: &TileFrame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = note.id;
        match which {
            Tool::Color => {
                let side = if frame.shaded {
                    PaletteSide::OverTitle
                } else {
                    PaletteSide::Below
                };
                let target = ColorTarget::Note(id);
                color_orb(target, note.color, ShortcutId::TileColor, side, window, cx)
                    .into_any_element()
            }
            Tool::Join => self.join_tool(cx).into_any_element(),
            Tool::Layout => self.layout_tool(cx).into_any_element(),
            Tool::Link => self
                .link_strip
                .update(cx, |strip, cx| strip.render_tool(cx))
                .into_any_element(),
            Tool::OnTop => {
                let text = tr(cx, TextKey::AlwaysOnTop);
                let hint = ShortcutId::TileOnTop.hint(text, cx);
                let (id, icon) = ("tile-on-top", Lucide::BringToFront);
                let (own, next) = (TileLayer::AlwaysOnTop, frame.layer.toggle_on_top());
                self.layer_tool(tool(id, icon, hint), frame.layer == own, next, cx)
            }
            Tool::AtBottom => {
                let text = tr_app(cx, AppText::AlwaysAtBottom);
                let hint = ShortcutId::TileDesktop.hint(text, cx);
                let (id, icon) = ("tile-desktop", Lucide::SendToBack);
                let (own, next) = (TileLayer::Desktop, frame.layer.toggle_desktop());
                self.layer_tool(tool(id, icon, hint), frame.layer == own, next, cx)
            }
            Tool::Edit => self.edit_tool(id, cx).into_any_element(),
            Tool::OpenMain => {
                let text = tr_app(cx, AppText::OpenInMainWindow);
                let hint = ShortcutId::TileOpenMain.hint(text, cx);
                tool("tile-open-main", Lucide::AppWindow, hint)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_in_main(id, cx)))
                    .into_any_element()
            }
            Tool::Detach => self.detach_tool(id, cx).into_any_element(),
        }
    }

    /// `button` for a layer of the window, which goes to `next` with it.
    fn layer_tool(
        &self,
        button: Button,
        is_on: bool,
        next: TileLayer,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        button
            .selected(is_on)
            .on_click(cx.listener(move |this, _, _, cx| this.set_layer(next, cx)))
            .into_any_element()
    }

    /// The button to edit a note here, or to end that.
    fn edit_tool(&self, note_id: NoteId, cx: &mut Context<Self>) -> Button {
        let is_edited = self.is_edited(note_id);
        let (icon, hint) = if is_edited {
            let text = tr_app(cx, AppText::DoneEditing);
            (Lucide::Check, ShortcutId::TileStopEditing.hint(text, cx))
        } else {
            let text = tr_app(cx, AppText::EditInPlace);
            (Lucide::Pencil, ShortcutId::TileToggleEdit.hint(text, cx))
        };
        tool("tile-edit", icon, hint)
            .selected(is_edited)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.bring_to_front(note_id, window, cx);
                this.toggle_editing(window, cx);
            }))
    }

    /// The buttons that roll the window up and close it.
    fn window_tools(&self, shaded: bool, cx: &mut Context<Self>) -> Vec<Button> {
        let (icon, text) = if shaded {
            (Lucide::ChevronDown, AppText::ExpandTile)
        } else {
            (Lucide::ChevronUp, AppText::RollUpTile)
        };
        let hint = ShortcutId::TileShade.hint(tr_app(cx, text), cx);
        let shade = tool("tile-shade", icon, hint)
            .selected(shaded)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_shaded(window, cx)));
        let mut tools = vec![shade];
        if SHOW_CLOSE_BUTTON {
            let hint = if self.contents.layout.is_some() {
                ShortcutId::TileCloseAll.hint(tr_app(cx, AppText::CloseAllTiles), cx)
            } else {
                ShortcutId::TileClose.hint(tr(cx, TextKey::CloseTile), cx)
            };
            tools.push(
                tool("tile-close", Lucide::Close, hint)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        }
        tools
    }
}

#[cfg(test)]
mod tests {
    use floret_core::model::NoteGeometry;
    use gpui_kit::{TestAppContext, size};

    use super::*;
    use crate::actions::ToggleTileShade;
    use crate::test_app::{TestApp, bounds, resize};
    use crate::views::tile::tile_unshaded_min_size;

    const ALL_TOOLS: [Tool; 6] = [
        Tool::Color,
        Tool::Edit,
        Tool::OpenMain,
        Tool::Link,
        Tool::OnTop,
        Tool::AtBottom,
    ];

    /// What has room in a tile that is `width` wide, without the padding at the start.
    fn plan(width: f32, title: f32, is_rolled_up: bool) -> HeaderPlan {
        let wanted = Wanted {
            title,
            tools: ALL_TOOLS.to_vec(),
            fixed_tools: 2,
            progress: true,
            link_badge: is_rolled_up,
            is_rolled_up,
        };
        HeaderPlan::new(&wanted, width - TILE_BORDERS - PART_GAP)
    }

    #[test]
    fn a_long_title_comes_before_the_buttons() {
        let wide = plan(700., 400., false);
        assert_eq!(wide.tools.len(), ALL_TOOLS.len());
        assert!(wide.progress && wide.shows_title && !wide.has_more);

        // The least important ones go first, and are in the menu then.
        let narrower = plan(300., 400., false);
        assert!(narrower.has_more && !narrower.shows_title && !narrower.progress);
        assert!(narrower.tools.contains(&Tool::Color) && narrower.tools.contains(&Tool::Edit));
        assert!(!narrower.tools.contains(&Tool::AtBottom));
        assert!(
            narrower.tools.is_sorted(),
            "they stand where they always do"
        );
        // With a short title there is room for more of them.
        assert!(plan(300., 30., false).tools.len() > narrower.tools.len());

        let narrowest = plan(188., 400., false);
        assert!(narrowest.tools.is_empty() && narrowest.has_more);
    }

    #[test]
    fn a_rolled_up_tile_tells_what_is_in_it() {
        let rolled_up = plan(300., 400., true);
        assert!(rolled_up.progress && rolled_up.link_badge);
        assert!(!rolled_up.has_more, "it has no room for a menu");
        assert!(rolled_up.tools.len() < plan(300., 400., false).tools.len());
        assert_eq!(rolled_up.tools.first(), Some(&Tool::Color));
    }

    #[test]
    fn a_new_tile_has_room_for_all_of_a_short_title() {
        let width = NoteGeometry::default().width - 12.;
        let plan = plan(width, 60., false);
        assert!(plan.shows_title && !plan.has_more);
    }

    #[gpui_kit::test]
    fn a_rolled_up_tile_has_no_button_that_opens_a_menu(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_tile(app.notes[0], cx);
        for is_rolled_up in [false, true, false] {
            let handle = bounds(window, "link-handle", cx);
            assert_eq!(handle.is_some(), !is_rolled_up);
            cx.dispatch_action(window, ToggleTileShade);
            cx.run_until_parked();
        }
    }

    #[gpui_kit::test]
    fn the_title_can_be_read_in_the_narrowest_tile(cx: &mut TestAppContext) {
        let title = "A title that goes on and on. ".repeat(10);
        let app = TestApp::start(&[&format!("{title}\n- [ ] a task")], cx);
        let window = app.open_tile(app.notes[0], cx);
        let min = tile_unshaded_min_size(1.0);
        for shaded in [false, true] {
            for width in [min.width, px(260.), px(320.), px(500.)] {
                resize(window, size(width, min.height), cx);
                let controls = bounds(window, "title-bar-controls", cx).expect("drawn");
                assert!(
                    controls.left() >= px(0.) && controls.right() <= width,
                    "{controls:?} in {width:?}"
                );
                let title = bounds(window, "tile-title", cx).expect("drawn");
                assert!(title.right() <= controls.left());
                assert!(title.size.width >= px(TITLE_WIDTH - 1.), "{title:?}");
            }
            let has_menu = |width: Pixels, cx: &mut TestAppContext| {
                resize(window, size(width, min.height), cx);
                bounds(window, "tile-more", cx).is_some()
            };
            assert_eq!(has_menu(min.width, cx), !shaded);
            assert!(!has_menu(px(500.), cx));
            cx.dispatch_action(window, ToggleTileShade);
            cx.run_until_parked();
        }
    }
}
