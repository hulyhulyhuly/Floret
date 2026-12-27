//! The shortcuts in the settings, and how the user gives a command other keys.
//!
//! The row of a command has a button for each of its key combinations. A click on it waits
//! for the next one that is pressed, which takes its place; the plus adds one (a global
//! shortcut has only one), and the cross takes one away. Of a series only the modifiers
//! can be chosen, for all its keys at once. [`crate::keymap`] knows which keys are possible,
//! and what has them already: then the row says so, and offers to take them.
//!
//! A global shortcut is registered with the OS before it is saved: if that fails (another
//! app owns it), the working shortcut stays and the error shows inline. A configured
//! shortcut the OS refused earlier (at startup) is marked in its row and retried when it is
//! recorded again.
//!
//! While recording, the window's keystrokes are intercepted: GPUI dispatches
//! key bindings before key listeners, so a listener would never see a
//! combination the app binds (`Ctrl+Q` would quit instead).

use std::borrow::Cow;

use floret_core::config::HotkeyConfig;
use floret_core::i18n::TextKey;
use floret_platform::PlatformError;
use floret_platform::hotkey::HotkeyAction;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Axis, Context, Div, Entity, FocusHandle,
    InteractiveElement as _, IntoElement as _, Keystroke, ParentElement as _, SharedString,
    Styled as _, Subscription, Window, div,
};

use crate::accelerators::{AcceleratorError, accelerator_for, keystroke_for};
use crate::assets::Lucide;
use crate::keycaps::{host_os, key_caps, keystroke_text};
use crate::keymap::{self, Command, Contested, Key, Refusal, keys_of};
use crate::platform_runtime::{
    apply_hotkeys, configured_hotkey, hotkey_registered, rebind_hotkey, resume_hotkeys,
    suspend_hotkeys,
};
use crate::state::FloretAppGlobal;
use crate::text::{AppText, tr, tr_app, tr_app_fmt};
use crate::theme::ui_rems;
use crate::views::widgets::{key_cap, keystroke_caps};

/// How many key combinations a command can have. A row has no room for more.
const MAX_KEYS: usize = 4;

/// Of a series with more keys, only the first and the last are shown.
const MAX_SHOWN_OF_SERIES: usize = 4;

