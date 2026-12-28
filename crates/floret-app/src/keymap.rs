//! The keys in use.
//!
//! [`SHORTCUTS`] has the keys that the commands in Floret's windows have by default, and
//! the settings those that the user chose instead ([`AppConfig::shortcuts`]). [`apply`]
//! binds what comes out, and the tooltips, the command palette and the settings read it
//! from here.
//!
//! No key does two things at the same place ([`Shortcut::overlaps`]), and what the user
//! chose goes first: a default key that another command has now is not bound for its
//! own command any more, until the other one has it no longer. Nothing about that is in the
//! settings, so it takes nothing to undo it. The same goes for a key that became a global
//! shortcut, which the OS does not hand on to any window.
//!
//! The UI library has keys of its own in the same keymap of GPUI, above all for text
//! fields. They stay as they are, and no command can have them where there are text
//! fields ([`Refusal`]).

use std::collections::HashSet;
use std::rc::Rc;

use floret_core::config::{AppConfig, HotkeyConfig, ShortcutKeys};
use floret_platform::hotkey::HotkeyAction;
use gpui_kit::{
    App, Global, KeyBinding, KeyBindingContextPredicate, KeyContext, KeybindingKeystroke,
    Keystroke, Modifiers, OperatingSystem, SharedString,
};

use crate::accelerators::{has_command_modifier, is_function_key, keystroke_for};
use crate::actions::{SHORTCUTS, Scope, ShortcutId};
use crate::keycaps::{held_keys, host_os, with_shortcut};
use crate::platform_runtime::{configured_hotkey, configured_hotkey_mut};

/// Keys that a text field hands on to the window around it if it has no use for them, such
/// as Escape with nothing to dismiss.
const PASSED_ON_BY_TEXT_FIELDS: [&str; 2] = ["escape", "secondary-enter"];

/// Looks for text in the note while one is edited, and otherwise for whatever the window
/// has a search for.
const SEARCH_KEY: &str = "secondary-f";

/// Something that keys can be chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Works in every program, through the OS.
    Global(HotkeyAction),
    /// Works in Floret's windows.
    InApp(ShortcutId),
}

/// A key that runs a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// As it is written in the settings file and in [`SHORTCUTS`].
    pub text: String,
    /// What GPUI compares when a key is pressed. Different texts can mean the same.
    pub keystroke: Keystroke,
    /// Which of the command's actions it is for, see [`Shortcut::action`].
    ///
    /// [`Shortcut::action`]: crate::actions::Shortcut::action
    index: usize,
}

/// Why a command in Floret's windows cannot have a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It types something.
    NeedsModifier,
    /// Text fields need it for editing.
    UsedInTextFields,
    /// Only the modifiers of a series can be chosen, not its keys.
    NotInSeries,
}

/// A key that somebody wants, and what has it already.
#[derive(Debug, PartialEq, Eq)]
pub struct Contested {
    pub keystroke: Keystroke,
    pub by: Command,
}

/// What GPUI's keymap is made of.
struct Keymap {
    /// The keys of the UI library, to start from after every change.
    library: Vec<KeyBinding>,
    /// Those of them that text fields use.
    in_text_fields: HashSet<Keystroke>,
    /// The keys of each command: by default, and now.
    defaults: Vec<Vec<Key>>,
    current: Vec<Vec<Key>>,
}

impl Global for Keymap {}

/// Binds the keys of all commands. Call it once, when the UI library has bound its own.
pub fn install(config: &AppConfig, cx: &mut App) {
    let library: Vec<KeyBinding> = cx.key_bindings().borrow().bindings().cloned().collect();
    let in_text_fields = used_in_text_fields(&library);
    let defaults = SHORTCUTS
        .iter()
        .map(|shortcut| {
            let keys = shortcut.default_keys.iter().enumerate();
            keys.filter_map(|(index, text)| read_key(text, index, cx))
                .collect()
        })
        .collect();
    cx.set_global(Keymap {
        library,
        in_text_fields,
        defaults,
        current: Vec::new(),
    });
    apply(config, cx);
}

