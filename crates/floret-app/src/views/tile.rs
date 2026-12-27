//! Desktop tiles: a note shown in its own small window, like a sticky note on
//! the desktop.
//!
//! A tile is floral note paper (optionally translucent, see
//! `AppConfig::tile_opacity`) under a compact drag header: the live title,
//! a task progress badge where it fits, the note's color ([`color_orb`]), the
//! window layer toggles (always on top / pinned to the desktop), inline
//! editing, "open in main window", roll-up / shade mode (double-clicking the
//! title or pressing `ToggleTileShade`), and close. Titles and categories are
//! changed in the main window. The body is rendered Markdown (tasks
//! clickable) or plain text, both selectable, and switches to an inline editor
//! on double click. If links between tiles are on, a strip for them follows, and a
//! rolled-up tile has a badge instead ([`tile_links`](crate::views::tile_links)).
//!
//! Several notes can share the window, below each other or behind tabs; [`group`] is
//! about that, [`docking`] and [`tab_drag`] are about dragging them together, in the
//! window and out of it. One of them is in front then, and that is the one meant here.
//!
//! Keyboard: the root carries [`TILE_CONTEXT`], plus [`TILE_VIEW_CONTEXT`]
//! while not editing; see [`crate::actions`] for the bindings. Shortcuts
//! need focus inside the tile, so the root takes focus when the tile opens
//! activated, when its window is activated with nothing focused, and when
//! the note is clicked.
//!
//! Lifecycle: geometry is saved shortly after every move or resize and again
//! when the window closes or the app quits. A tile left squeezed below the
//! unshaded minimum is rolled up or grown back once the resize has settled.
//! Closing a window un-marks its tiles (`Note::tile_open`); quitting and hiding the
//! notes keep it marked so it reopens at launch or when the notes are shown
//! ([`restore_tile_window`]).

mod docking;
mod group;
mod tab_drag;
#[cfg(test)]
mod testing;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use floret_core::config::step_tile_opacity;
use floret_core::groups::{GroupLayout, TileGroup};
use floret_core::i18n::TextKey;
use floret_core::model::{Note, NoteGeometry, NoteId};
use floret_platform::window_ext::{self, WindowCapabilities, WindowHints, WindowLayer};
use gpui_kit::base::{Root, SelectableText};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, AsyncWindowContext, Bounds, Context, DisplayId,
    Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyContext, MouseButton,
    MouseDownEvent, ParentElement as _, Pixels, Render, ScrollHandle, SharedString, Size,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions, div, point, px, size,
};

use self::docking::{TileDocking, dock_after_drag};
use self::group::Card;
pub(crate) use self::group::{stack_linked_tiles, stackable_tiles};
use self::tab_drag::TileDrag;
use crate::actions::{
    CloseWindow, CopyMarkdown, DecreaseTileOpacity, DeleteActiveNote, EditInPlace,
    IncreaseTileOpacity, LinkToNote, OpenInMainWindow, SetNoteColor, ShortcutId, StopEditing,
    TILE_CONTEXT, TILE_VIEW_CONTEXT, ToggleAlwaysOnTop, ToggleEditInPlace, TogglePinToDesktop,
    ToggleTileMarkdown, ToggleTileShade,
};
use crate::assets::Lucide;
use crate::markdown_plugins::TaskToggleHandler;
use crate::state::{
    AppEvent, AppState, FloretAppGlobal, TileFrame, TileLayer, TileUnit, WindowSlot,
};
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::{NotePalette, note_palette_for, note_text_size, scaled_px, ui_rems};
use crate::views::color_orb::{PaletteSide, color_orb};
use crate::views::color_palette::ColorTarget;
use crate::views::command_palette::{CommandPaletteEvent, PaletteContent, PaletteOverlay};
use crate::views::editor::NoteEditorPane;
use crate::views::note_links::{LinkPlace, toggle_link};
use crate::views::tile_links::{
    LinkStrip, TileLinks, hover_listeners, link_arrow, link_frame, shows_links,
};
use crate::views::tile_placement::snap_after_drag;
use crate::views::widgets::{
    empty_state, show_window_toast, task_progress_badge, title_bar, title_bar_controls,
    title_bar_row, title_bar_separator,
};
use crate::views::{
    TITLE_BAR_HEIGHT_AT_100, TITLE_BAR_START_PADDING, note_actions, open_in_slot_with,
    title_bar_window_options,
};

/// Geometry is written this long after the last move or resize.
const GEOMETRY_SAVE_DELAY: Duration = Duration::from_millis(600);
/// The lowest unshaded tile at 100 % UI scale; see [`tile_min_width`].
const TILE_MIN_HEIGHT: f32 = 120.;
/// Outer `border_1()` on the tile root (1 px top + 1 px bottom), fixed pixels.
const TILE_BORDER_VERTICAL: f32 = 2.;
/// The header's own close button. macOS tiles close with the traffic
/// lights (the title bar keeps them), so a second close button would only
/// duplicate the red one.
const SHOW_CLOSE_BUTTON: bool = !cfg!(target_os = "macos");
/// The header's controls and the padding after them at 100 % UI scale: the
/// color dot, a separator and a button each for the two layers, editing, the
/// main window, rolling up and (see [`SHOW_CLOSE_BUTTON`]) closing. That of a
/// stack has no more of them.
const HEADER_CONTROLS_WIDTH: f32 = if SHOW_CLOSE_BUTTON { 165. } else { 143. };
/// What even the narrowest tile leaves for its title, and to drag it by.
const HEADER_MIN_TITLE_WIDTH: f32 = 23.;
/// What the badges in the header take, and as much of the title as they should not
/// displace.
const TASK_BADGE_WIDTH: f32 = 45.;
const LINK_BADGE_WIDTH: f32 = 36.;
const BADGED_TITLE_WIDTH: f32 = 45.;

/// The narrowest tile at `scale`: every control stays in the window. They grow
/// with the UI scale, the padding before the title does not.
fn tile_min_width(scale: f32) -> Pixels {
    px(TITLE_BAR_START_PADDING) + scaled_px(HEADER_CONTROLS_WIDTH + HEADER_MIN_TITLE_WIDTH, scale)
}

/// Whether a tile this wide has room for badges of `badges_width` next to its title.
/// Without them, its body still shows the tasks and the links themselves.
fn has_room_for_badges(badges_width: f32, tile_width: Pixels, rem: Pixels) -> bool {
    let content = ui_rems(HEADER_CONTROLS_WIDTH + BADGED_TITLE_WIDTH + badges_width);
    tile_width >= px(TITLE_BAR_START_PADDING) + content.to_pixels(rem)
}

/// The window height of a rolled-up tile at `scale`: the scaled header bar
/// plus the 1 px top and bottom borders of the tile root.
fn shaded_tile_height(scale: f32) -> Pixels {
    scaled_px(TITLE_BAR_HEIGHT_AT_100, scale) + px(TILE_BORDER_VERTICAL)
}

/// The smallest unshaded tile at `scale`, so the header controls and body
/// stay reachable.
fn tile_unshaded_min_size(scale: f32) -> Size<Pixels> {
    size(tile_min_width(scale), scaled_px(TILE_MIN_HEIGHT, scale))
}

/// The minimum size passed to the OS when opening a tile.
///
/// The OS minimum is fixed for the window's lifetime (e.g. Windows
/// `WM_GETMINMAXINFO`), so its height must allow rolling the tile up to its
/// header bar; [`TILE_MIN_HEIGHT`] is enforced whenever the tile is unshaded.
fn tile_window_min_size(scale: f32) -> Size<Pixels> {
    size(tile_min_width(scale), shaded_tile_height(scale))
}

/// Height to restore when unshading a tile with stored `stored_height`.
fn unshaded_tile_height(stored_height: f32, scale: f32) -> Pixels {
    px(stored_height).max(tile_unshaded_min_size(scale).height)
}

/// Target window size for a tile with stored (unshaded) `geometry`.
pub(super) fn tile_window_size(geometry: NoteGeometry, shaded: bool, scale: f32) -> Size<Pixels> {
    let width = px(geometry.width).max(tile_unshaded_min_size(scale).width);
    let height = if shaded {
        shaded_tile_height(scale)
    } else {
        unshaded_tile_height(geometry.height, scale)
    };
    size(width, height)
}