impl Command {
    pub fn label(self, cx: &App) -> &'static str {
        match self {
            Self::Global(action) => tr(
                cx,
                match action {
                    HotkeyAction::NewNote => TextKey::ShortcutNewNote,
                    HotkeyAction::ToggleNotes => TextKey::ShortcutToggleNotes,
                    HotkeyAction::ToggleMain => TextKey::ShortcutToggleMain,
                },
            ),
            Self::InApp(id) => id.shortcut().label.text(cx),
        }
    }

    /// The heading under which it is listed. Commands of several windows have the same label.
    fn place(self, cx: &App) -> &'static str {
        match self {
            Self::Global(_) => tr_app(cx, AppText::GlobalShortcuts),
            Self::InApp(id) => id.shortcut().scope.group().title(cx),
        }
    }

    /// The keys it has, as the settings file has them.
    fn keys(self, cx: &App) -> Vec<String> {
        match self {
            Self::Global(action) => {
                let config = FloretAppGlobal::state(cx).read(cx).config();
                let accelerator = configured_hotkey(&config.hotkeys, action);
                accelerator.map(str::to_owned).into_iter().collect()
            }
            Self::InApp(id) => keys_of(id, cx).iter().map(|key| key.text.clone()).collect(),
        }
    }

    /// Its keys in the words of the rows, for a search that asks what a key does.
    pub fn keys_in_words(self, cx: &App) -> Vec<String> {
        let in_words = |keystroke: &Keystroke| keystroke_text(keystroke, host_os(cx));
        match self {
            Self::Global(_) => {
                let keys = self.keys(cx);
                let keystrokes = keys.iter().filter_map(|keys| keystroke_for(keys));
                keystrokes.map(|keystroke| in_words(&keystroke)).collect()
            }
            Self::InApp(id) => {
                let keys = keys_of(id, cx).iter();
                keys.map(|key| in_words(&key.keystroke)).collect()
            }
        }
    }

    /// What there is to press, one for each of its buttons.
    fn caps(self, cx: &App) -> Vec<Div> {
        match self {
            Self::Global(_) => {
                let accelerators = self.keys(cx).into_iter();
                accelerators
                    .map(|accelerator| match keystroke_for(&accelerator) {
                        Some(keystroke) => keystroke_caps(&keystroke, cx),
                        // Written by hand, with a key that only the OS knows.
                        None => h_flex().child(key_cap(accelerator, cx)),
                    })
                    .collect()
            }
            Self::InApp(id) => match keys_of(id, cx) {
                [first, others @ ..] if id.shortcut().series => {
                    // The modifiers are those of the first one.
                    let row = keystroke_caps(&first.keystroke, cx);
                    let last_cap = |key: &Key| {
                        let cap = key_caps(&key.keystroke, host_os(cx)).pop();
                        cap.map(|cap| key_cap(cap, cx))
                    };
                    let row = if others.len() < MAX_SHOWN_OF_SERIES {
                        row.children(others.iter().filter_map(last_cap))
                    } else {
                        let to = div().text_xs().child("–");
                        row.child(to.text_color(cx.theme().muted_foreground))
                            .children(others.last().and_then(last_cap))
                    };
                    vec![row]
                }
                keys => keys
                    .iter()
                    .map(|key| keystroke_caps(&key.keystroke, cx))
                    .collect(),
            },
        }
    }

    /// Whether it has as many keys as it can.
    fn is_full(self, count: usize) -> bool {
        match self {
            Self::InApp(id) if !id.shortcut().series => count >= MAX_KEYS,
            _ => count > 0,
        }
    }
}

/// What a keystroke means while a shortcut is recorded.
#[derive(Debug, PartialEq, Eq)]
enum Recorded {
    /// Escape alone: stop and keep the current shortcut.
    Cancel,
    /// A modifier released on its own, which GPUI also reports as a keystroke:
    /// keep listening.
    Ignore,
    /// The keys for the command, as the settings file has them.
    Keys(Vec<String>),
    /// Explain why the combination will not do and keep listening.
    Reject(AppText),
}

fn record_keystroke(command: Command, keystroke: &Keystroke, cx: &App) -> Recorded {
    if keystroke.is_modifier_key() {
        return Recorded::Ignore;
    }
    if keystroke.key == "escape" && !keystroke.modifiers.modified() {
        return Recorded::Cancel;
    }
    match command {
        Command::Global(_) => match accelerator_for(keystroke) {
            Ok(accelerator) => Recorded::Keys(vec![accelerator]),
            Err(AcceleratorError::NeedsModifier) => {
                Recorded::Reject(AppText::ShortcutNeedsModifier)
            }
            Err(AcceleratorError::UnsupportedKey) => {
                Recorded::Reject(AppText::ShortcutUnsupportedKey)
            }
        },
        Command::InApp(id) => match keymap::keys_from(id, keystroke, cx) {
            Ok(keys) => Recorded::Keys(keys),
            Err(Refusal::NeedsModifier) => Recorded::Reject(AppText::ShortcutNeedsModifier),
            Err(Refusal::UsedInTextFields) => Recorded::Reject(AppText::ShortcutUsedInTextFields),
            Err(Refusal::NotInSeries) => Recorded::Reject(AppText::ShortcutNotInSeries),
        },
    }
}

struct Recording {
    command: Command,
    /// Which of its keys is replaced. One more is added if it has not as many.
    slot: usize,
    _interceptor: Subscription,
}

/// What the row of a command says about the last thing the user tried.
struct Notice {
    command: Command,
    text: SharedString,
    /// Keys that something else has, for the user to say whether to take them.
    wanted: Option<Vec<String>>,
}

