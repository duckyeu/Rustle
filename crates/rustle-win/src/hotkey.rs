//! Global hotkeys, written the way people write them: `Ctrl+Alt+Right`.

use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows virtual-key code.
    pub key: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    Empty,
    UnknownKey(String),
    /// More than one non-modifier key, such as `Ctrl+A+B`.
    TooManyKeys,
    /// Only modifiers, such as `Ctrl+Alt`.
    NoKey,
    /// A plain key would be taken away from every other program.
    NeedsModifier,
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("Enter a key combination."),
            Self::UnknownKey(key) => write!(f, "\"{key}\" is not a key Rustle knows."),
            Self::TooManyKeys => f.write_str("Use only one key besides Ctrl, Alt, Shift and Win."),
            Self::NoKey => f.write_str("Add a key to go with the modifiers."),
            Self::NeedsModifier => {
                f.write_str("Add Ctrl, Alt or Win, so the key still works in other programs.")
            }
        }
    }
}

impl std::error::Error for HotkeyError {}

/// Names and codes. The first name for a code is the one shown to people.
const NAMED_KEYS: &[(&str, u16)] = &[
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Plus", 0xBB),
    ("Comma", 0xBC),
    ("Minus", 0xBD),
    ("Period", 0xBE),
    ("MediaNext", 0xB0),
    ("MediaPrevious", 0xB1),
    ("MediaStop", 0xB2),
    ("MediaPlayPause", 0xB3),
];

const F1: u16 = 0x70;

fn key_code(name: &str) -> Option<u16> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphanumeric()
    {
        return Some(c.to_ascii_uppercase() as u16);
    }
    if let Some(number) = name
        .strip_prefix(['F', 'f'])
        .and_then(|n| n.parse::<u16>().ok())
    {
        return (1..=24).contains(&number).then(|| F1 + number - 1);
    }
    NAMED_KEYS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|&(_, code)| code)
}

impl Hotkey {
    /// Function and media keys may stand alone; anything else would block typing.
    fn may_stand_alone(key: u16) -> bool {
        (F1..F1 + 24).contains(&key) || (0xB0..=0xB3).contains(&key)
    }
}

impl FromStr for Hotkey {
    type Err = HotkeyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.trim().is_empty() {
            return Err(HotkeyError::Empty);
        }
        let mut hotkey = Self {
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
            key: 0,
        };
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => hotkey.ctrl = true,
                "alt" => hotkey.alt = true,
                "shift" => hotkey.shift = true,
                "win" | "windows" => hotkey.win = true,
                _ => {
                    let code =
                        key_code(part).ok_or_else(|| HotkeyError::UnknownKey(part.to_owned()))?;
                    if hotkey.key != 0 {
                        return Err(HotkeyError::TooManyKeys);
                    }
                    hotkey.key = code;
                }
            }
        }
        if hotkey.key == 0 {
            return Err(HotkeyError::NoKey);
        }
        // Shift alone is not enough: Shift+A is just a capital A.
        if !(hotkey.ctrl || hotkey.alt || hotkey.win) && !Self::may_stand_alone(hotkey.key) {
            return Err(HotkeyError::NeedsModifier);
        }
        Ok(hotkey)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.win, "Win"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        match self.key {
            key @ (0x30..=0x39 | 0x41..=0x5A) => write!(f, "{}", char::from(key as u8)),
            key if (F1..F1 + 24).contains(&key) => write!(f, "F{}", key - F1 + 1),
            key => match NAMED_KEYS.iter().find(|&&(_, code)| code == key) {
                Some((name, _)) => f.write_str(name),
                None => write!(f, "Key{key:#04X}"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_common_combinations() {
        let hotkey: Hotkey = "Ctrl+Alt+Right".parse().unwrap();
        assert_eq!(
            (hotkey.ctrl, hotkey.alt, hotkey.shift, hotkey.win),
            (true, true, false, false)
        );
        assert_eq!(hotkey.key, 0x27);
        assert_eq!(
            " control + shift + k ".parse::<Hotkey>().unwrap().key,
            u16::from(b'K')
        );
    }

    #[test]
    fn survives_a_round_trip() {
        for text in [
            "Ctrl+Alt+Right",
            "Ctrl+Shift+K",
            "Win+F9",
            "F13",
            "MediaNext",
            "Alt+7",
        ] {
            assert_eq!(text.parse::<Hotkey>().unwrap().to_string(), text);
        }
        for &(name, code) in NAMED_KEYS {
            let text = format!("Ctrl+{name}");
            let hotkey: Hotkey = text.parse().unwrap();
            assert_eq!((hotkey.key, hotkey.to_string()), (code, text));
        }
    }

    #[test]
    fn refuses_combinations_that_would_break_typing() {
        assert_eq!("K".parse::<Hotkey>(), Err(HotkeyError::NeedsModifier));
        assert_eq!("Shift+K".parse::<Hotkey>(), Err(HotkeyError::NeedsModifier));
        assert_eq!("Space".parse::<Hotkey>(), Err(HotkeyError::NeedsModifier));
    }

    #[test]
    fn explains_other_mistakes() {
        assert_eq!("".parse::<Hotkey>(), Err(HotkeyError::Empty));
        assert_eq!("Ctrl+Alt".parse::<Hotkey>(), Err(HotkeyError::NoKey));
        assert_eq!("Ctrl+A+B".parse::<Hotkey>(), Err(HotkeyError::TooManyKeys));
        assert_eq!(
            "Ctrl+F25".parse::<Hotkey>(),
            Err(HotkeyError::UnknownKey("F25".into()))
        );
        assert_eq!(
            "Ctrl+".parse::<Hotkey>(),
            Err(HotkeyError::UnknownKey(String::new()))
        );
    }
}