/// Viewport size to adjust to after a UI-scale change: shaded tiles track the
/// scaled header height, while unshaded tiles grow to at least the scaled
/// unshaded minimum without shrinking a larger window.
fn fitted_tile_size(viewport: Size<Pixels>, shaded: bool, scale: f32) -> Size<Pixels> {
    let min = tile_unshaded_min_size(scale);
    let width = viewport.width.max(min.width);
    let height = if shaded {
        shaded_tile_height(scale)
    } else {
        viewport.height.max(min.height)
    };
    size(width, height)
}

/// Whether `current` differs enough from `target` to justify a window resize
/// (ignoring sub-pixel rounding on fractional DPI displays).
fn needs_resize(current: Size<Pixels>, target: Size<Pixels>) -> bool {
    (f32::from(current.width) - f32::from(target.width)).abs() > 1.
        || (f32::from(current.height) - f32::from(target.height)).abs() > 1.
}

/// Whether an unshaded tile at `window_height` is squeezed below its minimum,
/// which the OS allows because its minimum is the rolled-up height.
fn is_collapsed(window_height: f32, scale: f32) -> bool {
    window_height < f32::from(tile_unshaded_min_size(scale).height) - 2.
}

/// Whether the user dragged a tile to about the height of its header, which
/// reads as rolling it up. Above that, only part of the body was squeezed away.
fn reads_as_rolled_up(window_height: f32, scale: f32) -> bool {
    let shaded = f32::from(shaded_tile_height(scale));
    let min = f32::from(tile_unshaded_min_size(scale).height);
    window_height <= f32::midpoint(shaded, min)
}

/// Geometry to persist in place of that of `frame` when the window reports
/// `window` bounds.
///
/// While shaded, the window is only the header bar. The stored unshaded height is
/// kept, so moving or widening a rolled-up tile never clobbers it. While an
/// asynchronous unshade resize is still settling (`pending_unshade_height`),
/// that restored height is likewise protected against stale header-height
/// callbacks. A collapsed height is never stored as the unshaded one either.
fn persistable_geometry(
    frame: &TileFrame,
    window: NoteGeometry,
    pending_unshade_height: Option<f32>,
    scale: f32,
) -> NoteGeometry {
    let height = match pending_unshade_height {
        _ if frame.shaded => frame.geometry.height,
        Some(height) => height,
        None if is_collapsed(window.height, scale) => frame.geometry.height,
        None => window.height,
    };
    NoteGeometry { height, ..window }
}

/// Whether a bounds callback at `window_height` means the asynchronous unshade
/// resize away from `shaded_height` has landed.
fn unshade_resize_settled(window_height: f32, target_height: f32, shaded_height: f32) -> bool {
    window_height > shaded_height + 2. || (target_height - shaded_height).abs() <= 2.
}

/// Opacities at or above this count as opaque (slider rounding).
const OPAQUE_THRESHOLD: f32 = 0.995;
/// Windows raises a window when it is activated, so a tile pinned to the
/// desktop must be sent back down whenever it loses focus. Other platforms
/// keep the window level.
const REAPPLY_DESKTOP_LAYER_ON_BLUR: bool = cfg!(target_os = "windows");

/// Which window layer was last asked for, and whether it needs a second try.
#[derive(Debug, Default)]
struct LayerState {
    /// The layer last sent to the window, so hints are only re-sent on change.
    applied: Option<WindowLayer>,
    /// Applying `applied` failed once and has not been tried again.
    retry: bool,
}

impl LayerState {
    fn begin(&mut self, layer: WindowLayer) {
        self.applied = Some(layer);
        self.retry = false;
    }

    /// A failed attempt at `layer`; one that was itself a retry is final.
    fn failed(&mut self, layer: WindowLayer, was_retry: bool) {
        if !was_retry && self.applied == Some(layer) {
            self.retry = true;
        }
    }

    /// The layer to try again now, if any; asking uses the retry up.
    fn take_retry(&mut self) -> Option<WindowLayer> {
        std::mem::take(&mut self.retry)
            .then_some(self.applied)
            .flatten()
    }
}

/// Shows `note_id` as a tile, focusing it if it is already shown, and
/// remembers that it is open. Others in the same window come along.
pub fn open_tile_window(note_id: NoteId, cx: &mut App) {
    open_tile(note_id, true, cx);
}

/// Reopens a tile at launch without stealing focus.
pub fn restore_tile_window(note_id: NoteId, cx: &mut App) {
    open_tile(note_id, false, cx);
}

fn open_tile(note_id: NoteId, activate: bool, cx: &mut App) {
    let state = FloretAppGlobal::state(cx);
    if state.read(cx).note(note_id).is_none() {
        return;
    }
    state.update(cx, |state, cx| {
        // Unconditionally: a close that is still waiting to be saved must not win
        // over this. Nothing is written if the note is marked open already.
        state.mark_tile_open(note_id, cx);
        if activate {
            state.bring_tile_to_front(note_id, cx);
            state.update_tile_group(note_id, |group| group.set_collapsed(note_id, false), cx);
        }
    });
    let (frame, first, opacity, scale) = {
        let state = state.read(cx);
        let first = state.tile_members(note_id).first();
        let (Some(frame), Some(first)) = (state.tile_frame(note_id), first) else {
            return;
        };
        let config = state.config();
        (frame, *first, config.tile_opacity, config.ui_scale)
    };
    let geometry = frame.geometry.sanitized();
    let shaded = frame.shaded;
    let initial_size = tile_window_size(geometry, shaded, scale);
    let min_size = tile_window_min_size(scale);
    let header_height = scaled_px(TITLE_BAR_HEIGHT_AT_100, scale);
    let (bounds, display_id) = tile_place(geometry, initial_size, header_height, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        window_min_size: Some(min_size),
        window_background: background_appearance(opacity),
        ..title_bar_window_options(scale)
    };
    open_in_slot_with(
        // The same for all notes that share the window.
        WindowSlot::Tile(first),
        options,
        activate,
        cx,
        move |window, cx| {
            cx.new(|cx| {
                TileView::new(
                    note_id,
                    is_translucent(opacity),
                    shaded,
                    activate,
                    window,
                    cx,
                )
            })
        },
    );
}

/// Closes the tile of `note_id` (from another window) and remembers that it
/// is closed. The tile saves its geometry and inline edits as it goes. Its window
/// stays if there are others in it.
pub fn close_tile_window(note_id: NoteId, cx: &mut App) {
    let state = FloretAppGlobal::state(cx);
    state.update(cx, |state, cx| state.close_tiles(&[note_id], cx));
}

/// Closes every tile but keeps them marked open (`Note::tile_open`), for
/// "hide notes": each saves its position and inline edits first, and
/// [`crate::commands::restore_tiles`] brings them back.
pub fn hide_tile_windows(cx: &mut App) {
    let state = FloretAppGlobal::state(cx);
    // Untracked at once, so showing the notes again can reopen them even
    // before GPUI reports these windows closed.
    let handles = state.update(cx, |state, _| {
        state.save_tile_fronts();
        state.windows.take_tiles()
    });
    for handle in handles {
        handle
            .update(cx, |root, window, cx| {
                if let Some(tile) = tile_view(root, cx) {
                    tile.update(cx, |tile, cx| tile.save_before_close(window, cx));
                }
                window.remove_window();
            })
            .ok();
    }
}

/// What a window with this `root` shows, if it is one with tiles.
fn tile_view(root: AnyView, cx: &App) -> Option<Entity<TileView>> {
    let root = root.downcast::<Root>().ok()?;
    root.read(cx).view().clone().downcast().ok()
}

/// Where a tile opens, and on which display: where it was, or centered on the primary
/// display when that is on no display any more (a monitor was unplugged).
fn tile_place(
    geometry: NoteGeometry,
    tile_size: Size<Pixels>,
    header_height: Pixels,
    cx: &App,
) -> (Bounds<Pixels>, Option<DisplayId>) {
    let saved = Bounds::new(point(px(geometry.x), px(geometry.y)), tile_size);
    let displays = cx.displays();
    if displays.is_empty() {
        return (saved, None);
    }
    let areas: Vec<_> = displays.iter().map(|display| display.bounds()).collect();
    match place_on_display(saved, header_height, &areas) {
        Some((index, bounds)) => (bounds, Some(displays[index].id())),
        None => (Bounds::centered(None, tile_size, cx), None),
    }
}