/// Changes shortcuts, one at a time, and draws the rows for that.
pub struct ShortcutEditor {
    /// Of the recorder. Afterwards the row keeps it, so that Tab goes on from there.
    focus_handle: FocusHandle,
    last_recorded: Option<Command>,
    recording: Option<Recording>,
    notice: Option<Notice>,
    /// The global shortcuts that the OS does not hold. Kept across recordings,
    /// during which every shortcut is suspended and the state is unknown.
    unregistered: Vec<HotkeyAction>,
    _subscriptions: [Subscription; 3],
}

impl ShortcutEditor {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let focus_handle = cx.focus_handle();
            let subscriptions = [
                // Moving focus away cancels a recording.
                cx.on_blur(&focus_handle, window, |this: &mut Self, _, cx| {
                    this.stop_recording(cx);
                }),
                // So does switching to another window, which keeps focus here.
                cx.observe_window_activation(window, |this, window, cx| {
                    if !window.is_window_active() {
                        this.stop_recording(cx);
                    }
                }),
                // And closing Settings mid-recording.
                cx.on_release(|this, cx| {
                    if this.recording.take().is_some() {
                        resume_hotkeys(cx);
                    }
                }),
            ];
            Self {
                focus_handle,
                last_recorded: None,
                recording: None,
                notice: None,
                unregistered: Vec::new(),
                _subscriptions: subscriptions,
            }
        })
    }

    /// Waits for the keys to put at `slot` among those of `command`.
    fn start_recording(
        &mut self,
        command: Command,
        slot: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss(cx);
        // Floret's own shortcuts would fire instead of being recorded.
        suspend_hotkeys(cx);
        let this = cx.weak_entity();
        let recorder_window = window.window_handle();
        let interceptor = cx.intercept_keystrokes(move |event, window, cx| {
            // Interceptors see the keystrokes of every window.
            if window.window_handle() != recorder_window {
                return;
            }
            this.update(cx, |this, cx| {
                this.on_keystroke(&event.keystroke, window, cx);
            })
            .ok();
        });
        self.recording = Some(Recording {
            command,
            slot,
            _interceptor: interceptor,
        });
        self.last_recorded = Some(command);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            resume_hotkeys(cx);
            cx.notify();
        }
    }

    /// Leaves everything as it is.
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        if self.notice.take().is_some() {
            cx.notify();
        }
    }

    fn on_keystroke(&mut self, keystroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&Recording { command, slot, .. }) = self.recording.as_ref() else {
            return;
        };
        // Never swallow keys meant for something else.
        if !self.focus_handle.is_focused(window) {
            self.stop_recording(cx);
            return;
        }
        // Keys belong to the recorder, not to app bindings.
        cx.stop_propagation();
        match record_keystroke(command, keystroke, cx) {
            Recorded::Ignore => {}
            Recorded::Cancel => self.dismiss(cx),
            Recorded::Keys(recorded) => {
                let keys = match command {
                    Command::InApp(id) if !id.shortcut().series => {
                        let mut keys = command.keys(cx);
                        let end = keys.len().min(slot + 1);
                        keys.splice(slot.min(end)..end, recorded);
                        keys
                    }
                    _ => recorded,
                };
                self.choose(command, keys, false, cx);
            }
            Recorded::Reject(reason) => {
                self.notice = Some(Notice {
                    command,
                    text: rejection(command, reason, cx),
                    wanted: None,
                });
                cx.notify();
            }
        }
    }

    /// Gives `command` these keys and saves that. If something else has one of them, the row
    /// asks first, unless the user has said already that they `may_be_taken`.
    fn choose(
        &mut self,
        command: Command,
        keys: Vec<String>,
        may_be_taken: bool,
        cx: &mut Context<Self>,
    ) {
        // Restores the configured global shortcuts, so that the change below replaces
        // a registered one transactionally.
        self.dismiss(cx);
        cx.notify();
        let state = FloretAppGlobal::state(cx);
        let old = state.read(cx).config().clone();
        let mut contested = keymap::contested(command, &keys, &old, cx);
        // Nothing is said about commands that the settings do not list.
        contested.retain(|contested| match contested.by {
            Command::Global(_) => true,
            Command::InApp(id) => id.shortcut().is_available(old.board_view),
        });
        if !contested.is_empty() && !may_be_taken {
            self.notice = Some(Notice {
                command,
                text: in_use(&contested, cx).into(),
                wanted: Some(keys),
            });
            return;
        }
        let mut config = old.clone();
        keymap::assign(command, keys, &mut config, cx);
        // Register first: a combination the OS refuses leaves the working shortcut in
        // place and nothing is saved. An unchanged one is registered, too: the OS may have
        // refused it at startup, and recording it again retries.
        if let Command::Global(action) = command
            && let Err(error) = register(action, &old.hotkeys, &config.hotkeys, cx)
        {
            self.notice = Some(Notice {
                command,
                text: tr_app_fmt(cx, AppText::ShortcutRejected, &[("error", &error)]).into(),
                wanted: None,
            });
            return;
        }
        if config == old {
            return;
        }
        let message = tr_app(cx, AppText::ShortcutSaved);
        let is_saved = state.update(cx, |state, cx| {
            let is_saved = state.save_config(&config, cx);
            if is_saved && matches!(command, Command::Global(_)) {
                state.toast(message, false, cx);
            }
            is_saved
        });
        if !is_saved {
            // The failure was toasted; keep the OS in step with the file.
            apply_hotkeys(&old.hotkeys, cx);
        }
    }

    fn remove(&mut self, command: Command, slot: usize, cx: &mut Context<Self>) {
        let mut keys = command.keys(cx);
        match command {
            Command::InApp(id) if !id.shortcut().series && slot < keys.len() => {
                keys.remove(slot);
            }
            _ => keys.clear(),
        }
        self.choose(command, keys, false, cx);
    }

    // ----- Rows ----------------------------------------------------------

    /// The keys of `command` and what can be done with them. They end at the right, or begin at
    /// the left if they are below the label because the window is narrow.
    pub fn render_row(
        &mut self,
        command: Command,
        layout: Axis,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let caps = command.caps(cx);
        let count = caps.len();
        let recording = self
            .recording
            .as_ref()
            .filter(|recording| recording.command == command)
            .map(|recording| recording.slot);
        let problem = self.registration_problem(command, recording.is_some(), cx);
        let notice = self
            .notice
            .as_ref()
            .filter(|notice| notice.command == command);
        let is_changed = {
            let config = FloretAppGlobal::state(cx).read(cx).config();
            keymap::is_changed(command, config, cx)
        };

        let mut row = h_flex().flex_wrap().items_center().gap_1();
        if layout == Axis::Horizontal {
            row = row.justify_end();
        }
        for (slot, caps) in caps.into_iter().enumerate() {
            row = if recording == Some(slot) {
                row.child(self.recorder(window, cx))
            } else {
                row.child(Self::keys_button(command, slot, caps, cx))
            };
        }
        if recording.is_some_and(|slot| slot >= count) {
            row = row.child(self.recorder(window, cx));
        } else if count == 0 {
            row = row.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr(cx, TextKey::ShortcutDisabled)),
            );
        }
        // The last two always take their room, so that all rows end alike.
        let place = || div().flex_none().size(ui_rems(20.));
        let muted = cx.theme().muted_foreground;
        let row = row
            .child(place().when(!command.is_full(count), |place| {
                place.child(
                    Button::new("add")
                        .icon(Icon::new(Lucide::Plus).text_color(muted))
                        .ghost()
                        .xsmall()
                        .tooltip(tr_app(cx, AppText::ShortcutAdd))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.start_recording(command, count, window, cx);
                        })),
                )
            }))
            .child(place().when(is_changed, |place| {
                place.child(
                    Button::new("reset")
                        .icon(Lucide::RotateCcw)
                        .ghost()
                        .xsmall()
                        .tooltip(tr(cx, TextKey::ResetToDefault))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose(command, keymap::default_keys(command), false, cx);
                        })),
                )
            }));

        let is_active = recording.is_some() || notice.is_some();
        let take = notice.and_then(|notice| Self::take_button(notice, cx));
        let name = match command {
            Command::Global(action) => format!("shortcut-{action:?}"),
            Command::InApp(id) => format!("shortcut-{}", id.name()),
        };
        v_flex()
            .id(SharedString::from(name.clone()))
            .debug_selector(|| name)
            .map(|this| match layout {
                Axis::Horizontal => this.items_end().text_right(),
                Axis::Vertical => this.items_start(),
            })
            .gap_1()
            .when(
                recording.is_none() && self.last_recorded == Some(command),
                |this| this.track_focus(&self.focus_handle),
            )
            // Clicks on what cannot have the focus leave it here.
            .when(is_active, |this| {
                this.on_mouse_down_out(cx.listener(|this, _, _, cx| this.dismiss(cx)))
            })
            .child(row)
            .children(problem)
            .children(notice.map(|notice| Self::render_notice(notice, cx)))
            .children(take)
            .into_any_element()
    }

    /// One key combination, to be replaced or taken away.
    fn keys_button(command: Command, slot: usize, caps: Div, cx: &Context<Self>) -> Div {
        h_flex()
            .flex_none()
            .child(
                Button::new(("keys", slot))
                    .outline()
                    .small()
                    .tooltip(tr_app(cx, AppText::ShortcutChange))
                    .child(caps)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_recording(command, slot, window, cx);
                    })),
            )
            .child(
                Button::new(("remove", slot))
                    .icon(Icon::new(Lucide::Close).text_color(cx.theme().muted_foreground))
                    .ghost()
                    .xsmall()
                    .tooltip(tr_app(cx, AppText::ShortcutRemove))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove(command, slot, cx);
                    })),
            )
    }

    /// Stands in for the keys that are about to be pressed.
    fn recorder(&self, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        h_flex()
            .track_focus(&self.focus_handle)
            .flex_none()
            .h(ui_rems(24.))
            .px_2()
            .rounded(theme.radius)
            .border_1()
            .border_color(if self.focus_handle.is_focused(window) {
                theme.ring
            } else {
                theme.input
            })
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(tr(cx, TextKey::ShortcutRecordHint))
    }

    /// Says so if the OS does not hold a global shortcut that is configured.
    fn registration_problem(
        &mut self,
        command: Command,
        is_recording: bool,
        cx: &App,
    ) -> Option<Div> {
        let Command::Global(action) = command else {
            return None;
        };
        if let Some(is_registered) = hotkey_registered(action, cx) {
            self.unregistered.retain(|other| *other != action);
            if !is_registered {
                self.unregistered.push(action);
            }
        }
        let is_configured = !command.keys(cx).is_empty();
        let has_problem = self.unregistered.contains(&action) && is_configured && !is_recording;
        has_problem.then(|| {
            div()
                .max_w(ui_rems(300.))
                .text_xs()
                .text_color(cx.theme().warning)
                .child(tr_app(cx, AppText::ShortcutNotRegistered))
        })
    }

    fn render_notice(notice: &Notice, cx: &App) -> Div {
        div()
            .max_w(ui_rems(300.))
            .text_xs()
            .text_color(cx.theme().danger)
            .child(notice.text.clone())
    }

    /// Takes the keys that the notice is about from what has them.
    fn take_button(notice: &Notice, cx: &Context<Self>) -> Option<Div> {
        let command = notice.command;
        let keys = notice.wanted.clone()?;
        let button = Button::new("take")
            .label(tr_app(cx, AppText::ShortcutTake))
            .outline()
            .xsmall()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.choose(command, keys.clone(), true, cx);
            }));
        let place = div().debug_selector(|| "take-shortcut".into());
        Some(place.child(button))
    }
}