/// Binds the keys that the commands have with `config`, instead of those they had.
pub fn apply(config: &AppConfig, cx: &mut App) {
    let Some(keymap) = cx.try_global::<Keymap>() else {
        return;
    };
    let current = keymap.resolve(config, cx);
    let mut bindings = keymap.library.clone();
    for (shortcut, keys) in SHORTCUTS.iter().zip(&current) {
        for scope in shortcut.scopes() {
            let context = scope
                .context()
                .map(|name| Rc::new(KeyBindingContextPredicate::Identifier(name.into())));
            for key in keys {
                let action = shortcut.action(key.index);
                match KeyBinding::load(&key.text, action, context.clone(), false, None, cx) {
                    Ok(binding) => bindings.push(binding),
                    Err(error) => tracing::error!(key = key.text, %error, "key not bound"),
                }
            }
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
    cx.global_mut::<Keymap>().current = current;
}

/// The keys that run a command now.
pub fn keys_of(id: ShortcutId, cx: &App) -> &[Key] {
    cx.try_global::<Keymap>()
        .and_then(|keymap| keymap.current.get(id as usize))
        .map_or(&[], Vec::as_slice)
}

impl ShortcutId {
    /// `label (key)` for a tooltip, the key in the host OS's notation. Just the label if the
    /// command has none.
    pub fn hint(self, label: &str, cx: &App) -> SharedString {
        hint(label, keys_of(self, cx).first(), cx)
    }

    /// The same for one item of a series.
    pub fn item_hint(self, index: usize, label: &str, cx: &App) -> SharedString {
        let mut keys = keys_of(self, cx).iter();
        hint(label, keys.find(|key| key.index == index), cx)
    }
}

fn hint(label: &str, key: Option<&Key>, cx: &App) -> SharedString {
    match key {
        Some(key) => with_shortcut(label, &key.keystroke, host_os(cx)).into(),
        None => label.to_owned().into(),
    }
}

/// The keys that `id` gets when the user presses `pressed` for it, as the settings file has
/// them. For a series these are all its keys, with the modifiers that were held.
pub fn keys_from(id: ShortcutId, pressed: &Keystroke, cx: &App) -> Result<Vec<String>, Refusal> {
    let keymap = cx.global::<Keymap>();
    let keys = if id.shortcut().series {
        let series = &keymap.defaults[id as usize];
        if series.iter().all(|key| key.keystroke.key != pressed.key) {
            return Err(Refusal::NotInSeries);
        }
        let with_modifiers = |key: &Key| Keystroke {
            modifiers: pressed.modifiers,
            ..key.keystroke.clone()
        };
        series.iter().map(with_modifiers).collect()
    } else {
        vec![pressed.clone()]
    };
    match keys.iter().find_map(|key| keymap.refusal(id, key, cx)) {
        Some(refusal) => Err(refusal),
        None => Ok(keys.iter().map(|key| written(key, host_os(cx))).collect()),
    }
}

/// Which of `keys` something else has at a place where `command` would have them, too. Those
/// that it has already do not count.
pub fn contested(
    command: Command,
    keys: &[String],
    config: &AppConfig,
    cx: &App,
) -> Vec<Contested> {
    match command {
        Command::Global(action) => {
            let current = configured_hotkey(&config.hotkeys, action);
            let new = keys.first().filter(|key| Some(key.as_str()) != current);
            let Some(new) = new.and_then(|key| keystroke_for(key)) else {
                return Vec::new();
            };
            let by_global = global_with(&new, &config.hotkeys)
                .filter(|other| *other != action)
                .map(|other| Contested {
                    keystroke: new.clone(),
                    by: Command::Global(other),
                });
            // The OS does not hand it on to any window.
            let by_window = ShortcutId::ALL.iter().flat_map(|id| {
                let keys = keys_of(*id, cx).iter();
                keys.filter(|key| held_keys(&key.keystroke) == new)
                    .map(|key| Contested {
                        keystroke: key.keystroke.clone(),
                        by: Command::InApp(*id),
                    })
            });
            by_global.chain(by_window).collect()
        }
        Command::InApp(id) => {
            let keymap = cx.global::<Keymap>();
            let has = |id, key: &Keystroke| keys_of(id, cx).iter().any(|own| own.keystroke == *key);
            let mut contested = Vec::new();
            for Key { keystroke, .. } in keys.iter().filter_map(|text| read_key(text, 0, cx)) {
                if has(id, &keystroke) {
                    continue;
                }
                let by_global = global_with(&held_keys(&keystroke), &config.hotkeys);
                let by_window = ShortcutId::ALL.iter().filter(|other| {
                    has(**other, &keystroke) && keymap.exclude(id, **other, &keystroke)
                });
                let by = by_global
                    .map(Command::Global)
                    .chain(by_window.map(|other| Command::InApp(*other)));
                contested.extend(by.map(|by| Contested {
                    keystroke: keystroke.clone(),
                    by,
                }));
            }
            contested
        }
    }
}

/// Gives `command` these keys in `config`, and takes them from whatever else has them. None at
/// all switch its shortcut off.
pub fn assign(command: Command, keys: Vec<String>, config: &mut AppConfig, cx: &App) {
    for Contested { keystroke, by } in contested(command, &keys, config, cx) {
        match by {
            Command::Global(action) => {
                *configured_hotkey_mut(&mut config.hotkeys, action) = None;
            }
            Command::InApp(id) => take_key(id, &keystroke, config, cx),
        }
    }
    match command {
        Command::Global(action) => {
            *configured_hotkey_mut(&mut config.hotkeys, action) = keys.into_iter().next();
        }
        Command::InApp(id) => set_keys(id, keys, config, cx),
    }
}

/// The keys of `command` as long as the user does not choose others.
pub fn default_keys(command: Command) -> Vec<String> {
    match command {
        Command::Global(action) => configured_hotkey(&HotkeyConfig::default(), action)
            .map(str::to_owned)
            .into_iter()
            .collect(),
        Command::InApp(id) => {
            let keys = id.shortcut().default_keys.iter();
            keys.map(|text| (*text).to_owned()).collect()
        }
    }
}

/// Whether `command` has other keys than by default, be it that the user chose them, or
/// that something else has its default ones.
pub fn is_changed(command: Command, config: &AppConfig, cx: &App) -> bool {
    match command {
        Command::Global(action) => {
            configured_hotkey(&config.hotkeys, action)
                != configured_hotkey(&HotkeyConfig::default(), action)
        }
        Command::InApp(id) => cx
            .try_global::<Keymap>()
            .is_some_and(|keymap| !is_same(keys_of(id, cx), &keymap.defaults[id as usize])),
    }
}

/// Gives every command its default keys.
pub fn reset(config: &mut AppConfig) {
    config.hotkeys = HotkeyConfig::default();
    // What a newer version calls by another name is not for this one to forget.
    let is_known = |name: &str| ShortcutId::ALL.iter().any(|id| id.name() == name);
    config.shortcuts.retain(|entry| !is_known(&entry.command));
}

impl Keymap {
    /// The keys of each command with `config`.
    fn resolve(&self, config: &AppConfig, cx: &App) -> Vec<Vec<Key>> {
        let chosen: Vec<_> = ShortcutId::ALL
            .iter()
            .map(|id| self.chosen(*id, config, cx))
            .collect();
        let is_free = |id: ShortcutId, key: &Key| {
            let held = held_keys(&key.keystroke);
            let mut others = ShortcutId::ALL.iter().zip(&chosen);
            global_with(&held, &config.hotkeys).next().is_none()
                && !others.any(|(other, keys)| {
                    let mut keys = keys.iter().flatten();
                    keys.any(|key_of_other| key_of_other.keystroke == key.keystroke)
                        && self.exclude(id, *other, &key.keystroke)
                })
        };
        ShortcutId::ALL
            .iter()
            .zip(&chosen)
            .map(|(id, keys)| match keys {
                Some(keys) => keys.clone(),
                None => {
                    let defaults = self.defaults[*id as usize].iter();
                    defaults.filter(|key| is_free(*id, key)).cloned().collect()
                }
            })
            .collect()
    }

    /// The keys that the user chose for `id`. An entry of the settings without any that
    /// can be used, as from a newer version, counts as none.
    fn chosen(&self, id: ShortcutId, config: &AppConfig, cx: &App) -> Option<Vec<Key>> {
        let texts = &entry(id, config)?.keys;
        let mut keys: Vec<Key> = Vec::new();
        for (index, text) in texts.iter().enumerate() {
            let is_beyond_series =
                id.shortcut().series && index >= id.shortcut().default_keys.len();
            if text.is_empty() || is_beyond_series {
                continue;
            }
            let key = read_key(text, index, cx)
                .filter(|key| self.refusal(id, &key.keystroke, cx).is_none());
            match key {
                Some(key) if keys.iter().all(|own| own.keystroke != key.keystroke) => {
                    keys.push(key);
                }
                Some(_) => {}
                None => tracing::warn!(command = id.name(), key = text, "unusable shortcut"),
            }
        }
        (texts.is_empty() || !keys.is_empty()).then_some(keys)
    }

    /// Whether only one of two commands can have a key. The table gives a few keys to two of
    /// them that know how to share it, and that stays possible.
    fn exclude(&self, id: ShortcutId, other: ShortcutId, key: &Keystroke) -> bool {
        id != other
            && id.shortcut().overlaps(other.shortcut())
            && !(self.is_default(id, key) && self.is_default(other, key))
    }

    fn is_default(&self, id: ShortcutId, key: &Keystroke) -> bool {
        let mut defaults = self.defaults[id as usize].iter();
        defaults.any(|default| default.keystroke == *key)
    }

    /// Why `id` cannot have this key, if so.
    fn refusal(&self, id: ShortcutId, key: &Keystroke, cx: &App) -> Option<Refusal> {
        let is = |text: &str| read_key(text, 0, cx).is_some_and(|other| other.keystroke == *key);
        let refusal_in = |scope: Scope| {
            if !scope.has_text_fields() {
                return None;
            }
            // Keys that work in the whole app come before those of a text field.
            let is_passed_on = scope != Scope::App && PASSED_ON_BY_TEXT_FIELDS.into_iter().any(is)
                || matches!(scope, Scope::Main | Scope::Settings) && is(SEARCH_KEY);
            if is_passed_on {
                None
            } else if self.in_text_fields.contains(key) {
                Some(Refusal::UsedInTextFields)
            } else if has_command_modifier(&key.modifiers) || is_function_key(&key.key) {
                None
            } else {
                Some(Refusal::NeedsModifier)
            }
        };
        id.shortcut().scopes().find_map(refusal_in)
    }
}

/// The global shortcuts that take these keys.
fn global_with(
    held: &Keystroke,
    config: &HotkeyConfig,
) -> impl Iterator<Item = HotkeyAction> + use<> {
    HotkeyAction::ALL
        .map(|action| {
            let keys = configured_hotkey(config, action).and_then(keystroke_for);
            keys.is_some_and(|keys| keys == *held).then_some(action)
        })
        .into_iter()
        .flatten()
}

fn entry(id: ShortcutId, config: &AppConfig) -> Option<&ShortcutKeys> {
    let mut entries = config.shortcuts.iter();
    entries.find(|entry| entry.command == id.name())
}

/// Takes a key from a command. One that has its default keys gives way by itself, see
/// [`Keymap::resolve`].
fn take_key(id: ShortcutId, key: &Keystroke, config: &mut AppConfig, cx: &App) {
    let Some(entry) = entry(id, config) else {
        return;
    };
    let mut keys = entry.keys.clone();
    for text in &mut keys {
        if read_key(text, 0, cx).is_some_and(|own| own.keystroke == *key) {
            // The other items of a series stay where they are.
            text.clear();
        }
    }
    set_keys(id, keys, config, cx);
}

/// Puts `keys` into `config`, which has only what differs from the defaults.
fn set_keys(id: ShortcutId, mut keys: Vec<String>, config: &mut AppConfig, cx: &App) {
    if !id.shortcut().series || keys.iter().all(String::is_empty) {
        // One that is there twice stays where it is first.
        let mut seen = HashSet::new();
        keys.retain(|text| read_key(text, 0, cx).is_some_and(|key| seen.insert(key.keystroke)));
    }
    let read = |(index, text): (usize, &String)| read_key(text, index, cx);
    let new: Vec<Key> = keys.iter().enumerate().filter_map(read).collect();
    let is_default = is_same(&new, &cx.global::<Keymap>().defaults[id as usize]);

    let at = config
        .shortcuts
        .iter()
        .position(|entry| entry.command == id.name());
    match at {
        Some(at) if is_default => {
            config.shortcuts.remove(at);
        }
        Some(at) => config.shortcuts[at].keys = keys,
        None if is_default => {}
        None => config.shortcuts.push(ShortcutKeys {
            command: id.name().to_owned(),
            keys,
        }),
    }
}

fn is_same(keys: &[Key], others: &[Key]) -> bool {
    let compared = |key: &Key| (key.index, key.keystroke.clone());
    keys.iter().map(compared).eq(others.iter().map(compared))
}

/// Reads a key as the settings file has it. `None` if it is not one, or just a modifier.
fn read_key(text: &str, index: usize, cx: &App) -> Option<Key> {
    // More than one would be keys to press one after the other.
    let mut strokes = text.split_whitespace();
    let (Some(stroke), None) = (strokes.next(), strokes.next()) else {
        return None;
    };
    let parsed = Keystroke::parse_with_os(stroke, host_os(cx)).ok()?;
    if parsed.is_modifier_key() {
        return None;
    }
    let mapper = cx.keyboard_mapper().as_ref();
    let mapped = KeybindingKeystroke::new_with_mapper(parsed, false, mapper);
    Some(Key {
        text: stroke.to_owned(),
        keystroke: Keystroke {
            key_char: None,
            ..mapped.inner().clone()
        },
        index,
    })
}

/// A keystroke as [`SHORTCUTS`] would have it, so that it means the same on every OS.
fn written(keystroke: &Keystroke, os: OperatingSystem) -> String {
    let Modifiers {
        control,
        alt,
        shift,
        platform,
        function,
    } = keystroke.modifiers;
    let is_mac = os == OperatingSystem::Mac;
    let (secondary, other) = if is_mac {
        (platform, (control, "ctrl-"))
    } else {
        (control, (platform, "super-"))
    };
    let modifiers = [
        (secondary, "secondary-"),
        other,
        (alt, "alt-"),
        (shift, "shift-"),
        (function, "fn-"),
    ];
    let held = modifiers.into_iter().filter(|(is_held, _)| *is_held);
    held.map(|(_, name)| name)
        .chain([keystroke.key.as_str()])
        .collect()
}

/// The keys that do something in a text field, in a plain one or in the note editor. Those
/// without a context are not about text: GPUI has one for its inspector in debug builds.
fn used_in_text_fields(library: &[KeyBinding]) -> HashSet<Keystroke> {
    let mut text_field = KeyContext::default();
    text_field.add("Input");
    text_field.set("mode", "editor");
    let contexts = [text_field];
    library
        .iter()
        .filter(|binding| {
            let context = binding.predicate();
            context.is_some_and(|context| context.eval(&contexts))
        })
        .filter_map(|binding| match binding.keystrokes() {
            [key] => Some(key.inner().clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::actions::Shortcut;
    use crate::test_app::TestApp;

    const DESKTOP_OSES: [OperatingSystem; 3] = [
        OperatingSystem::Windows,
        OperatingSystem::Mac,
        OperatingSystem::Linux,
    ];

    fn chosen(command: &str, keys: &[&str]) -> ShortcutKeys {
        ShortcutKeys {
            command: command.to_owned(),
            keys: texts(keys),
        }
    }

    fn texts(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    /// Changes the settings, as the page for shortcuts does.
    fn save(app: &TestApp, cx: &mut TestAppContext, change: impl FnOnce(&mut AppConfig, &App)) {
        app.state.update(cx, |state, cx| {
            let mut config = state.config().clone();
            change(&mut config, cx);
            assert!(state.save_config(&config, cx));
        });
    }

    fn keys(id: ShortcutId, cx: &TestAppContext) -> Vec<String> {
        cx.read(|cx| keys_of(id, cx).iter().map(|key| key.text.clone()).collect())
    }

    fn config(app: &TestApp, cx: &TestAppContext) -> AppConfig {
        app.state.read_with(cx, |state, _| state.config().clone())
    }

    /// What pressing `text` means for `id`.
    fn pressed(id: ShortcutId, text: &str, cx: &TestAppContext) -> Result<Vec<String>, Refusal> {
        cx.read(|cx| {
            let key = read_key(text, 0, cx).expect("a key");
            keys_from(id, &key.keystroke, cx)
        })
    }

    #[gpui_kit::test]
    fn no_default_key_is_one_that_text_fields_need(cx: &mut TestAppContext) {
        let _app = TestApp::start(&[], cx);
        cx.read(|cx| {
            let keymap = cx.global::<Keymap>();
            let in_text_fields = |text: &str| {
                let key = read_key(text, 0, cx).expect("a key");
                keymap.in_text_fields.contains(&key.keystroke)
            };
            // The library still calls its context what it did.
            assert!(
                ["secondary-a", "secondary-c", "enter", "home"]
                    .iter()
                    .all(|key| in_text_fields(key))
            );
            assert!(!in_text_fields("secondary-n"));

            for id in ShortcutId::ALL {
                for key in &keymap.defaults[*id as usize] {
                    let refusal = keymap.refusal(*id, &key.keystroke, cx);
                    assert_eq!(refusal, None, "{} for {id:?}", key.text);
                }
            }
        });
    }

    #[gpui_kit::test]
    fn commands_start_with_their_default_keys(cx: &mut TestAppContext) {
        let _app = TestApp::start(&[], cx);
        for id in ShortcutId::ALL {
            assert_eq!(keys(*id, cx), id.shortcut().default_keys, "{id:?}");
            let command = Command::InApp(*id);
            cx.read(|cx| assert!(!is_changed(command, &AppConfig::default(), cx)));
        }
    }

    #[gpui_kit::test]
    fn a_default_key_gives_way_to_what_the_user_chose(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        // The editor would have it before the window around it.
        save(&app, cx, |config, _| {
            config.shortcuts = vec![chosen("MainPin", &["secondary-b"])];
        });
        assert_eq!(keys(ShortcutId::MainPin, cx), ["secondary-b"]);
        assert!(keys(ShortcutId::Bold, cx).is_empty());
        cx.read(|cx| {
            let config = app.state.read(cx).config();
            assert!(is_changed(Command::InApp(ShortcutId::Bold), config, cx));
            assert_eq!(ShortcutId::Bold.hint("Bold", cx), "Bold");
        });

        // Nothing was saved about it, so it comes back by itself.
        save(&app, cx, |config, _| config.shortcuts.clear());
        assert_eq!(keys(ShortcutId::Bold, cx), ["secondary-b"]);
        assert_eq!(keys(ShortcutId::MainPin, cx), ["secondary-p"]);

        // The same with a global shortcut, which the OS keeps for itself.
        save(&app, cx, |config, _| {
            config.hotkeys.toggle_main = Some("CmdOrCtrl+Shift+T".to_owned());
        });
        assert!(keys(ShortcutId::MainTile, cx).is_empty());
        assert!(keys(ShortcutId::QuickNoteTile, cx).is_empty());
        assert_eq!(keys(ShortcutId::MainCopy, cx), ["secondary-shift-c"]);
    }

    #[gpui_kit::test]
    fn windows_have_keys_of_their_own(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        save(&app, cx, |config, cx| {
            let tile = Command::InApp(ShortcutId::TileCopy);
            let keys = texts(&["secondary-p"]);
            // Pins a note in the main window, where there is no tile.
            assert_eq!(contested(tile, &keys, config, cx), []);
            assign(tile, keys, config, cx);
        });
        assert_eq!(keys(ShortcutId::TileCopy, cx), ["secondary-p"]);
        assert_eq!(keys(ShortcutId::MainPin, cx), ["secondary-p"]);
        assert_eq!(keys(ShortcutId::MainCopy, cx), ["secondary-shift-c"]);
    }

    #[gpui_kit::test]
    fn keys_are_taken_from_whatever_has_them(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        let bold = Command::InApp(ShortcutId::Bold);
        let italic = Command::InApp(ShortcutId::Italic);
        let owners = |command: Command, keys: &[&str], cx: &TestAppContext| -> Vec<Command> {
            let config = config(&app, cx);
            let contested = cx.read(|cx| contested(command, &texts(keys), &config, cx));
            contested.iter().map(|contested| contested.by).collect()
        };

        // From a default one, which needs no entry of its own.
        assert_eq!(owners(bold, &["secondary-i"], cx), [italic]);
        save(&app, cx, |config, cx| {
            assign(bold, texts(&["secondary-b", "secondary-i"]), config, cx);
        });
        assert_eq!(keys(ShortcutId::Bold, cx), ["secondary-b", "secondary-i"]);
        assert!(keys(ShortcutId::Italic, cx).is_empty());
        let expected = [chosen("Bold", &["secondary-b", "secondary-i"])];
        assert_eq!(config(&app, cx).shortcuts, expected);

        // And back again, which leaves nothing in the settings.
        assert_eq!(owners(italic, &["secondary-i"], cx), [bold]);
        save(&app, cx, |config, cx| {
            assign(italic, default_keys(italic), config, cx);
        });
        assert_eq!(keys(ShortcutId::Italic, cx), ["secondary-i"]);
        assert_eq!(keys(ShortcutId::Bold, cx), ["secondary-b"]);
        assert_eq!(config(&app, cx).shortcuts, []);

        // Its own keys are no obstacle, nor are keys that the table gives to two.
        assert_eq!(owners(bold, &["secondary-b"], cx), []);
        let clear = Command::InApp(ShortcutId::BoardClear);
        save(&app, cx, |config, cx| {
            assign(clear, texts(&["escape", "x"]), config, cx);
        });
        assert_eq!(keys(ShortcutId::BoardClear, cx), ["escape", "x"]);
        assert_eq!(keys(ShortcutId::MainCloseBeside, cx), ["escape"]);
    }

    #[gpui_kit::test]
    fn what_is_switched_off_gives_its_keys_away_like_the_rest(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        save(&app, cx, |config, _| {
            config.board_view = false;
            config.shortcuts = vec![chosen("MainBoard", &["alt-b"])];
        });
        save(&app, cx, |config, cx| {
            let pin = Command::InApp(ShortcutId::MainPin);
            assign(pin, texts(&["alt-b"]), config, cx);
        });
        save(&app, cx, |config, _| config.board_view = true);
        assert!(keys(ShortcutId::MainBoard, cx).is_empty());
        assert_eq!(keys(ShortcutId::MainPin, cx), ["alt-b"]);
    }

    #[gpui_kit::test]
    fn global_shortcuts_and_those_in_windows_are_told_apart(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        let new_note = Command::Global(HotkeyAction::NewNote);
        let toggle_main = Command::Global(HotkeyAction::ToggleMain);
        let bold = Command::InApp(ShortcutId::Bold);
        let list = Command::InApp(ShortcutId::BulletList);
        save(&app, cx, |config, cx| {
            let keys = texts(&["secondary-alt-n"]);
            let found = contested(bold, &keys, config, cx);
            assert_eq!(
                found.iter().map(|found| found.by).collect::<Vec<_>>(),
                [new_note]
            );
            assign(bold, keys, config, cx);
        });
        assert_eq!(config(&app, cx).hotkeys.new_note, None);
        assert_eq!(keys(ShortcutId::Bold, cx), ["secondary-alt-n"]);

        // `ctrl-*` is what GPUI calls it.
        save(&app, cx, |config, cx| {
            let keys = texts(&["CmdOrCtrl+Shift+8"]);
            let found = contested(toggle_main, &keys, config, cx);
            assert_eq!(
                found.iter().map(|found| found.by).collect::<Vec<_>>(),
                [list]
            );
            assign(toggle_main, keys, config, cx);
        });
        assert!(keys(ShortcutId::BulletList, cx).is_empty());

        // The user's own choice has to be taken out of the settings.
        save(&app, cx, |config, cx| {
            assign(new_note, texts(&["CmdOrCtrl+Alt+N"]), config, cx);
        });
        assert_eq!(config(&app, cx).shortcuts, [chosen("Bold", &[])]);
    }

    #[gpui_kit::test]
    fn a_series_changes_its_modifiers(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        let colors = ShortcutId::MainColor;
        assert_eq!(pressed(colors, "a", cx), Err(Refusal::NotInSeries));
        assert_eq!(pressed(colors, "3", cx), Err(Refusal::NeedsModifier));
        let new = pressed(colors, "alt-3", cx).expect("possible");
        assert_eq!((new.len(), &*new[0], &*new[9]), (10, "alt-1", "alt-0"));
        save(&app, cx, |config, cx| {
            assign(Command::InApp(colors), new, config, cx);
        });
        assert_eq!(keys(colors, cx)[4], "alt-5");
        assert_eq!(keys(ShortcutId::TileColor, cx)[4], "secondary-alt-5");

        // One color loses its key, the others keep theirs.
        let pin = Command::InApp(ShortcutId::MainPin);
        save(&app, cx, |config, cx| {
            assign(pin, texts(&["alt-2"]), config, cx);
        });
        assert_eq!(keys(colors, cx).len(), 9);
        cx.read(|cx| {
            assert_eq!(colors.item_hint(1, "Pink", cx), "Pink");
            let blue = colors.item_hint(2, "Blue", cx);
            assert!(blue.starts_with("Blue (") && blue.ends_with("3)"), "{blue}");
        });

        // Where nothing is typed, a series needs no modifier.
        let arrows = pressed(ShortcutId::BoardMove, "alt-left", cx);
        assert_eq!(
            arrows,
            Ok(texts(&["alt-up", "alt-right", "alt-down", "alt-left"]))
        );
        assert_eq!(
            pressed(ShortcutId::BoardMove, "up", cx).map(|keys| keys.len()),
            Ok(4)
        );
    }

    #[gpui_kit::test]
    fn keys_that_type_or_edit_are_refused(cx: &mut TestAppContext) {
        let _app = TestApp::start(&[], cx);
        for (id, text, refusal) in [
            (ShortcutId::MainPin, "p", Some(Refusal::NeedsModifier)),
            (ShortcutId::MainPin, "shift-p", Some(Refusal::NeedsModifier)),
            (
                ShortcutId::MainPin,
                "secondary-a",
                Some(Refusal::UsedInTextFields),
            ),
            (
                ShortcutId::MainPin,
                "enter",
                Some(Refusal::UsedInTextFields),
            ),
            (ShortcutId::MainPin, "f6", None),
            (ShortcutId::MainPin, "shift-f6", None),
            (ShortcutId::MainPin, "alt-p", None),
            // Text fields hand it on, but not what works in the whole app.
            (ShortcutId::QuickNoteTile, "secondary-enter", None),
            (
                ShortcutId::NewNote,
                "secondary-enter",
                Some(Refusal::UsedInTextFields),
            ),
            // Looks for text while one is edited.
            (ShortcutId::MainPin, "secondary-f", None),
            (
                ShortcutId::Bold,
                "secondary-f",
                Some(Refusal::UsedInTextFields),
            ),
            // There is nothing to type into.
            (ShortcutId::TileEdit, "p", None),
            (ShortcutId::BoardAdd, "enter", None),
        ] {
            assert_eq!(pressed(id, text, cx).err(), refusal, "{text} for {id:?}");
        }
    }

    #[gpui_kit::test]
    fn entries_without_a_usable_key_change_nothing(cx: &mut TestAppContext) {
        let app = TestApp::start(&[], cx);
        save(&app, cx, |config, _| {
            config.shortcuts = vec![
                chosen("Teleport", &["secondary-b"]),
                chosen("Italic", &["ctrl-shift", "secondary-k secondary-i", "i"]),
                chosen("Link", &["nonsense-key", "f7", "F7"]),
                chosen("Heading", &[]),
            ];
        });
        assert_eq!(keys(ShortcutId::Bold, cx), ["secondary-b"]);
        assert_eq!(keys(ShortcutId::Italic, cx), ["secondary-i"]);
        assert_eq!(keys(ShortcutId::Link, cx), ["f7"]);
        assert!(keys(ShortcutId::Heading, cx).is_empty(), "switched off");

        save(&app, cx, |config, _| reset(config));
        assert_eq!(keys(ShortcutId::Link, cx), ["secondary-k"]);
        // A newer version may know that one.
        let left = config(&app, cx).shortcuts;
        assert_eq!(left, [chosen("Teleport", &["secondary-b"])]);
    }

    #[test]
    fn keys_are_written_as_they_are_read() {
        let defaults = SHORTCUTS
            .iter()
            .flat_map(|shortcut: &Shortcut| shortcut.default_keys);
        for text in defaults.chain(&["super-fn-shift-alt-ctrl-secondary-x", "f24", "ctrl-é"]) {
            for os in DESKTOP_OSES {
                let read = |text: &str| Keystroke::parse_with_os(text, os).expect("a keystroke");
                let keystroke = read(text);
                assert_eq!(
                    read(&written(&keystroke, os)),
                    keystroke,
                    "{text} on {os:?}"
                );
            }
        }
        let written_for = |text: &str, os| {
            written(
                &Keystroke::parse_with_os(text, os).expect("a keystroke"),
                os,
            )
        };
        let [windows, mac, _] = DESKTOP_OSES;
        assert_eq!(written_for("ctrl-shift-t", windows), "secondary-shift-t");
        assert_eq!(written_for("cmd-shift-t", mac), "secondary-shift-t");
        assert_eq!(written_for("ctrl-cmd--", mac), "secondary-ctrl--");
    }
}
