//! Quick-note windows: a small editor for jotting something down without
//! the main window (tray "New note", global shortcut, `Ctrl/Cmd+Shift+N`).
//!
//! The note is created up front and saved like any other note; the shared
//! editor pane brings auto-save, font size, indent width and image paste.
//! Closing the window or quitting flushes it and drops it again if nothing
//! was written, unless the user kept it on purpose (pinned it as a tile or
//! moved it to the main window).
//!
//! Several can be open. They are called after what is written in them, and none opens
//! right on top of another one.
//!
//! The one header row holds the note's color ([`color_orb`]) and category and
//! what can be done with the window. In a narrow window "Save & Close" shows
//! only its icon first, then the title is cut off, then the category: every
//! control stays in reach.
//!
//! Keyboard: the root carries [`QUICK_NOTE_CONTEXT`]; `Ctrl/Cmd+Enter`,
//! `Ctrl/Cmd+W` and Escape save and close (see [`crate::actions`]).

use floret_core::i18n::TextKey;
use floret_core::markdown::derive_title;
use floret_core::model::NoteId;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{self, Icon, Sizable as _, StyledExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, Render, SharedString, Size, Styled as _, Subscription,
    WeakEntity, Window, WindowBounds, WindowOptions, div, px,
};

use crate::actions::{
    CloseWindow, CopyMarkdown, DeleteActiveNote, OpenAsTile, OpenInMainWindow, QUICK_NOTE_CONTEXT,
    SetNoteColor, ShortcutId,
};
use crate::assets::Lucide;
use crate::state::{AppEvent, AppState, FloretAppGlobal, WindowSlot};
use crate::text::{AppText, tr, tr_app};
use crate::theme::{current_ui_scale, note_palette_for, ui_rems};
use crate::views::color_orb::{PaletteSide, color_orb};
use crate::views::color_palette::ColorTarget;
use crate::views::editor::{NoteEditorEvent, NoteEditorPane};
use crate::views::widgets::{
    show_window_toast, title_bar, title_bar_controls, title_bar_row, title_bar_separator,
};
use crate::views::window_place::{cascaded, window_geometry};
use crate::views::{
    LONG_TEXT, TITLE_BAR_START_PADDING, centered_window_options, note_actions, open_in_slot,
    rescaled_window_size,
};

/// The smallest window at 100 % UI scale.
const MIN_SIZE: Size<f32> = Size {
    width: 300.,
    height: 220.,
};
/// What the header holds at 100 % UI scale when the title and "Save & Close"
/// are spelled out next to a category of ordinary length.
const LABELED_HEADER_WIDTH: f32 = 380.;

/// Whether a window this wide spells out "Save & Close".
fn has_room_for_save_label(width: Pixels, rem: Pixels) -> bool {
    width >= px(TITLE_BAR_START_PADDING) + ui_rems(LABELED_HEADER_WIDTH).to_pixels(rem)
}

/// Opens a quick-note window for `note_id`, or for a new note when `None`.
pub fn open_quick_note_window(note_id: Option<NoteId>, cx: &mut App) {
    // It may be a quick note whose key was pressed. That window has to be out of use to
    // tell where it stands.
    cx.defer(move |cx| open(note_id, cx));
}

fn open(note_id: Option<NoteId>, cx: &mut App) {
    let state = FloretAppGlobal::state(cx);
    let note_id = match note_id {
        Some(id) => id,
        None => match state.update(cx, |state, cx| state.create_note(Some(""), None, cx)) {
            Some(id) => id,
            None => return, // Already toasted.
        },
    };
    let options = window_options(cx);
    open_in_slot(WindowSlot::QuickNote, options, cx, move |window, cx| {
        cx.new(|cx| QuickNoteView::new(note_id, window, cx))
    });
}