/// Registers the global shortcut that `action` has in `new`. On an error everything is
/// as it was with `old`.
fn register(
    action: HotkeyAction,
    old: &HotkeyConfig,
    new: &HotkeyConfig,
    cx: &mut App,
) -> Result<(), PlatformError> {
    // Another one may have to give up the keys first.
    for other in HotkeyAction::ALL {
        if other != action && configured_hotkey(new, other).is_none() {
            rebind_hotkey(other, None, cx)?;
        }
    }
    let result = rebind_hotkey(action, configured_hotkey(new, action), cx);
    if result.is_err() {
        apply_hotkeys(old, cx);
    }
    result.map(|_| ())
}

fn rejection(command: Command, reason: AppText, cx: &App) -> SharedString {
    let (Command::InApp(id), AppText::ShortcutNotInSeries) = (command, reason) else {
        return tr_app(cx, reason).into();
    };
    let keys = id.shortcut().default_keys.iter();
    let caps = keys.filter_map(|text| {
        let key = Keystroke::parse_with_os(text, host_os(cx)).ok()?;
        key_caps(&key, host_os(cx)).pop()
    });
    let caps: Vec<Cow<'static, str>> = caps.collect();
    let keys = match &*caps {
        [first, .., last] if caps.len() > MAX_SHOWN_OF_SERIES => format!("{first} – {last}"),
        caps => caps.join(" "),
    };
    tr_app_fmt(cx, reason, &[("keys", &keys)]).into()
}