/// Which of `displays` a tile with the bounds `saved` belongs to, and its bounds there.
/// `None` if its header (`header_height` tall), which it is dragged by, is on none.
///
/// GPUI wants to know the display, and that the center of the window is on it.
/// Otherwise, it opens a large window in the middle of the primary display. So a tile
/// that hangs over the edge by more than half comes back a little further in.
fn place_on_display(
    saved: Bounds<Pixels>,
    header_height: Pixels,
    displays: &[Bounds<Pixels>],
) -> Option<(usize, Bounds<Pixels>)> {
    let header = Bounds::new(saved.origin, size(saved.size.width, header_height));
    let with_header = displays
        .iter()
        .position(|display| display.intersects(&header))?;
    let center = saved.center();
    let index = displays
        .iter()
        .position(|display| display.contains(&center))
        .unwrap_or(with_header);
    let display = displays[index];
    // Off the very edge, which rounding to the pixels of the screen could cross.
    let margin = point(px(1.), px(1.));
    let inside = center
        .max(&(display.origin + margin))
        .min(&(display.bottom_right() - margin));
    let bounds = Bounds::new(saved.origin + (inside - center), saved.size);
    Some((index, bounds))
}

/// A window's current bounds in the form tiles persist them.
///
/// Uses the restorable bounds, the counterpart of
/// `WindowOptions::window_bounds`. `Window::bounds` is not: on Windows a
/// window with a custom title bar reports its client origin there, a few
/// pixels above where the same bounds would place it, so a tile would creep
/// upwards on every launch. Restorable bounds also skip maximization.
pub(crate) fn window_geometry(window: &Window) -> NoteGeometry {
    let bounds = window.window_bounds().get_bounds();
    NoteGeometry {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
    }
}

fn is_translucent(opacity: f32) -> bool {
    opacity < OPAQUE_THRESHOLD
}