/// In the middle of the screen, or next to there if another quick note is in the way.
fn window_options(cx: &mut App) -> WindowOptions {
    let mut options = centered_window_options(440., 380., MIN_SIZE, cx);
    let state = FloretAppGlobal::state(cx);
    let windows = state.read(cx).windows.quick_note_windows.clone();
    let others: Vec<_> = windows
        .into_iter()
        .filter_map(|handle| {
            let bounds = handle.update(cx, |_, window, _| window.window_bounds().get_bounds());
            bounds.ok()
        })
        .collect();
    if let Some(WindowBounds::Windowed(bounds)) = &mut options.window_bounds
        && let Some(display) = cx.primary_display()
    {
        let screen = display.visible_bounds();
        *bounds = cascaded(*bounds, &others, screen, current_ui_scale(cx));
    }
    options
}

pub struct QuickNoteView {
    app: Entity<AppState>,
    note_id: NoteId,
    /// What the window is called: the first line of its text, as soon as there is one.
    title: SharedString,
    editor: Entity<NoteEditorPane>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for QuickNoteView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Saves pending edits, then drops the note if it is still empty, so an
/// abandoned quick note leaves nothing behind. A note shown as a tile stays
/// even when empty, and so does one whose text could not be saved yet. Runs on
/// window close and on app quit (quitting never asks windows whether they
/// should close).
fn finish(editor: &WeakEntity<NoteEditorPane>, note_id: NoteId, cx: &mut App) {
    editor
        .update(cx, |editor, cx| {
            editor.flush(cx);
            editor.hand_over_unsaved(cx);
        })
        .ok();
    let state = FloretAppGlobal::state(cx);
    let pinned_as_tile = state
        .read(cx)
        .note(note_id)
        .is_some_and(|note| note.tile_open);
    if !pinned_as_tile {
        state.update(cx, |state, cx| state.discard_note_if_blank(note_id, cx));
    }
}

impl QuickNoteView {
    fn new(note_id: NoteId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let app = FloretAppGlobal::state(cx);
        let editor = cx.new(|cx| {
            let mut pane = NoteEditorPane::new(Some(note_id), window, cx);
            pane.set_show_toolbar(false, cx);
            pane
        });
        // Focus once the window (and the Root around this view) is set up.
        let focus_target = editor.downgrade();
        window.defer(cx, move |window, cx| {
            focus_target
                .update(cx, |editor, cx| editor.focus(window, cx))
                .ok();
        });

        let editor_for_close = editor.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            finish(&editor_for_close, note_id, cx);
            true
        });
        let subscriptions = vec![
            cx.observe(&app, |_, _, cx| cx.notify()),
            cx.subscribe_in(&app, window, Self::on_app_event),
            cx.subscribe_in(&editor, window, |this, _, event, window, cx| {
                if matches!(event, NoteEditorEvent::TextChanged) {
                    this.sync_title(window, cx);
                }
            }),
            // Activated through the native frame or the taskbar with nothing
            // focused: type (and use shortcuts) right away.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() && window.focused(cx).is_none() {
                    this.editor
                        .update(cx, |editor, cx| editor.focus(window, cx));
                }
            }),
            cx.on_app_quit(|this, cx| {
                finish(&this.editor.downgrade(), this.note_id, cx);
                async {}
            }),
        ];
        let mut this = Self {
            app,
            note_id,
            title: SharedString::default(),
            editor,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        this.sync_title(window, cx);
        this
    }

    /// Calls the window what its note is called, so that several can be told apart.
    fn sync_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note) = self.app.read(cx).note(self.note_id) else {
            return;
        };
        let text = self.editor.read(cx).text(cx);
        // Reading a long text takes a while. What is saved of it will do then.
        let is_read = note.title_override.is_none() && text.len() <= LONG_TEXT;
        let title = is_read
            .then(|| derive_title(&text))
            .flatten()
            .unwrap_or_else(|| note.display_title(tr(cx, TextKey::QuickNote)));
        if self.title != title {
            window.set_window_title(&title);
            self.title = title.into();
            cx.notify();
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
                self.sync_title(window, cx);
                self.fit_min_size(window, cx);
            }
            // Discarded, deleted from another window or by another process: there is
            // nothing left to show or to write to.
            AppEvent::NotesChanged if self.app.read(cx).note(self.note_id).is_none() => {
                window.remove_window();
            }
            AppEvent::NotesChanged => self.sync_title(window, cx),
            AppEvent::Toast(toast) if window.is_window_active() => {
                show_window_toast(toast.clone(), window, cx);
            }
            _ => {}
        }
    }

    /// Grows the window to the minimum at the current UI scale. The OS knows
    /// only the one the window opened with, so after zooming in the header's
    /// controls could end up out of reach.
    fn fit_min_size(&self, window: &mut Window, cx: &App) {
        let scale = self.app.read(cx).config().ui_scale;
        let min = rescaled_window_size(MIN_SIZE, scale, window, cx);
        let viewport = window.viewport_size();
        let fitted = viewport.max(&min);
        if fitted != viewport {
            window.resize(fitted);
        }
    }

    /// "Save & Close": like closing the window.
    fn save_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        finish(&self.editor.downgrade(), self.note_id, cx);
        window.remove_window();
    }

    /// Closes the window without its note. What was written goes to the trash, once the
    /// user has confirmed that; the window follows then.
    fn discard(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.read(cx).text(cx).trim().is_empty() {
            finish(&self.editor.downgrade(), self.note_id, cx);
            window.remove_window();
        } else {
            note_actions::confirm_delete_notes(vec![self.note_id], window, cx);
        }
    }

    // The two hand-offs below open the next window directly rather than
    // through an `AppEvent`: events are delivered after this window is
    // gone, and the window lifecycle would see no window left and quit when
    // there is no tray icon.

    /// Hands the note to the main window, for which it is a new one then, and closes this
    /// one.
    fn open_in_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.flush(cx));
        let note_id = self.note_id;
        self.app
            .update(cx, |state, cx| state.select_new_note(note_id, cx));
        crate::views::main_window::open_or_focus_main_window(cx);
        window.remove_window();
    }

    /// Turns the quick note into a desktop tile in this window's place and
    /// closes this window.
    fn pin_as_tile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.flush(cx));
        let note_id = self.note_id;
        let geometry = window_geometry(window);
        self.app.update(cx, |state, cx| {
            state.update_tile_geometry(note_id, geometry, cx);
        });
        crate::views::tile::open_tile_window(note_id, cx);
        window.remove_window();
    }

    // ----- Keyboard actions ----------------------------------------------

    fn on_close(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        self.save_and_close(window, cx);
    }

    fn on_pin_as_tile(&mut self, _: &OpenAsTile, window: &mut Window, cx: &mut Context<Self>) {
        self.pin_as_tile(window, cx);
    }

    fn on_open_in_main(
        &mut self,
        _: &OpenInMainWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_in_main(window, cx);
    }

    fn on_copy(&mut self, _: &CopyMarkdown, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text(cx);
        note_actions::copy_text(&text, cx);
    }

    fn on_discard(&mut self, _: &DeleteActiveNote, window: &mut Window, cx: &mut Context<Self>) {
        self.discard(window, cx);
    }

    fn on_set_color(&mut self, action: &SetNoteColor, _: &mut Window, cx: &mut Context<Self>) {
        let note_id = self.note_id;
        self.app
            .update(cx, |state, cx| state.set_note_color(note_id, action.0, cx));
    }
}