/// Tells which keys something else has, and what.
fn in_use(contested: &[Contested], cx: &App) -> String {
    fn list(items: impl Iterator<Item = String>, cx: &App) -> String {
        let mut distinct: Vec<String> = Vec::new();
        for item in items {
            if !distinct.contains(&item) {
                distinct.push(item);
            }
        }
        distinct.join(tr_app(cx, AppText::ListSeparator))
    }
    let keys = contested
        .iter()
        .map(|contested| keystroke_text(&contested.keystroke, host_os(cx)));
    let commands = contested.iter().map(|contested| {
        let (action, place) = (contested.by.label(cx), contested.by.place(cx));
        tr_app_fmt(
            cx,
            AppText::ShortcutOwner,
            &[("action", &action), ("place", &place)],
        )
    });
    let (keys, commands) = (list(keys, cx), list(commands, cx));
    tr_app_fmt(
        cx,
        AppText::ShortcutInUse,
        &[("keys", &keys), ("commands", &commands)],
    )
}

#[cfg(test)]
mod tests {
    use floret_core::config::{AppConfig, ShortcutKeys};
    use gpui_kit::base::Root;
    use gpui_kit::{AnyWindowHandle, IntoElement, Render, TestAppContext};

    use super::*;
    use crate::actions::ShortcutId;
    use crate::test_app::{TestApp, bounds, click, press, view};