fn background_appearance(opacity: f32) -> WindowBackgroundAppearance {
    if is_translucent(opacity) {
        WindowBackgroundAppearance::Transparent
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// The notes in a window and how they share it. Another size goes with other ones.
#[derive(Debug, Clone, PartialEq)]
struct Contents {
    /// `None` for just one note.
    layout: Option<GroupLayout>,
    notes: Vec<NoteId>,
}

impl Contents {
    /// What the window of the tile of `note_id` shows.
    fn of(note_id: NoteId, state: &AppState) -> Self {
        Self {
            layout: state.tile_group(note_id).map(TileGroup::layout),
            notes: state.tile_members(note_id).to_vec(),
        }
    }
}

pub struct TileView {
    app: Entity<AppState>,
    /// The note in front.
    note_id: NoteId,
    contents: Contents,
    /// What the window keeps of each note in it.
    cards: HashMap<NoteId, Card>,
    tabs_scroll: ScrollHandle,
    stack_scroll: ScrollHandle,
    capabilities: WindowCapabilities,
    layer: LayerState,
    /// Whether the window is currently sized for a rolled-up tile.
    applied_shaded: bool,
    /// Stored unshaded height while an asynchronous unshade resize is settling,
    /// preventing stale header-height callbacks from clobbering it.
    pending_unshade_height: Option<f32>,
    /// Whether the window currently paints a translucent background.
    translucent: bool,
    /// The OS window title (taskbar, Alt-Tab), kept equal to that in the header.
    window_title: String,
    /// The inline editor of the note in front while editing in place.
    editor: Option<Entity<NoteEditorPane>>,
    /// The list of notes to choose one from, to link it or to add it to the window.
    palette: Option<PaletteOverlay>,
    /// The tab or the header that the mouse button is held on.
    drag: Option<TileDrag>,
    pub(super) link_strip: Entity<LinkStrip>,
    /// Bounds not yet written, and what they are those of; flushed by the timer, on
    /// close and on quit.
    pending_geometry: Option<(TileUnit, NoteGeometry)>,
    save_geometry: Option<Task<()>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for TileView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TileView {
    /// `translucent` and `shaded` are what the window was created with;
    /// `activate` whether it opens in front, ready for keyboard shortcuts.
    fn new(
        note_id: NoteId,
        translucent: bool,
        shaded: bool,
        activate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let app = FloretAppGlobal::state(cx);
        let links = TileLinks::shared(cx);
        let docking = TileDocking::shared(cx);
        let subscriptions = vec![
            // `render` picks up body changes; layer and title follow the notes.
            cx.observe_in(&app, window, |this, _, window, cx| {
                this.sync_window(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&app, window, Self::on_app_event),
            cx.observe(&links, |_, _, cx| cx.notify()),
            cx.observe_in(&docking, window, |this, _, window, cx| {
                this.sync_opacity(window, cx);
                cx.notify();
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                this.on_bounds_changed(window, cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                this.on_activation_changed(window, cx);
            }),
            // Quitting keeps the tile marked open; only its position is due.
            cx.on_app_quit(|this, cx| {
                this.flush_geometry(cx);
                async {}
            }),
            cx.on_release(|this, cx| {
                this.flush_geometry(cx);
                this.forget_drag(cx);
            }),
        ];
        // A close the user asked for (not quitting) un-marks the tiles.
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.before_close(window, cx))
                .ok();
            true
        });

        let contents = Contents::of(note_id, app.read(cx));
        let focus_handle = cx.focus_handle();
        if activate {
            // The root is not in the element tree until the first frame.
            let focus_handle = focus_handle.clone();
            window.defer(cx, move |window, cx| window.focus(&focus_handle, cx));
        }
        let capabilities = WindowCapabilities::current();
        let mut this = Self {
            app,
            note_id,
            contents,
            cards: HashMap::new(),
            tabs_scroll: ScrollHandle::new(),
            stack_scroll: ScrollHandle::new(),
            capabilities,
            layer: LayerState::default(),
            applied_shaded: shaded,
            pending_unshade_height: None,
            translucent,
            window_title: String::new(),
            editor: None,
            palette: None,
            drag: None,
            link_strip: cx.new(|cx| LinkStrip::new(note_id, window, cx)),
            pending_geometry: None,
            save_geometry: None,
            focus_handle,
            _subscriptions: subscriptions,
        };
        this.sync_window(window, cx);
        this.restyle_root(window, cx);
        // In case the opacity setting changed while the window was opening.
        this.sync_opacity(window, cx);
        this
    }

    // ----- Window state --------------------------------------------------

    /// The window as it is stored, as long as it is this one that shows the note.
    fn frame(&self, window: &Window, cx: &App) -> Option<TileFrame> {
        let state = self.app.read(cx);
        let own_id = window.window_handle().window_id();
        let is_here = state.windows.tile_in(own_id, self.note_id) == Some(self.note_id);
        is_here.then(|| state.tile_frame(self.note_id)).flatten()
    }

    /// Turns to the note that is in front now, and applies the layer, the title, the size
    /// and the shade state to the native window.
    fn sync_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.app.read(cx);
        let own_id = window.window_handle().window_id();
        let Some(shown) = state.windows.tile_in(own_id, self.note_id) else {
            // All its notes are in other windows. This one is about to close.
            return;
        };
        let front = state.front_of(shown);
        if front != self.note_id {
            self.show(front, window, cx);
            self.scroll_to_front(cx);
        }

        let (frame, contents, title) = {
            let state = self.app.read(cx);
            let (Some(note), Some(frame)) = (state.note(front), state.tile_frame(front)) else {
                return;
            };
            let title = group::window_title(note, &frame, state);
            (frame, Contents::of(front, state), title)
        };
        let layer = frame.layer.window_layer(&self.capabilities);
        if self.layer.applied != Some(layer) {
            self.apply_layer(layer, false, window, cx);
        }
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title;
        }
        let is_rearranged = contents != self.contents;
        let is_shading = frame.shaded != self.applied_shaded;
        if is_rearranged {
            self.on_rearranged(contents, cx);
        }
        if is_shading {
            self.applied_shaded = frame.shaded;
            if frame.shaded {
                if self.editor.is_some() {
                    self.stop_editing(window, cx);
                }
                self.close_palette(window, cx);
                window.focus(&self.focus_handle, cx);
            } else {
                self.link_strip
                    .update(cx, |strip, cx| strip.show_over_title(false, cx));
            }
        }
        if is_rearranged || is_shading {
            let target = self.size_for(&frame, is_rearranged, window, cx);
            self.pending_unshade_height =
                (is_shading && !frame.shaded).then(|| f32::from(target.height));
            window.resize(target);
        }
        if is_rearranged {
            // A group that has just come about knows where the window was when that was
            // stored the last time.
            self.on_bounds_changed(window, cx);
        }
    }

    /// Others have joined this window or left it, or share it in another way.
    fn on_rearranged(&mut self, contents: Contents, cx: &mut Context<Self>) {
        let previous = std::mem::replace(&mut self.contents, contents);
        // The pointer cannot leave what is not there any more.
        TileLinks::shared(cx).update(cx, |links, cx| {
            for note in previous.notes {
                if !self.contents.notes.contains(&note) {
                    links.pointer_left(note, cx);
                }
            }
        });
        self.pending_geometry = None;
        self.scroll_to_front(cx);
    }

    /// The size for the window after `frame` has changed. If it `is_rearranged`, that is
    /// the stored one, as far as there is room for it below on the screen, and otherwise
    /// the window stays as wide as it is.
    fn size_for(
        &self,
        frame: &TileFrame,
        is_rearranged: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Size<Pixels> {
        let scale = self.app.read(cx).config().ui_scale;
        let stored = tile_window_size(frame.geometry, frame.shaded, scale);
        if !is_rearranged {
            let min_width = tile_unshaded_min_size(scale).width;
            return size(window.viewport_size().width.max(min_width), stored.height);
        }
        let bounds = window.window_bounds().get_bounds();
        let room = window
            .display(cx)
            .map(|display| display.visible_bounds().bottom() - bounds.top());
        let highest = room.map_or(stored.height, |room| room.max(bounds.size.height));
        size(stored.width, stored.height.min(highest))
    }

    /// Turns to another note in this window.
    fn show(&mut self, note_id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        if self.note_id == note_id {
            return;
        }
        // What they have written is saved, and the keys go to the window again.
        self.stop_editing(window, cx);
        self.close_palette(window, cx);
        self.note_id = note_id;
        self.link_strip
            .update(cx, |strip, cx| strip.set_note(note_id, window, cx));
        // The text that had the focus may be out of sight.
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Applies `layer` to the native window right after the current update:
    /// the native calls make the system message the window synchronously,
    /// which GPUI cannot handle mid-update (see `floret_platform::window_ext`).
    fn apply_layer(
        &mut self,
        layer: WindowLayer,
        is_retry: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Remembered before applying: retrying on every notification would
        // only repeat a failure. One retry waits for the next activation.
        self.layer.begin(layer);
        let hints = WindowHints {
            layer,
            // Tiles live on the desktop, not in the taskbar (where supported).
            skip_taskbar: self.capabilities.skip_taskbar,
            click_through: false,
        };
        cx.spawn_in(window, async move |this, cx| {
            let failed = |cx: &mut AsyncWindowContext| {
                this.update(cx, |this, _| this.layer.failed(layer, is_retry))
                    .ok();
            };
            let handle = match cx.update(|window, _| window_ext::raw_handle(window)) {
                Ok(Ok(handle)) => handle,
                Ok(Err(error)) => {
                    tracing::warn!(%error, ?layer, "tile window has no native handle");
                    failed(cx);
                    return;
                }
                Err(_) => return, // The window closed meanwhile.
            };
            // SAFETY: GPUI destroys windows only on this thread, inside
            // updates, and nothing runs between taking the handle above and
            // this call, so the window is still alive.
            if let Err(error) = unsafe { window_ext::apply_hints_to_raw_handle(handle, &hints) } {
                tracing::warn!(%error, ?layer, "tile window hints not applied");
                failed(cx);
            }
        })
        .detach();
    }

    /// Follows `AppConfig::tile_opacity`, and lets through more of what is behind while
    /// the window is dragged there. A translucent tile needs a transparent window and a
    /// Root that paints no opaque background.
    fn sync_opacity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opacity = self.app.read(cx).config().tile_opacity * self.dragged_opacity(cx);
        if is_translucent(opacity) == self.translucent {
            return;
        }
        self.translucent = is_translucent(opacity);
        window.set_background_appearance(background_appearance(opacity));
        self.restyle_root(window, cx);
    }

    /// Lets a translucent window show through the Root around this view,
    /// which otherwise paints an opaque theme background.
    fn restyle_root(&self, window: &mut Window, cx: &mut Context<Self>) {
        let translucent = self.translucent;
        // The Root does not exist yet while this view is being built, so
        // restyle it once the current update is over.
        window.defer(cx, move |window, cx| {
            let Some(Some(root)) = window.root::<Root>() else {
                return;
            };
            root.update(cx, |root, cx| {
                root.style().background = translucent.then(|| gpui_kit::transparent_black().into());
                cx.notify();
            });
        });
    }

    fn on_activation_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Activated through the native frame or the taskbar: nothing inside
        // has focus yet, so shortcuts would not reach the tile.
        if window.is_window_active() && window.focused(cx).is_none() {
            window.focus(&self.focus_handle, cx);
        }
        if let Some(layer) = self.layer.take_retry() {
            self.apply_layer(layer, true, window, cx);
        } else if REAPPLY_DESKTOP_LAYER_ON_BLUR
            && !window.is_window_active()
            && self.layer.applied == Some(WindowLayer::Desktop)
        {
            self.apply_layer(WindowLayer::Desktop, false, window, cx);
        }
    }

    fn on_app_event(
        &mut self,
        _: &Entity<AppState>,
        event: &AppEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            AppEvent::ConfigChanged => {
                self.sync_opacity(window, cx);
                self.fit_min_size(window, cx);
                // Locale changes rename "Untitled".
                self.window_title.clear();
                self.sync_window(window, cx);
                cx.notify();
            }
            AppEvent::Toast { message, is_error } if window.is_window_active() => {
                show_window_toast(message.clone(), *is_error, window, cx);
            }
            _ => {}
        }
    }

    /// Adjusts the tile for the current UI scale: shaded tiles track the
    /// scaled header height, while unshaded tiles grow to at least the scaled
    /// minimum size. The OS minimum is fixed when the window opens, so after
    /// zooming in a small tile could otherwise leave its header controls out
    /// of reach.
    fn fit_min_size(&self, window: &mut Window, cx: &App) {
        let scale = self.app.read(cx).config().ui_scale;
        let viewport = window.viewport_size();
        let fitted = fitted_tile_size(viewport, self.is_shaded(cx), scale);
        if needs_resize(viewport, fitted) {
            window.resize(fitted);
        }
    }

    // ----- Geometry ------------------------------------------------------

    fn on_bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(frame) = self.frame(window, cx) else {
            return;
        };
        let raw = window_geometry(window);
        let scale = self.app.read(cx).config().ui_scale;
        if let Some(target_height) = self.pending_unshade_height {
            let shaded_height = f32::from(shaded_tile_height(scale));
            if frame.shaded || unshade_resize_settled(raw.height, target_height, shaded_height) {
                self.pending_unshade_height = None;
            }
        }
        let geometry = persistable_geometry(&frame, raw, self.pending_unshade_height, scale);
        let collapsed = !frame.shaded
            && self.pending_unshade_height.is_none()
            && is_collapsed(raw.height, scale);
        self.pending_geometry = (frame.geometry != geometry).then_some((frame.unit, geometry));
        if self.pending_geometry.is_none() && !collapsed {
            self.save_geometry = None;
            return;
        }
        // Restarted by every change, so it runs once a drag has come to rest.
        self.save_geometry = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(GEOMETRY_SAVE_DELAY).await;
            this.update_in(cx, |this, window, cx| {
                this.flush_geometry(cx);
                this.enforce_min_size(window, cx);
            })
            .ok();
        }));
    }

    /// Rolls up or grows back a tile the user resized below its minimum. The
    /// OS lets them: it only knows the size of a rolled-up tile, at the UI scale
    /// the tile was opened with. Only called once the bounds have settled, so it
    /// does not fight the drag.
    fn enforce_min_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_unshade_height.is_some() {
            return;
        }
        let scale = self.app.read(cx).config().ui_scale;
        let height = window_geometry(window).height;
        if !self.is_shaded(cx) && reads_as_rolled_up(height, scale) {
            self.set_shaded(true, window, cx);
        } else {
            self.fit_min_size(window, cx);
        }
    }

    fn flush_geometry(&mut self, cx: &mut App) {
        self.save_geometry = None;
        let Some((unit, geometry)) = self.pending_geometry.take() else {
            return;
        };
        let note_id = self.note_id;
        self.app.update(cx, |state, cx| {
            // Not if the note has gone to another window since then.
            if state
                .tile_frame(note_id)
                .is_some_and(|frame| frame.unit == unit)
            {
                state.update_tile_geometry(note_id, geometry, cx);
            }
        });
    }

    /// Writes the bounds of the window now. What becomes of a window that notes join or
    /// leave starts out from those that are stored.
    fn save_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.on_bounds_changed(window, cx);
        self.flush_geometry(cx);
    }

    /// The user closed the window: keep its last position and edits, and
    /// stop reopening its tiles at launch.
    fn before_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_before_close(window, cx);
        if self.frame(window, cx).is_some() {
            let notes = self.members(cx);
            self.app
                .update(cx, |state, cx| state.close_tiles(&notes, cx));
        }
    }

    /// Writes the window's last position and any inline edits now.
    fn save_before_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_bounds(window, cx);
        self.flush_editor(cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.before_close(window, cx);
        window.remove_window();
    }

    // ----- Content -------------------------------------------------------

    #[cfg(test)]
    pub(super) fn is_editing(&self) -> bool {
        self.editor.is_some()
    }

    fn is_shaded(&self, cx: &App) -> bool {
        let frame = self.app.read(cx).tile_frame(self.note_id);
        frame.is_some_and(|frame| frame.shaded)
    }

    fn set_shaded(&mut self, shaded: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_shaded(cx) == shaded {
            return;
        }
        if shaded && self.editor.is_some() {
            self.stop_editing(window, cx);
        }
        // Persist current bounds before flipping the flag: shading records the
        // latest unshaded height, and unshading records any move or width
        // change made while rolled up (preserving its stored unshaded height).
        self.save_bounds(window, cx);
        let note_id = self.note_id;
        self.app
            .update(cx, |state, cx| state.set_tile_shaded(note_id, shaded, cx));
        self.sync_window(window, cx);
    }

    fn toggle_shaded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = !self.is_shaded(cx);
        self.set_shaded(next, window, cx);
    }

    /// Makes sure that the tile has a body to show something in, and tells whether it has.
    fn unroll(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.set_shaded(false, window, cx);
        self.set_collapsed(self.note_id, false, window, cx);
        !self.is_shaded(cx) && !self.is_collapsed(self.note_id, cx)
    }

    fn start_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() || !self.unroll(window, cx) {
            return;
        }
        let note_id = self.note_id;
        let editor = cx.new(|cx| {
            let mut pane = NoteEditorPane::new(Some(note_id), window, cx);
            pane.set_show_toolbar(false, cx);
            pane
        });
        editor.update(cx, |editor, cx| editor.focus(window, cx));
        self.editor = Some(editor);
        cx.notify();
    }

    fn stop_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_editor(cx);
        if self.editor.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    fn flush_editor(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |editor, cx| editor.flush(cx));
        }
    }

    fn toggle_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            self.stop_editing(window, cx);
        } else {
            self.start_editing(window, cx);
        }
    }

    fn is_edited(&self, note_id: NoteId) -> bool {
        self.editor.is_some() && self.note_id == note_id
    }

    fn on_body_mouse_down(
        &mut self,
        note_id: NoteId,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bring_to_front(note_id, window, cx);
        // Selectable text may keep the click to itself; the tile still
        // needs focus for its shortcuts.
        if !self.focus_handle.contains_focused(window, cx) {
            window.focus(&self.focus_handle, cx);
        }
        let double_click_edits = self.app.read(cx).config().tile_double_click_to_edit;
        if double_click_edits
            && event.button == MouseButton::Left
            && event.click_count == 2
            && self.editor.is_none()
        {
            self.start_editing(window, cx);
            // The text that is gone now would select a word, and take the focus for that.
            cx.stop_propagation();
        }
    }

    /// Lets the user choose a note to do something with.
    fn open_palette(
        &mut self,
        content: PaletteContent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette.is_some() || !self.unroll(window, cx) {
            return;
        }
        // So that what they are writing right now is saved with a link.
        self.flush_editor(cx);
        let palette = PaletteOverlay::open(content, window, cx, Self::on_palette_event);
        self.palette = Some(palette);
        cx.notify();
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = self.palette.take() {
            palette.return_focus(&self.focus_handle, window, cx);
            cx.notify();
        }
    }

    fn on_palette_event(
        &mut self,
        event: &CommandPaletteEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let content = self.palette.as_ref().map(|palette| palette.content(cx));
        self.close_palette(window, cx);
        let CommandPaletteEvent::SelectNote(chosen) = *event else {
            return;
        };
        match content {
            Some(PaletteContent::LinksOf(source)) => {
                let has_strip = self.app.read(cx).config().tile_links;
                toggle_link(source, chosen, !has_strip, cx);
            }
            Some(PaletteContent::JoinTile(host)) => self.join(host, chosen, window, cx),
            Some(PaletteContent::NotesAndCommands | PaletteContent::BoardNotes) | None => {}
        }
    }

    fn open_in_main(&mut self, note_id: NoteId, cx: &mut Context<Self>) {
        self.flush_editor(cx);
        self.app.update(cx, |state, cx| {
            state.set_active_note(Some(note_id), cx);
            state.want_active_note(cx);
            state.request(AppEvent::RequestOpenMain, cx);
        });
    }

    fn set_layer(&mut self, layer: TileLayer, cx: &mut Context<Self>) {
        let note_id = self.note_id;
        self.app
            .update(cx, |state, cx| state.set_tile_layer(note_id, layer, cx));
    }

    /// Applies `toggle` to the note's layer if this desktop supports
    /// `supported`, and explains why nothing happens otherwise.
    fn toggle_layer(
        &mut self,
        supported: bool,
        toggle: fn(TileLayer) -> TileLayer,
        cx: &mut Context<Self>,
    ) {
        if !supported {
            let message = tr_app(cx, AppText::TileLayersUnavailable);
            self.app
                .update(cx, |state, cx| state.toast(message, false, cx));
            return;
        }
        let Some(frame) = self.app.read(cx).tile_frame(self.note_id) else {
            return;
        };
        self.set_layer(toggle(frame.layer), cx);
    }

    // ----- Keyboard actions ----------------------------------------------

    fn on_edit_in_place(&mut self, _: &EditInPlace, window: &mut Window, cx: &mut Context<Self>) {
        self.start_editing(window, cx);
    }

    fn on_toggle_edit(
        &mut self,
        _: &ToggleEditInPlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_editing(window, cx);
    }

    /// Escape reaches the tile only after the editor's text field and find
    /// bar passed it on; while not editing it belongs to whoever is next, and as
    /// long as there is a palette to that.
    fn on_stop_editing(&mut self, _: &StopEditing, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() && self.palette.is_none() {
            self.stop_editing(window, cx);
        } else {
            cx.propagate();
        }
    }

    fn on_link_to_note(&mut self, _: &LinkToNote, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(PaletteContent::LinksOf(self.note_id), window, cx);
    }

    fn on_close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.close_note(self.note_id, window, cx);
    }

    fn on_open_in_main(&mut self, _: &OpenInMainWindow, _: &mut Window, cx: &mut Context<Self>) {
        self.open_in_main(self.note_id, cx);
    }

    fn on_toggle_shade(
        &mut self,
        _: &ToggleTileShade,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_shaded(window, cx);
    }

    fn on_toggle_on_top(&mut self, _: &ToggleAlwaysOnTop, _: &mut Window, cx: &mut Context<Self>) {
        let supported = self.capabilities.always_on_top;
        self.toggle_layer(supported, TileLayer::toggle_on_top, cx);
    }

    fn on_toggle_desktop(
        &mut self,
        _: &TogglePinToDesktop,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let supported = self.capabilities.desktop_layer;
        self.toggle_layer(supported, TileLayer::toggle_desktop, cx);
    }

    fn on_copy(&mut self, _: &CopyMarkdown, _: &mut Window, cx: &mut Context<Self>) {
        let text = match &self.editor {
            Some(editor) => editor.read(cx).text(cx),
            None => match self.app.read(cx).note(self.note_id) {
                Some(note) => note.body.clone().into(),
                None => return,
            },
        };
        note_actions::copy_text(&text, cx);
    }

    fn on_delete(&mut self, _: &DeleteActiveNote, window: &mut Window, cx: &mut Context<Self>) {
        note_actions::confirm_delete_note(self.note_id, window, cx);
    }

    fn on_set_color(&mut self, action: &SetNoteColor, _: &mut Window, cx: &mut Context<Self>) {
        let note_id = self.note_id;
        self.app
            .update(cx, |state, cx| state.set_note_color(note_id, action.0, cx));
    }

    fn on_more_opaque(&mut self, _: &IncreaseTileOpacity, _: &mut Window, cx: &mut Context<Self>) {
        step_opacity(1, cx);
    }

    fn on_less_opaque(&mut self, _: &DecreaseTileOpacity, _: &mut Window, cx: &mut Context<Self>) {
        step_opacity(-1, cx);
    }

    fn on_toggle_markdown(
        &mut self,
        _: &ToggleTileMarkdown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut config = self.app.read(cx).config().clone();
        config.tile_render_markdown.toggle();
        let message = tr_app(
            cx,
            if config.tile_render_markdown {
                AppText::TileMarkdownOn
            } else {
                AppText::TileMarkdownOff
            },
        );
        self.app.update(cx, |state, cx| {
            if state.save_config(&config, cx) {
                state.toast(message, false, cx);
            }
        });
    }

    // ----- Rendering -----------------------------------------------------

    /// The buttons for the layer of the window, as far as this desktop has layers.
    fn layer_tools(&self, layer: TileLayer, cx: &mut Context<Self>) -> Vec<Button> {
        let mut tools = Vec::new();
        if self.capabilities.always_on_top {
            let hint = ShortcutId::TileOnTop.hint(tr(cx, TextKey::AlwaysOnTop), cx);
            tools.push(
                tool("tile-on-top", Lucide::BringToFront, hint)
                    .selected(layer == TileLayer::AlwaysOnTop)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_layer(layer.toggle_on_top(), cx);
                    })),
            );
        }
        if self.capabilities.desktop_layer {
            let hint = ShortcutId::TileDesktop.hint(tr_app(cx, AppText::PinToDesktop), cx);
            tools.push(
                tool("tile-desktop", Lucide::SendToBack, hint)
                    .selected(layer == TileLayer::Desktop)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_layer(layer.toggle_desktop(), cx);
                    })),
            );
        }
        tools
    }

    /// The buttons to edit a note here and in the main window.
    fn note_tools(&self, note_id: NoteId, cx: &mut Context<Self>) -> [Button; 2] {
        let is_edited = self.is_edited(note_id);
        let (icon, hint) = if is_edited {
            let text = tr_app(cx, AppText::DoneEditing);
            (Lucide::Check, ShortcutId::TileStopEditing.hint(text, cx))
        } else {
            let text = tr_app(cx, AppText::EditInPlace);
            (Lucide::SquarePen, ShortcutId::TileToggleEdit.hint(text, cx))
        };
        let edit = tool("tile-edit", icon, hint)
            .selected(is_edited)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.bring_to_front(note_id, window, cx);
                this.toggle_editing(window, cx);
            }));
        let hint = ShortcutId::TileOpenMain.hint(tr_app(cx, AppText::OpenInMainWindow), cx);
        let open_main = tool("tile-open-main", Lucide::AppWindow, hint)
            .on_click(cx.listener(move |this, _, _, cx| this.open_in_main(note_id, cx)));
        [edit, open_main]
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

    fn render_header(
        &self,
        note: &Note,
        frame: &TileFrame,
        palette: &NotePalette,
        opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let note_id = note.id;
        let shaded = frame.shaded;
        let has_links = self.app.read(cx).config().tile_links;
        let is_stack = self.contents.layout == Some(GroupLayout::Stack);
        // The title is that of all notes, so nothing next to it is about just one.
        let is_about_all = group::names_all(self.contents.layout, shaded);

        let (width, rem) = (window.viewport_size().width, window.rem_size());
        let mut badges_width = 0.;
        let mut has_room = |badge_width: f32| {
            let fits = has_room_for_badges(badges_width + badge_width, width, rem);
            if fits {
                badges_width += badge_width;
            }
            fits
        };
        let progress = self
            .cards
            .get(&note_id)
            .map(|card| card.progress)
            .filter(|progress| progress.has_tasks() && !is_about_all && has_room(TASK_BADGE_WIDTH));
        let show_links = shaded && has_links && has_room(LINK_BADGE_WIDTH);
        let (link_badge, links) = if show_links {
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

        let controls = title_bar_controls().gap_0p5();
        let controls = if is_stack {
            controls.children(self.group_tools(GroupLayout::Stack, cx))
        } else {
            let palette_side = if shaded {
                PaletteSide::OverTitle
            } else {
                PaletteSide::Below
            };
            let target = ColorTarget::Note(note_id);
            let keys = ShortcutId::TileColor;
            controls.child(color_orb(
                target,
                note.color,
                keys,
                palette_side,
                window,
                cx,
            ))
        };
        let controls = controls
            .child(title_bar_separator(palette))
            .children(self.layer_tools(frame.layer, cx))
            .when(!is_stack, |this| {
                this.children(self.note_tools(note_id, cx))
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
                    .when_some(progress, |this, progress| {
                        this.child(task_progress_badge(progress, palette, true, cx))
                    })
                    .when_some(link_badge, |this, badge| {
                        this.child(div().occlude().text_color(palette.accent).child(badge))
                    })
                    .child(controls),
            )
    }

    fn render_body(&self, note: &Note, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(editor) = self.editor.as_ref().filter(|_| self.is_edited(note.id)) {
            return div()
                .size_full()
                .px_1()
                .child(editor.clone())
                .into_any_element();
        }
        let Some(card) = self
            .cards
            .get(&note.id)
            .filter(|_| !note.body.trim().is_empty())
        else {
            return empty_state(tr_app(cx, AppText::EmptyNote), cx).into_any_element();
        };
        let config = self.app.read(cx).config();
        let font_size = note_text_size(config);
        if config.tile_render_markdown {
            let note_id = note.id;
            // The text the clicked checkbox belongs to; see
            // `AppState::toggle_task_checkbox`.
            let shown = Arc::clone(card.text.source());
            let on_toggle: TaskToggleHandler = Arc::new(move |task_index, _, cx| {
                let state = FloretAppGlobal::state(cx);
                let shown = shown.to_string();
                state.update(cx, |state, cx| {
                    state.toggle_task_checkbox(note_id, task_index, shown, cx);
                });
            });
            card.text
                .view_in(&card.view, LinkPlace::Tile, Some(on_toggle), window, cx)
                .scrollable(true)
                .size_full()
                .px_3()
                .py_2()
                .text_size(font_size)
                .into_any_element()
        } else {
            div()
                .id("tile-text")
                .size_full()
                .px_3()
                .py_2()
                .overflow_y_scroll()
                .track_scroll(&card.source_scroll)
                .text_size(font_size)
                .child(SelectableText::new("tile-text-body", note.body.clone()))
                .into_any_element()
        }
    }

    /// Everything below the title bar: the note, on its own or behind its tab, or a stack.
    fn render_content(
        &self,
        notes: &[Note],
        front: &Note,
        palette: &NotePalette,
        opacity: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.contents.layout == Some(GroupLayout::Stack) {
            return self
                .render_stack(notes, opacity, window, cx)
                .into_any_element();
        }
        let note_id = front.id;
        let has_tabs = self.contents.layout.is_some();
        v_flex()
            .id("tile-content")
            .flex_1()
            .min_h_0()
            .when(has_tabs, |this| {
                this.child(self.render_tabs(notes, palette, opacity, cx))
            })
            .child(
                div()
                    .id("tile-body")
                    .debug_selector(|| "tile-body".into())
                    .flex_1()
                    .min_h_0()
                    .when(self.editor.is_none(), |this| {
                        this.capture_any_mouse_down(cx.listener(
                            move |this, event: &MouseDownEvent, window, cx| {
                                this.on_body_mouse_down(note_id, event, window, cx);
                            },
                        ))
                    })
                    .child(self.render_body(front, window, cx)),
            )
            .into_any_element()
    }
}

/// A button in a header.
fn tool(id: &'static str, icon: Lucide, tooltip: SharedString) -> Button {
    Button::new(id).icon(icon).ghost().xsmall().tooltip(tooltip)
}

impl Render for TileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_cards(cx);
        let state = self.app.read(cx);
        let notes: Vec<Note> = self
            .contents
            .notes
            .iter()
            .filter_map(|id| state.note(*id).cloned())
            .collect();
        let frame = state.tile_frame(self.note_id);
        let front = notes.iter().find(|note| note.id == self.note_id);
        let (Some(note), Some(frame)) = (front, frame) else {
            // Deleted: `AppState` is closing this window.
            return div().into_any_element();
        };
        let palette = note_palette_for(note.color, cx);
        let opacity = if self.translucent {
            self.app.read(cx).config().tile_opacity
        } else {
            1.0
        };
        let has_links = self.app.read(cx).config().tile_links;
        let mut key_context = KeyContext::default();
        key_context.add(TILE_CONTEXT);
        if self.editor.is_none() && self.palette.is_none() {
            key_context.add(TILE_VIEW_CONTEXT);
        }

        // In a stack every note is on its own paper, which must not lie on another one:
        // two of them let less through.
        let paper = palette.surface_bg.opacity(opacity);
        let is_stack = !frame.shaded && self.contents.layout == Some(GroupLayout::Stack);
        let on_paper = |element: AnyElement| {
            div()
                .flex_none()
                .when(is_stack, |this| this.bg(paper))
                .child(element)
        };
        let header = self.render_header(note, &frame, &palette, opacity, window, cx);

        v_flex()
            .id("tile")
            .key_context(key_context)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_edit_in_place))
            .on_action(cx.listener(Self::on_toggle_edit))
            .on_action(cx.listener(Self::on_stop_editing))
            .on_action(cx.listener(Self::on_close))
            .on_action(cx.listener(Self::on_open_in_main))
            .on_action(cx.listener(Self::on_toggle_shade))
            .on_action(cx.listener(Self::on_toggle_on_top))
            .on_action(cx.listener(Self::on_toggle_desktop))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_delete))
            .on_action(cx.listener(Self::on_set_color))
            .on_action(cx.listener(Self::on_more_opaque))
            .on_action(cx.listener(Self::on_less_opaque))
            .on_action(cx.listener(Self::on_toggle_markdown))
            .on_action(cx.listener(Self::on_link_to_note))
            .on_action(cx.listener(Self::on_join))
            .on_action(cx.listener(Self::on_detach))
            .on_action(cx.listener(Self::on_toggle_layout))
            .on_action(cx.listener(Self::on_show_next))
            .on_action(cx.listener(Self::on_show_previous))
            .on_action(cx.listener(Self::on_move_backward))
            .on_action(cx.listener(Self::on_move_forward))
            .on_action(cx.listener(Self::on_close_all))
            .size_full()
            .opacity(self.dragged_opacity(cx))
            .when(!is_stack, |this| this.bg(paper))
            .text_color(palette.foreground)
            .border_1()
            .border_color(palette.border)
            .when(self.capabilities.placement, |this| {
                this.capture_any_mouse_down(cx.listener(
                    |this, event: &MouseDownEvent, window, cx| {
                        if event.button == MouseButton::Left {
                            snap_after_drag(this.note_id, window, cx);
                            dock_after_drag(this.note_id, window, cx);
                        }
                    },
                ))
            })
            .child(on_paper(header.into_any_element()))
            .when(!frame.shaded, |this| {
                this.child(self.render_content(&notes, note, &palette, opacity, window, cx))
            })
            .when(has_links && !frame.shaded, |this| {
                this.child(on_paper(self.link_strip.clone().into_any_element()))
            })
            .when(has_links, |this| {
                this.child(hover_listeners(self.contents.notes.clone(), window, cx))
            })
            .children(link_frame(&notes, &palette, cx))
            .children(self.render_offer(&palette, cx))
            .when_some(self.contents.layout, |this, layout| {
                this.child(self.render_drag(layout, &palette, cx))
            })
            .children(self.palette.as_ref().map(PaletteOverlay::element))
            .into_any_element()
    }
}