impl Render for QuickNoteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(note) = self.app.read(cx).note(self.note_id).cloned() else {
            return div().size_full().into_any_element();
        };
        let palette = note_palette_for(note.color, cx);

        let tool = |id: &'static str, icon: Lucide, tooltip: SharedString| {
            Button::new(id).icon(icon).ghost().xsmall().tooltip(tooltip)
        };
        let show_save_label =
            has_room_for_save_label(window.viewport_size().width, window.rem_size());
        let target = ColorTarget::Note(self.note_id);
        let keys = ShortcutId::QuickNoteColor;
        let color = color_orb(target, note.color, keys, PaletteSide::Below, window, cx);

        let header = title_bar()
            .window_controls(false)
            .bg(palette.header_bg)
            .border_color(palette.border)
            .text_color(palette.foreground)
            .child(
                title_bar_row()
                    .pr_1p5()
                    .gap_2()
                    .child(
                        Icon::new(Lucide::Zap)
                            .flex_none()
                            .small()
                            .text_color(palette.accent),
                    )
                    .child(
                        div()
                            .flex_1()
                            // To drag the window by, however long the category.
                            .min_w(ui_rems(28.))
                            .truncate()
                            .text_sm()
                            .font_semibold()
                            .text_color(palette.accent)
                            .child(self.title.clone()),
                    )
                    .child(
                        title_bar_controls()
                            .flex_shrink_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(color)
                            .child(
                                note_actions::category_button(&note, component::Size::XSmall, cx)
                                    .max_w(ui_rems(140.)),
                            )
                            .child(title_bar_separator(&palette))
                            .child(
                                tool(
                                    "qn-tile",
                                    Lucide::StickyNote,
                                    ShortcutId::QuickNoteTile.hint(tr(cx, TextKey::PinAsTile), cx),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.pin_as_tile(window, cx);
                                    },
                                )),
                            )
                            .child(
                                tool(
                                    "qn-main",
                                    Lucide::AppWindow,
                                    ShortcutId::QuickNoteOpenMain
                                        .hint(tr_app(cx, AppText::OpenInMainWindow), cx),
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.open_in_main(window, cx);
                                    },
                                )),
                            )
                            .child(
                                tool(
                                    "qn-discard",
                                    Lucide::Trash,
                                    ShortcutId::QuickNoteDiscard
                                        .hint(tr_app(cx, AppText::DiscardNote), cx),
                                )
                                .debug_selector(|| "qn-discard".into())
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.discard(window, cx);
                                    },
                                )),
                            )
                            .child(
                                tool(
                                    "qn-save-close",
                                    Lucide::Save,
                                    ShortcutId::QuickNoteClose
                                        .hint(tr_app(cx, AppText::SaveAndClose), cx),
                                )
                                .when(show_save_label, |this| {
                                    this.label(tr_app(cx, AppText::SaveAndClose))
                                })
                                .debug_selector(|| "qn-save-close".into())
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.save_and_close(window, cx);
                                    },
                                )),
                            ),
                    ),
            );

        v_flex()
            .id("quick-note")
            .key_context(QUICK_NOTE_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::on_close))
            .on_action(cx.listener(Self::on_pin_as_tile))
            .on_action(cx.listener(Self::on_open_in_main))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_discard))
            .on_action(cx.listener(Self::on_set_color))
            .size_full()
            .bg(palette.surface_bg)
            .text_color(palette.foreground)
            .child(header)
            .child(div().flex_1().min_h_0().px_1().child(self.editor.clone()))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use floret_core::storage::NoteStore as _;
    use gpui_kit::base::test_support;
    use gpui_kit::{AnyWindowHandle, TestAppContext, VisualTestContext, size};

    use super::*;
    use crate::state::SAVE_RETRY_DELAY;
    use crate::test_app::{TestApp, bounds, click, close, grant_resize, press, resize, view};

    fn open(app: &TestApp, cx: &mut TestAppContext) -> (AnyWindowHandle, NoteId) {
        cx.update(|cx| open_quick_note_window(None, cx));
        cx.run_until_parked();
        let window = app
            .state
            .read_with(cx, |state, _| state.windows.quick_note_windows[0]);
        let note = view::<QuickNoteView>(window, cx).read_with(cx, |view, _| view.note_id);
        (window, note)
    }

    #[gpui_kit::test]
    fn a_quick_note_is_kept_only_if_something_was_written(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        let (window, blank) = open(&app, cx);
        cx.dispatch_action(window, CloseWindow);
        cx.run_until_parked();
        assert!(app.other_process().load(blank).is_err(), "nothing written");

        let (window, written) = open(&app, cx);
        cx.simulate_input(window, "milk");
        cx.dispatch_action(window, CloseWindow);
        cx.run_until_parked();
        assert_eq!(app.body_on_disk(written), "milk");
    }

    #[gpui_kit::test]
    fn several_quick_notes_can_be_told_apart(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        let (first, _) = open(&app, cx);
        let name = |window: AnyWindowHandle, cx: &mut TestAppContext| {
            view::<QuickNoteView>(window, cx).read_with(cx, |view, _| view.title.clone())
        };
        assert_eq!(name(first, cx), "Quick Note");
        // From its own window: that one tells where it is, too.
        cx.dispatch_action(first, crate::actions::QuickNote);
        cx.run_until_parked();
        cx.dispatch_action(first, crate::actions::QuickNote);
        cx.run_until_parked();
        let windows = app
            .state
            .read_with(cx, |state, _| state.windows.quick_note_windows.clone());
        assert_eq!(windows.len(), 3);
        let places = windows.iter().map(|handle| {
            let bounds = handle.update(cx, |_, window, _| window.window_bounds().get_bounds());
            bounds.expect("the window is open").origin
        });
        let places: Vec<_> = places.collect();
        for (index, place) in places.iter().enumerate() {
            assert!(!places[..index].contains(place), "{places:?}");
        }

        // By the first line that they have now, not just once it is saved.
        cx.simulate_input(first, "# milk");
        assert_eq!(name(first, cx), "milk");
        cx.simulate_keystrokes(first, "enter");
        cx.simulate_input(first, "and eggs");
        assert_eq!(name(first, cx), "milk");
        let title = VisualTestContext::from_window(first, cx).window_title();
        assert_eq!(title.as_deref(), Some("milk"));
        assert_eq!(name(windows[1], cx), "Quick Note");
        for window in windows {
            close(window, cx);
        }
    }

    #[gpui_kit::test]
    fn a_quick_note_can_be_discarded(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        let discard = |window, cx: &mut TestAppContext| {
            let button = bounds(window, "qn-discard", cx).expect("drawn");
            click(window, button.center(), cx);
        };
        let is_open = |cx: &mut TestAppContext| {
            let windows = |state: &AppState| !state.windows.quick_note_windows.is_empty();
            app.state.read_with(cx, |state, _| windows(state))
        };
        // Without a question if there is nothing in it.
        let (window, blank) = open(&app, cx);
        discard(window, cx);
        assert!(!is_open(cx));
        app.other_process().load(blank).unwrap_err();

        let (window, written) = open(&app, cx);
        cx.simulate_input(window, "milk");
        discard(window, cx);
        cx.simulate_keystrokes(window, "escape");
        assert!(is_open(cx), "that was just the question");
        assert_eq!(app.body_on_disk(written), "milk");
        // Until it has faded out, it keeps clicks off what is behind it.
        app.wait(Duration::from_secs(1), cx);
        discard(window, cx);
        press(window, "enter", cx);
        cx.run_until_parked();
        assert!(!is_open(cx));
        app.other_process().load(written).unwrap_err();
    }

    #[gpui_kit::test]
    fn a_quick_note_that_cannot_be_saved_yet_is_not_discarded(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        let (window, note) = open(&app, cx);
        cx.simulate_input(window, "milk");
        app.refuse_saves(true, cx);
        cx.dispatch_action(window, CloseWindow);
        cx.run_until_parked();
        app.refuse_saves(false, cx);
        app.wait(SAVE_RETRY_DELAY, cx);
        assert_eq!(app.body_on_disk(note), "milk");
    }

    #[gpui_kit::test]
    fn every_header_control_stays_in_the_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        let (window, note) = open(&app, cx);
        app.state.update(cx, |state, cx| {
            state.file_notes(&[note], &"long category ".repeat(4), cx);
        });
        for width in [px(MIN_SIZE.width), px(360.), px(440.)] {
            resize(window, size(width, px(MIN_SIZE.height)), cx);
            let category = bounds(window, "note-category", cx).expect("drawn");
            let last = bounds(window, "qn-save-close", cx).expect("drawn");
            assert!(category.right() < last.left(), "{category:?} {last:?}");
            assert!(last.right() <= width, "{last:?} in {width:?}");
        }

        // Zooming in makes room for the bigger controls.
        resize(window, size(px(MIN_SIZE.width), px(MIN_SIZE.height)), cx);
        app.zoom(2., cx);
        let asked_for = grant_resize(window, cx);
        let last = bounds(window, "qn-save-close", cx).expect("drawn");
        assert!(last.size.width > px(30.), "zoomed: {last:?}");
        assert!(last.right() <= asked_for.width, "{last:?} in {asked_for:?}");
    }

    #[test]
    fn save_and_close_is_spelled_out_only_with_room_beside_the_title() {
        let rem = px(16.);
        assert!(!has_room_for_save_label(px(MIN_SIZE.width), rem));
        assert!(has_room_for_save_label(px(480.), rem));
        // Bigger text needs a wider window.
        assert!(!has_room_for_save_label(px(480.), px(24.)));
    }

    #[gpui_kit::test]
    fn a_long_category_menu_stays_in_the_window(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        app.state.update(cx, |state, cx| {
            for i in 0..14 {
                let name = format!("Category {i}");
                state.create_category(&name, cx).expect("a category");
            }
        });
        let (window, _) = open(&app, cx);
        for height in [px(MIN_SIZE.height), px(380.)] {
            resize(window, size(px(440.), height), cx);
            let button = bounds(window, "note-category", cx).expect("drawn");
            click(window, button.center(), cx);
            let menu = cx
                .update_window(window, |_, window, _| {
                    test_support::find(window, &[], &"popup-menu".into())
                })
                .expect("window")
                .expect("open")
                .bounds();
            assert!(
                menu.top() >= px(0.) && menu.bottom() <= height,
                "{menu:?} in {height:?}"
            );
            cx.simulate_keystrokes(window, "escape");
        }
    }

    #[gpui_kit::test]
    fn a_note_is_filed_under_a_category_named_on_the_spot(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        let (window, note) = open(&app, cx);
        cx.simulate_input(window, "milk");
        let category = |cx: &mut TestAppContext| {
            app.state.read_with(cx, |state, _| {
                state.note(note).expect("the note").category.clone()
            })
        };
        // "New Category…" is the last entry of the menu.
        let name_category = |cx: &mut TestAppContext| {
            let button = bounds(window, "note-category", cx).expect("drawn");
            click(window, button.center(), cx);
            cx.simulate_keystrokes(window, "up enter");
        };

        // Escape leaves the dialog, not the note.
        name_category(cx);
        cx.simulate_input(window, "Recipes");
        cx.simulate_keystrokes(window, "escape");
        assert_eq!(category(cx), "");
        assert!(bounds(window, "note-category", cx).is_some(), "still open");

        name_category(cx);
        cx.simulate_input(window, "Recipes");
        cx.simulate_keystrokes(window, "enter");
        assert_eq!(category(cx), "Recipes");
        // It outlives its last note, like one created in the sidebar.
        app.state.update(cx, |state, cx| {
            state.file_notes(&[note], "", cx);
            assert_eq!(state.categories()[0].as_str(), "Recipes");
        });

        // Typing goes on where it stopped.
        cx.simulate_input(window, " and eggs");
        cx.simulate_keystrokes(window, "escape");
        app.state.read_with(cx, |state, _| {
            assert!(state.windows.quick_note_windows.is_empty());
        });
        assert_eq!(app.body_on_disk(note), "milk and eggs");
    }

    #[gpui_kit::test]
    fn the_window_closes_when_its_note_is_deleted(cx: &mut TestAppContext) {
        let app = TestApp::start(&["existing"], cx);
        let main = app.open_main(cx);
        let (_, note) = open(&app, cx);
        app.delete_elsewhere(note, cx);
        app.state.read_with(cx, |state, _| {
            assert!(state.windows.quick_note_windows.is_empty());
        });
        close(main, cx);
    }
}
