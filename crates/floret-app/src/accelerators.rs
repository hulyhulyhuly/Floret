//! Global shortcuts as the settings file writes them: accelerators such as
//! `CmdOrCtrl+Alt+N`, which [`floret_platform::hotkey`] registers with the OS.
//!
//! GPUI reports what is pressed as a [`Keystroke`], with other names for the keys. This
//! module translates between the two.

use floret_platform::hotkey::parse_accelerator;
use gpui_kit::{Keystroke, Modifiers};

use crate::keycaps::held_keys;

/// Why a pressed combination cannot become a global shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceleratorError {
    /// Plain keys (or Shift+key) would swallow normal typing system-wide.
    NeedsModifier,
    /// The key has no `global-hotkey` name.
    UnsupportedKey,
}

/// GPUI's names of keys, and those of `global-hotkey`. Letters, digits and function keys
/// need no translation.
const KEY_NAMES: [(&str, &str); 26] = [
    ("-", "Minus"),
    ("=", "Equal"),
    (",", "Comma"),
    (".", "Period"),
    ("/", "Slash"),
    (";", "Semicolon"),
    ("'", "Quote"),
    ("[", "BracketLeft"),
    ("]", "BracketRight"),
    ("\\", "Backslash"),
    ("`", "Backquote"),
    ("space", "Space"),
    ("enter", "Enter"),
    ("tab", "Tab"),
    ("backspace", "Backspace"),
    ("delete", "Delete"),
    ("insert", "Insert"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "PageUp"),
    ("pagedown", "PageDown"),
    ("up", "ArrowUp"),
    ("down", "ArrowDown"),
    ("left", "ArrowLeft"),
    ("right", "ArrowRight"),
    ("escape", "Escape"),
];

/// The accelerator (`Ctrl+Alt+N`) for a key combination as GPUI reports it. Function keys
/// may stand alone; anything else needs Ctrl, Alt or the platform key (Cmd/Win/Super).
pub fn accelerator_for(pressed: &Keystroke) -> Result<String, AcceleratorError> {
    let Keystroke { modifiers, key, .. } = held_keys(pressed);
    let key_name = accelerator_name(&key).ok_or(AcceleratorError::UnsupportedKey)?;
    if !has_command_modifier(&modifiers) && !is_function_key(&key) {
        return Err(AcceleratorError::NeedsModifier);
    }
    let platform = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Super"
    };
    let names = [
        (modifiers.control, "Ctrl"),
        (modifiers.alt, "Alt"),
        (modifiers.shift, "Shift"),
        (modifiers.platform, platform),
        (true, &key_name),
    ];
    let held = names.iter().filter(|(is_held, _)| *is_held);
    Ok(held.map(|(_, name)| *name).collect::<Vec<_>>().join("+"))
}

/// The keys of an accelerator, if it is one and GPUI has a name for its key.
pub fn keystroke_for(accelerator: &str) -> Option<Keystroke> {
    // However it was written, now it has the form `shift+control+alt+meta+KeyN`.
    let parsed = parse_accelerator(accelerator).ok()?.to_string();
    let mut keystroke = Keystroke::default();
    for part in parsed.split('+') {
        match part {
            "shift" => keystroke.modifiers.shift = true,
            "control" => keystroke.modifiers.control = true,
            "alt" => keystroke.modifiers.alt = true,
            "meta" => keystroke.modifiers.platform = true,
            key => keystroke.key = gpui_name(key)?,
        }
    }
    Some(keystroke)
}

/// Whether a modifier is held that turns a key from text into a command.
pub fn has_command_modifier(modifiers: &Modifiers) -> bool {
    modifiers.control || modifiers.alt || modifiers.platform
}

pub fn is_function_key(key: &str) -> bool {
    key.strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number))
}

fn accelerator_name(key: &str) -> Option<String> {
    let has_same_name = matches!(key.as_bytes(), [c] if c.is_ascii_alphanumeric());
    if has_same_name || is_function_key(key) {
        return Some(key.to_ascii_uppercase());
    }
    KEY_NAMES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, name)| (*name).to_owned())
}

/// `code` is how `global-hotkey` prints a key, with more letters than it takes: `KeyN`, `Digit1`.
fn gpui_name(code: &str) -> Option<String> {
    let short = code
        .strip_prefix("Key")
        .or_else(|| code.strip_prefix("Digit"))
        .unwrap_or(code)
        .to_ascii_lowercase();
    if short.len() == 1 || is_function_key(&short) {
        return Some(short);
    }
    KEY_NAMES
        .iter()
        .find(|(_, name)| *name == code)
        .map(|(name, _)| (*name).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What pressing `keys`, written as in a key binding of GPUI, is recorded as.
    fn recorded(keys: &'static str) -> Result<String, AcceleratorError> {
        accelerator_for(&Keystroke::parse(keys).expect(keys))
    }

    #[test]
    fn combinations_become_parseable_accelerators() {
        for (keys, expected) in [
            ("ctrl-alt-n", "Ctrl+Alt+N"),
            ("ctrl-shift-5", "Ctrl+Shift+5"),
            // How GPUI reports the same keys.
            ("ctrl-%", "Ctrl+Shift+5"),
            ("alt-space", "Alt+Space"),
            ("ctrl--", "Ctrl+Minus"),
            ("ctrl-alt-pageup", "Ctrl+Alt+PageUp"),
            ("f9", "F9"),
            ("shift-f12", "Shift+F12"),
        ] {
            assert_eq!(recorded(keys).as_deref(), Ok(expected));
            parse_accelerator(expected).expect("global-hotkey accepts it");
        }
        let platform = recorded("cmd-k").expect("platform");
        parse_accelerator(&platform).expect("platform key parses");
    }

    #[test]
    fn typing_keys_need_a_modifier() {
        for (keys, error) in [
            ("a", AcceleratorError::NeedsModifier),
            ("shift-a", AcceleratorError::NeedsModifier),
            ("ctrl-§", AcceleratorError::UnsupportedKey),
            ("ctrl-f25", AcceleratorError::UnsupportedKey),
        ] {
            assert_eq!(recorded(keys), Err(error), "{keys}");
        }
    }

    #[test]
    fn every_accelerator_can_be_read_back() {
        let named = KEY_NAMES.iter().map(|(key, _)| *key);
        for key in named.chain(["a", "z", "0", "9", "f1", "f24"]) {
            for shift in [false, true] {
                let keystroke = Keystroke {
                    modifiers: Modifiers {
                        control: true,
                        alt: true,
                        shift,
                        ..Modifiers::none()
                    },
                    key: key.to_owned(),
                    key_char: None,
                };
                let accelerator = accelerator_for(&keystroke).expect(key);
                assert_eq!(
                    keystroke_for(&accelerator),
                    Some(keystroke),
                    "{accelerator}"
                );
            }
        }
    }

    #[test]
    fn accelerators_can_be_written_in_many_ways() {
        let secondary = if cfg!(target_os = "macos") {
            "cmd-alt-n"
        } else {
            "ctrl-alt-n"
        };
        let expected = Keystroke::parse(secondary).expect("a keystroke");
        for accelerator in ["CmdOrCtrl+Alt+N", "alt + commandorcontrol + keyn"] {
            assert_eq!(keystroke_for(accelerator).as_ref(), Some(&expected));
        }
        for accelerator in ["", "Ctrl+", "Ctrl+Alt+Nonsense", "Ctrl+MediaSelect"] {
            assert_eq!(keystroke_for(accelerator), None, "{accelerator}");
        }
    }
}