/// Moves the (shared) tile opacity setting by `steps` keyboard steps and
/// shows the result, also when it is already at a limit.
fn step_opacity(steps: i32, cx: &mut App) {
    let state = FloretAppGlobal::state(cx);
    let mut config = state.read(cx).config().clone();
    config.tile_opacity = step_tile_opacity(config.tile_opacity, steps);
    let percent = (config.tile_opacity * 100.).round();
    let message = tr_app_fmt(cx, AppText::TileOpacityChanged, &[("percent", &percent)]);
    state.update(cx, |state, cx| {
        if state.save_config(&config, cx) {
            state.toast(message, false, cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::test_app::{TestApp, bounds, click, double_click, grant_resize, resize, view};

    #[gpui_kit::test]
    fn every_header_control_stays_in_the_window(cx: &mut TestAppContext) {
        let title = "A title that goes on and on. ".repeat(10);
        let app = TestApp::start(&[&format!("{title}\n- [ ] a task")], cx);
        let window = app.open_tile(app.notes[0], cx);
        let min = tile_unshaded_min_size(1.0);
        for width in [min.width, px(260.), px(320.), px(500.)] {
            resize(window, size(width, min.height), cx);
            let controls = bounds(window, "title-bar-controls", cx).expect("drawn");
            assert!(
                controls.left() >= px(0.) && controls.right() <= width,
                "{controls:?} in {width:?}"
            );
            // Counted by hand, so easily forgotten when a button is added. The
            // row ends 6 px before the window does.
            assert!(controls.size.width + px(6.) <= px(HEADER_CONTROLS_WIDTH));
        }
    }

    #[gpui_kit::test]
    fn a_tile_dragged_below_its_minimum_grows_back(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let window = app.open_tile(app.notes[0], cx);
        app.zoom(1.5, cx);
        // The OS only knows the minimum from when the tile opened.
        let os_min_width = tile_min_width(1.);
        resize(window, size(os_min_width, px(150.)), cx);
        app.wait(GEOMETRY_SAVE_DELAY, cx);
        assert_eq!(grant_resize(window, cx), tile_unshaded_min_size(1.5));

        cx.dispatch_action(window, ToggleTileShade);
        cx.run_until_parked();
        let rolled_up = grant_resize(window, cx);
        resize(window, size(os_min_width, rolled_up.height), cx);
        app.wait(GEOMETRY_SAVE_DELAY, cx);
        assert_eq!(grant_resize(window, cx), rolled_up);
    }

    #[gpui_kit::test]
    fn the_keys_work_after_the_text_had_the_focus(cx: &mut TestAppContext) {
        let app = TestApp::start(&["some text"], cx);
        let window = app.open_tile(app.notes[0], cx);
        resize(window, size(px(320.), px(240.)), cx);
        let body = bounds(window, "tile-body", cx).expect("drawn");
        click(window, body.origin + point(px(20.), px(16.)), cx);
        // Rolled up, the text is not there any more.
        for expected in [true, false] {
            cx.dispatch_action(window, ToggleTileShade);
            cx.run_until_parked();
            let is_shaded = app.state.read_with(cx, |state, _| {
                state.tile_frame(app.notes[0]).expect("the note").shaded
            });
            assert_eq!(is_shaded, expected);
        }
    }

    #[gpui_kit::test]
    fn a_double_click_lets_one_type(cx: &mut TestAppContext) {
        let app = TestApp::start(&["some text"], cx);
        let window = app.open_tile(app.notes[0], cx);
        resize(window, size(px(320.), px(240.)), cx);
        let body = bounds(window, "tile-body", cx).expect("drawn");
        double_click(window, body.center(), cx);
        let tile = view::<TileView>(window, cx);
        assert!(tile.read_with(cx, |tile, _| tile.is_editing()));
        cx.simulate_input(window, "typed ");
        cx.simulate_keystrokes(window, "escape");
        cx.run_until_parked();
        assert_eq!(app.body_on_disk(app.notes[0]), "typed some text");
        assert!(!tile.read_with(cx, |tile, _| tile.is_editing()));
    }

    #[test]
    fn a_tile_comes_back_to_the_display_it_was_on() {
        let bounds =
            |x, y, width, height| Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
        // The primary one, and another on its left.
        let displays = [
            bounds(0., 0., 2560., 1700.),
            bounds(-1920., 0., 1920., 1080.),
        ];
        let place = |saved| place_on_display(saved, px(34.), &displays);

        for (index, saved) in [
            (0, bounds(100., 100., 320., 240.)),
            (1, bounds(-1500., 200., 320., 240.)),
            // Over the edge between the two, most of it on the left or on the right.
            (1, bounds(-200., 200., 320., 240.)),
            (0, bounds(-100., 200., 320., 240.)),
            // A bit of it is below the screen.
            (0, bounds(100., 1600., 320., 180.)),
        ] {
            assert_eq!(place(saved), Some((index, saved)), "{saved:?}");
        }

        // More than half of it is below the screen, or beside it.
        let low = bounds(100., 1650., 320., 240.);
        assert_eq!(place(low), Some((0, bounds(100., 1579., 320., 240.))));
        let left = bounds(-2200., 100., 320., 240.);
        assert_eq!(place(left), Some((1, bounds(-2079., 100., 320., 240.))));

        // On a monitor that is gone, or with a header that cannot be reached.
        assert_eq!(place(bounds(3000., 100., 320., 240.)), None);
        assert_eq!(place(bounds(100., -100., 320., 240.)), None);
    }

    #[test]
    fn only_full_opacity_keeps_an_opaque_window() {
        assert!(!is_translucent(1.0));
        assert!(!is_translucent(0.999));
        assert!(is_translucent(0.9));
        assert!(is_translucent(0.4));
        assert_eq!(
            background_appearance(1.0),
            WindowBackgroundAppearance::Opaque
        );
        assert_eq!(
            background_appearance(0.6),
            WindowBackgroundAppearance::Transparent
        );
    }

    #[test]
    fn badges_need_room_beside_the_title() {
        let min = tile_min_width(1.0);
        let has_room = |width, rem| has_room_for_badges(TASK_BADGE_WIDTH, width, px(rem));
        assert!(!has_room(min, 16.));
        assert!(has_room(px(320.), 16.));
        // Bigger text needs a wider tile.
        assert!(!has_room(px(320.), 24.));
        // Beside the traffic lights of macOS, both badges need a wider tile than at first.
        let both = TASK_BADGE_WIDTH + LINK_BADGE_WIDTH;
        let at_first = NoteGeometry::default().width + TITLE_BAR_START_PADDING - 12.;
        assert!(has_room_for_badges(both, px(at_first), px(16.)));
    }

    #[test]
    fn tile_minimum_follows_the_ui_scale() {
        // The controls grow with the scale. The padding before the title (on
        // macOS the traffic lights) does not.
        let content = tile_min_width(1.0) - px(TITLE_BAR_START_PADDING);
        for scale in [0.75, 1.5, 2.0] {
            let width = px(TITLE_BAR_START_PADDING) + content * scale;
            assert_eq!(tile_min_width(scale), width);
            assert_eq!(tile_unshaded_min_size(scale), size(width, px(120.) * scale));
        }
        assert_eq!(
            tile_unshaded_min_size(f32::NAN),
            tile_unshaded_min_size(1.0)
        );

        // The OS window minimum allows shrinking down to the header bar so
        // rolling up a tile is never clamped by WM_GETMINMAXINFO.
        assert_eq!(tile_window_min_size(1.0).height, px(36.));
        assert_eq!(tile_window_min_size(1.5).height, px(53.));
        assert_eq!(tile_window_min_size(2.0).height, px(70.));
        assert_eq!(tile_window_min_size(0.75).height, px(27.5));
        assert_eq!(tile_window_min_size(1.5).width, tile_min_width(1.5));
        assert_eq!(tile_window_min_size(f32::NAN), tile_window_min_size(1.0));
    }

    #[test]
    fn shaded_geometry_preserves_unshaded_height_and_unshading_restores_it() {
        let mut frame = TileFrame {
            unit: TileUnit::Note(NoteId::new()),
            geometry: NoteGeometry {
                x: 10.0,
                y: 20.0,
                width: 400.0,
                height: 240.0,
            },
            layer: TileLayer::Normal,
            shaded: true,
        };

        // Opening a persisted shaded tile uses the header-bar height.
        assert_eq!(
            tile_window_size(frame.geometry, true, 1.0),
            size(px(400.), px(36.))
        );
        assert_eq!(
            tile_window_size(frame.geometry, true, 1.5),
            size(px(400.), px(53.))
        );

        // Moving and widening while shaded updates x, y, width and keeps the
        // unshaded height intact.
        let moved_shaded = NoteGeometry {
            x: 80.0,
            y: 120.0,
            width: 360.0,
            height: 36.0,
        };
        let saved = persistable_geometry(&frame, moved_shaded, None, 1.0);
        assert_eq!(
            saved,
            NoteGeometry {
                x: 80.0,
                y: 120.0,
                width: 360.0,
                height: 240.0,
            }
        );
        frame.geometry = saved;

        // Unshading restores the stored height (clamped to unshaded minimum).
        assert_eq!(unshaded_tile_height(frame.geometry.height, 1.0), px(240.));
        assert_eq!(
            tile_window_size(frame.geometry, false, 1.0),
            size(px(360.), px(240.))
        );
        assert_eq!(unshaded_tile_height(80.0, 1.0), px(120.));
        assert_eq!(unshaded_tile_height(80.0, 1.5), px(180.));

        // While the async unshade resize is still settling, a stale callback
        // at header height cannot clobber the restored height.
        frame.shaded = false;
        let shaded_h = f32::from(shaded_tile_height(1.0));
        assert!(!unshade_resize_settled(36.0, 240.0, shaded_h));
        assert_eq!(
            persistable_geometry(&frame, moved_shaded, Some(240.0), 1.0),
            NoteGeometry {
                x: 80.0,
                y: 120.0,
                width: 360.0,
                height: 240.0,
            }
        );
        assert!(unshade_resize_settled(240.0, 240.0, shaded_h));
        let expanded = NoteGeometry {
            x: 80.0,
            y: 120.0,
            width: 360.0,
            height: 280.0,
        };
        assert_eq!(persistable_geometry(&frame, expanded, None, 1.0), expanded);
    }

    #[test]
    fn a_collapsed_unshaded_tile_is_fixed_and_never_stored() {
        assert!(reads_as_rolled_up(36.0, 1.0));
        assert!(reads_as_rolled_up(78.0, 1.0));
        assert!(!reads_as_rolled_up(79.0, 1.0));
        assert!(is_collapsed(117.0, 1.0));
        // Rounding at fractional DPI is not a collapse.
        assert!(!is_collapsed(119.0, 1.0));
        assert!(!is_collapsed(120.0, 1.0));
        // The thresholds follow the UI scale.
        assert!(reads_as_rolled_up(53.0, 1.5));
        assert!(!reads_as_rolled_up(150.0, 1.5) && is_collapsed(150.0, 1.5));

        let frame = TileFrame {
            unit: TileUnit::Note(NoteId::new()),
            geometry: NoteGeometry {
                height: 240.0,
                ..NoteGeometry::default()
            },
            layer: TileLayer::Normal,
            shaded: false,
        };
        let squeezed = NoteGeometry {
            x: 5.0,
            y: 6.0,
            width: 320.0,
            height: 36.0,
        };
        assert_eq!(
            persistable_geometry(&frame, squeezed, None, 1.0),
            NoteGeometry {
                height: 240.0,
                ..squeezed
            }
        );
    }

    #[test]
    fn a_failed_layer_is_retried_once() {
        let mut layer = LayerState::default();
        assert_eq!(layer.take_retry(), None);

        layer.begin(WindowLayer::AlwaysOnTop);
        layer.failed(WindowLayer::AlwaysOnTop, false);
        assert_eq!(layer.take_retry(), Some(WindowLayer::AlwaysOnTop));
        layer.begin(WindowLayer::AlwaysOnTop);
        layer.failed(WindowLayer::AlwaysOnTop, true);
        assert_eq!(layer.take_retry(), None);

        // A late failure of a layer since replaced changes nothing.
        layer.begin(WindowLayer::Normal);
        layer.failed(WindowLayer::AlwaysOnTop, false);
        assert_eq!(layer.take_retry(), None);
    }

    #[test]
    fn fitted_tile_size_respects_shade_state_across_scale_changes() {
        // Shaded tiles follow the scaled header height on zoom in and zoom out,
        // never blowing up to the unshaded minimum height.
        assert_eq!(
            fitted_tile_size(size(px(400.), px(36.)), true, 1.5),
            size(px(400.), px(53.))
        );
        assert_eq!(
            fitted_tile_size(size(px(400.), px(53.)), true, 1.0),
            size(px(400.), px(36.))
        );
        assert_eq!(
            fitted_tile_size(size(px(220.), px(36.)), true, 1.5),
            size(tile_min_width(1.5), px(53.))
        );

        // Unshaded tiles grow to the scaled minimum without shrinking larger ones.
        assert_eq!(
            fitted_tile_size(size(px(220.), px(140.)), false, 1.5),
            size(tile_min_width(1.5), px(180.))
        );
        assert_eq!(
            fitted_tile_size(size(px(400.), px(300.)), false, 1.5),
            size(px(400.), px(300.))
        );

        // Sub-pixel rounding does not trigger spurious resizes.
        assert!(!needs_resize(
            size(px(300.), px(36.5)),
            size(px(300.), px(36.))
        ));
        assert!(needs_resize(
            size(px(300.), px(36.)),
            size(px(300.), px(39.4))
        ));
    }
}