    /// Two rows as they are in the settings.
    struct Rows(Entity<ShortcutEditor>);

    const NEW_NOTE: Command = Command::Global(HotkeyAction::NewNote);
    const BOLD: Command = Command::InApp(ShortcutId::Bold);

    impl Render for Rows {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let row = |command, window: &mut Window, cx: &mut Context<Self>| {
                self.0.update(cx, |editor, cx| {
                    editor.render_row(command, Axis::Horizontal, window, cx)
                })
            };
            v_flex()
                .child(
                    div()
                        .debug_selector(|| "elsewhere".into())
                        .size(ui_rems(40.)),
                )
                .child(row(NEW_NOTE, window, cx))
                .child(row(BOLD, window, cx))
        }
    }

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<ShortcutEditor>) {
        let window = cx.add_window(|window, cx| {
            let editor = ShortcutEditor::new(window, cx);
            let rows = cx.new(|cx| {
                cx.observe(&editor, |_, _, cx| cx.notify()).detach();
                Rows(editor)
            });
            Root::new(rows, window, cx)
        });
        let window = window.into();
        cx.update_window(window, |_, window, _| window.activate_window())
            .expect("the window is open");
        cx.run_until_parked();
        let editor = view::<Rows>(window, cx).read_with(cx, |rows, _| rows.0.clone());
        (window, editor)
    }

    fn record(
        (window, editor): &(AnyWindowHandle, Entity<ShortcutEditor>),
        command: Command,
        slot: usize,
        keys: &str,
        cx: &mut TestAppContext,
    ) {
        cx.update_window(*window, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.start_recording(command, slot, window, cx);
            });
        })
        .expect("the window is open");
        cx.run_until_parked();
        cx.simulate_keystrokes(*window, keys);
        cx.run_until_parked();
    }

    fn keys(command: Command, cx: &TestAppContext) -> Vec<String> {
        cx.read(|cx| command.keys(cx))
    }

    fn notice(editor: &Entity<ShortcutEditor>, cx: &TestAppContext) -> Option<String> {
        editor.read_with(cx, |editor, _| {
            let notice = editor.notice.as_ref()?;
            Some(notice.text.to_string())
        })
    }

    fn is_recording(editor: &Entity<ShortcutEditor>, cx: &TestAppContext) -> bool {
        editor.read_with(cx, |editor, _| editor.recording.is_some())
    }

    #[gpui_kit::test]
    fn a_combination_the_app_binds_is_recorded_instead_of_run(cx: &mut TestAppContext) {
        let _app = TestApp::start(&["note"], cx);
        let page = open(cx);
        let windows = cx.windows().len();

        // Bound to "New quick note", which would open a window.
        record(&page, NEW_NOTE, 0, "secondary-shift-n", cx);
        assert_eq!(cx.windows().len(), windows, "the binding did not run");
        assert!(!is_recording(&page.1, cx));
        let text = notice(&page.1, cx).expect("says who has it");
        assert!(text.contains("“Quick Note” (Application)"), "{text}");
        let default = keymap::default_keys(NEW_NOTE);
        assert_eq!(keys(NEW_NOTE, cx), default, "nothing is taken unasked");

        record(&page, NEW_NOTE, 0, "secondary-alt-f9", cx);
        assert_eq!(cx.windows().len(), windows);
        assert_eq!(notice(&page.1, cx), None);
        let recorded = keys(NEW_NOTE, cx);
        // macOS spells it "Alt+Cmd+F9", the others "Ctrl+Alt+F9".
        assert!(
            recorded[0].contains("Alt") && recorded[0].ends_with("+F9"),
            "{recorded:?}"
        );

        // Recording is over: the binding works again and changes nothing here.
        cx.simulate_keystrokes(page.0, "secondary-shift-n");
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), windows + 1);
        assert_eq!(keys(NEW_NOTE, cx), recorded);
    }

    #[gpui_kit::test]
    fn escape_ends_a_recording_without_a_change(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let page = open(cx);
        for command in [NEW_NOTE, BOLD] {
            record(&page, command, 0, "x", cx);
            assert!(is_recording(&page.1, cx), "waits for a better one");
            assert!(notice(&page.1, cx).is_some_and(|text| text.contains("Ctrl")));
            cx.simulate_keystrokes(page.0, "escape");
            assert!(!is_recording(&page.1, cx));
            assert_eq!(notice(&page.1, cx), None);
        }
        app.state.read_with(cx, |state, _| {
            assert_eq!(state.config().hotkeys, HotkeyConfig::default());
            assert_eq!(state.config().shortcuts, []);
        });
    }

    #[gpui_kit::test]
    fn a_new_key_works_at_once_and_the_old_one_no_more(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let main = app.open_main(cx);
        let is_pinned = |cx: &TestAppContext| {
            let id = app.notes[0];
            app.state.read_with(cx, |state, _| {
                state.note(id).is_some_and(|note| note.pinned)
            })
        };
        let page = open(cx);
        let pin = Command::InApp(ShortcutId::MainPin);
        record(&page, pin, 0, "secondary-shift-f8", cx);
        assert_eq!(keys(pin, cx), ["secondary-shift-f8"]);
        app.state.read_with(cx, |state, _| {
            let expected = ShortcutKeys {
                command: "MainPin".to_owned(),
                keys: vec!["secondary-shift-f8".to_owned()],
            };
            assert_eq!(state.config().shortcuts, [expected]);
        });

        cx.simulate_keystrokes(main, "secondary-p");
        cx.run_until_parked();
        assert!(!is_pinned(cx));
        cx.simulate_keystrokes(main, "secondary-shift-f8");
        cx.run_until_parked();
        assert!(is_pinned(cx));
    }

    #[gpui_kit::test]
    fn keys_are_added_replaced_and_removed_one_by_one(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let page = open(cx);
        record(&page, BOLD, 1, "f7", cx);
        assert_eq!(keys(BOLD, cx), ["secondary-b", "f7"]);
        record(&page, BOLD, 0, "f8", cx);
        assert_eq!(keys(BOLD, cx), ["f8", "f7"]);
        // The same key twice is one key.
        record(&page, BOLD, 0, "f7", cx);
        assert_eq!(keys(BOLD, cx), ["f7"]);

        let remove = |slot: usize, cx: &mut TestAppContext| {
            page.1
                .update(cx, |editor, cx| editor.remove(BOLD, slot, cx));
        };
        remove(0, cx);
        assert!(keys(BOLD, cx).is_empty(), "switched off");
        page.1.update(cx, |editor, cx| {
            editor.choose(BOLD, keymap::default_keys(BOLD), false, cx);
        });
        assert_eq!(keys(BOLD, cx), ["secondary-b"]);
        app.state
            .read_with(cx, |state, _| assert_eq!(state.config().shortcuts, []));
    }

    #[gpui_kit::test]
    fn tab_goes_on_from_the_row_that_was_changed(cx: &mut TestAppContext) {
        let _app = TestApp::start(&["note"], cx);
        let page = open(cx);
        record(&page, BOLD, 0, "f7", cx);
        press(page.0, "tab", cx);
        press(page.0, "enter", cx);
        let recording = page.1.read_with(cx, |editor, _| {
            let recording = editor.recording.as_ref();
            recording.map(|recording| (recording.command, recording.slot))
        });
        assert_eq!(recording, Some((BOLD, 0)));
    }

    #[gpui_kit::test]
    fn keys_of_commands_that_are_not_listed_are_free(cx: &mut TestAppContext) {
        let app = TestApp::start(&["note"], cx);
        let page = open(cx);
        let pin = Command::InApp(ShortcutId::MainPin);
        let board = ShortcutId::MainBoard.shortcut().default_keys[0];
        record(&page, pin, 0, board, cx);
        assert!(notice(&page.1, cx).is_some());

        app.state.update(cx, |state, cx| {
            let config = AppConfig {
                board_view: false,
                ..state.config().clone()
            };
            assert!(state.save_config(&config, cx));
        });
        record(&page, pin, 0, board, cx);
        assert_eq!(notice(&page.1, cx), None);
        assert_eq!(keys(pin, cx), [board]);
    }

    #[gpui_kit::test]
    fn keys_in_use_are_taken_only_when_the_user_says_so(cx: &mut TestAppContext) {
        let _app = TestApp::start(&["note"], cx);
        let page = open(cx);
        let italic = Command::InApp(ShortcutId::Italic);
        record(&page, BOLD, 0, "secondary-i", cx);
        let text = notice(&page.1, cx).expect("a question");
        assert!(text.contains("“Italic” (Markdown Editor)"), "{text}");
        assert_eq!(keys(BOLD, cx), ["secondary-b"]);

        // A click elsewhere is a no.
        let elsewhere = bounds(page.0, "elsewhere", cx).expect("drawn");
        click(page.0, elsewhere.center(), cx);
        assert_eq!(notice(&page.1, cx), None);

        record(&page, BOLD, 0, "secondary-i", cx);
        let take = bounds(page.0, "take-shortcut", cx).expect("drawn");
        click(page.0, take.center(), cx);
        cx.run_until_parked();
        assert_eq!(notice(&page.1, cx), None);
        assert_eq!(keys(BOLD, cx), ["secondary-i"]);
        assert!(keys(italic, cx).is_empty());
    }
}
