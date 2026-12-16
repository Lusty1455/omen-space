//! Macro key lookup table codec (AT Set 1) for HP OMEN laptop macro keys.
//!
//! Per the 88F7 DSDT `_QE4` handler, the 4096-byte `OFDA` buffer is a packed
//! array of 30 length-prefixed records (5 layers x 6 keys). Each record's
//! first byte is its total byte length (including the length byte itself, up
//! to `0xA0` = 160 bytes for `KPFT`/`PKMC`). Scancodes follow AT Set 1; keys
//! with an `E0` prefix are encoded as two bytes for both make and break.

use serde::{Deserialize, Serialize};

pub const MACRO_LAYERS: usize = 5;
pub const MACRO_KEYS_PER_LAYER: usize = 6;
/// Maximum byte length of a single slot in `_QE4` (`Name (KPFT, Buffer (0xA0){})`).
pub const MACRO_SLOT_SIZE: usize = 0xa0;
pub const MACRO_TABLE_SIZE: usize = 4096;
pub const DEFAULT_MACRO_SCANCODES: [u8; MACRO_KEYS_PER_LAYER] =
    [0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d];

/// Physical layer order in `OFDA` as remapped by `_QE4`:
/// - records  1..=6  -> PKPS 0x81..=0x86 (Layer 1 / index 0)
/// - records  7..=12 -> PKPS 0xB1..=0xB6 (Layer 4 / index 3)
/// - records 13..=18 -> PKPS 0xC1..=0xC6 (Layer 5 / index 4)
/// - records 19..=24 -> PKPS 0xA1..=0xA6 (Layer 3 / index 2)
/// - records 25..=30 -> PKPS 0x91..=0x96 (Layer 2 / index 1)
const OFDA_LAYER_ORDER: [usize; MACRO_LAYERS] = [0, 3, 4, 2, 1];

const BREAK_BIT: u8 = 0x80;
const E0_PREFIX: u8 = 0xe0;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroStep {
    pub key: String,
    pub pressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MacroBinding {
    Default,
    Shortcut { keys: Vec<String> },
    Sequence { steps: Vec<MacroStep> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MacroConfig {
    pub version: u32,
    pub layers: [[MacroBinding; MACRO_KEYS_PER_LAYER]; MACRO_LAYERS],
}

impl Default for MacroConfig {
    fn default() -> Self {
        Self {
            version: 1,
            layers: std::array::from_fn(|_| std::array::from_fn(|_| MacroBinding::Default)),
        }
    }
}

/// Keys we can encode safely: valid AT Set 1 make codes below the
/// firmware-unsupported 0x64..=0x69 (F13-F18) range.
fn scancode_supported(scancode: u8) -> bool {
    (0x01..=0x63).contains(&scancode) && !(0x64..=0x69).contains(&scancode)
}

/// AT Set 1 key encoding. `Pause` is a self-releasing 6-byte make sequence
/// with no separate break code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AtSet1Key {
    Standard { extended: bool, scancode: u8 },
    Pause,
}

const PAUSE_MAKE_SEQUENCE: [u8; 6] = [0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5];

fn lookup_at_set1_key(name: &str) -> Option<AtSet1Key> {
    let key = name.trim().to_ascii_lowercase();
    let (extended, scancode) = match key.as_str() {
        "a" => (false, 0x1e),
        "b" => (false, 0x30),
        "c" => (false, 0x2e),
        "d" => (false, 0x20),
        "e" => (false, 0x12),
        "f" => (false, 0x21),
        "g" => (false, 0x22),
        "h" => (false, 0x23),
        "i" => (false, 0x17),
        "j" => (false, 0x24),
        "k" => (false, 0x25),
        "l" => (false, 0x26),
        "m" => (false, 0x32),
        "n" => (false, 0x31),
        "o" => (false, 0x18),
        "p" => (false, 0x19),
        "q" => (false, 0x10),
        "r" => (false, 0x13),
        "s" => (false, 0x1f),
        "t" => (false, 0x14),
        "u" => (false, 0x16),
        "v" => (false, 0x2f),
        "w" => (false, 0x11),
        "x" => (false, 0x2d),
        "y" => (false, 0x15),
        "z" => (false, 0x2c),
        "0" => (false, 0x0b),
        "1" => (false, 0x02),
        "2" => (false, 0x03),
        "3" => (false, 0x04),
        "4" => (false, 0x05),
        "5" => (false, 0x06),
        "6" => (false, 0x07),
        "7" => (false, 0x08),
        "8" => (false, 0x09),
        "9" => (false, 0x0a),
        "f1" => (false, 0x3b),
        "f2" => (false, 0x3c),
        "f3" => (false, 0x3d),
        "f4" => (false, 0x3e),
        "f5" => (false, 0x3f),
        "f6" => (false, 0x40),
        "f7" => (false, 0x41),
        "f8" => (false, 0x42),
        "f9" => (false, 0x43),
        "f10" => (false, 0x44),
        "f11" => (false, 0x57),
        "f12" => (false, 0x58),
        "esc" => (false, 0x01),
        "tab" => (false, 0x0f),
        "enter" => (false, 0x1c),
        "space" => (false, 0x39),
        "backspace" => (false, 0x0e),
        "capslock" => (false, 0x3a),
        "minus" => (false, 0x0c),
        "equal" => (false, 0x0d),
        "leftbrace" => (false, 0x1a),
        "rightbrace" => (false, 0x1b),
        "backslash" => (false, 0x2b),
        "semicolon" => (false, 0x27),
        "apostrophe" => (false, 0x28),
        "grave" => (false, 0x29),
        "comma" => (false, 0x33),
        "dot" => (false, 0x34),
        "slash" => (false, 0x35),
        "ctrl" | "lctrl" => (false, 0x1d),
        "rctrl" => (true, 0x1d),
        "shift" | "lshift" => (false, 0x2a),
        "rshift" => (false, 0x36),
        "alt" | "lalt" => (false, 0x38),
        "ralt" => (true, 0x38),
        "super" | "meta" | "lsuper" => (true, 0x5b),
        "up" => (true, 0x48),
        "down" => (true, 0x50),
        "left" => (true, 0x4b),
        "right" => (true, 0x4d),
        "insert" => (true, 0x52),
        "delete" => (true, 0x53),
        "home" => (true, 0x47),
        "end" => (true, 0x4f),
        "pageup" => (true, 0x49),
        "pagedown" => (true, 0x51),
        "kp0" => (false, 0x52),
        "kp1" => (false, 0x4f),
        "kp2" => (false, 0x50),
        "kp3" => (false, 0x51),
        "kp4" => (false, 0x4b),
        "kp5" => (false, 0x4c),
        "kp6" => (false, 0x4d),
        "kp7" => (false, 0x47),
        "kp8" => (false, 0x48),
        "kp9" => (false, 0x49),
        "printscreen" | "print" | "sysrq" => (true, 0x37),
        "scrolllock" => (false, 0x46),
        "numlock" => (false, 0x45),
        "menu" => (true, 0x5d),
        "playpause" | "audiopause" | "audioplay" => (true, 0x22),
        "stop" | "audiostop" => (true, 0x24),
        "prevtrack" | "audioprev" => (true, 0x10),
        "nexttrack" | "audionext" => (true, 0x19),
        "mute" | "audiomute" => (true, 0x20),
        "volumedown" => (true, 0x2e),
        "volumeup" => (true, 0x30),
        "pause" => return Some(AtSet1Key::Pause),
        _ => return None,
    };
    if scancode_supported(scancode) {
        Some(AtSet1Key::Standard { extended, scancode })
    } else {
        None
    }
}

/// Map a canonical key name (case-insensitive) to `(is_extended_e0, scancode)`.
///
/// Returns `None` for `pause`, whose 6-byte AT Set 1 sequence has no single
/// `(extended, scancode)` representation; use [`is_supported_macro_key`] for
/// full key validation.
pub fn key_name_to_at_set1(name: &str) -> Option<(bool, u8)> {
    match lookup_at_set1_key(name)? {
        AtSet1Key::Standard { extended, scancode } => Some((extended, scancode)),
        AtSet1Key::Pause => None,
    }
}

/// Whether `name` is accepted by the macro encoder (including `pause`).
pub fn is_supported_macro_key(name: &str) -> bool {
    lookup_at_set1_key(name).is_some()
}

/// Map a Linux `input-event-codes.h` evdev keycode to a canonical macro key name.
pub fn evdev_code_to_macro_key(code: u16) -> Option<&'static str> {
    Some(match code {
        1 => "esc",
        2 => "1",
        3 => "2",
        4 => "3",
        5 => "4",
        6 => "5",
        7 => "6",
        8 => "7",
        9 => "8",
        10 => "9",
        11 => "0",
        12 => "minus",
        13 => "equal",
        14 => "backspace",
        15 => "tab",
        16 => "q",
        17 => "w",
        18 => "e",
        19 => "r",
        20 => "t",
        21 => "y",
        22 => "u",
        23 => "i",
        24 => "o",
        25 => "p",
        26 => "leftbrace",
        27 => "rightbrace",
        28 => "enter",
        29 => "lctrl",
        30 => "a",
        31 => "s",
        32 => "d",
        33 => "f",
        34 => "g",
        35 => "h",
        36 => "j",
        37 => "k",
        38 => "l",
        39 => "semicolon",
        40 => "apostrophe",
        41 => "grave",
        42 => "lshift",
        43 => "backslash",
        44 => "z",
        45 => "x",
        46 => "c",
        47 => "v",
        48 => "b",
        49 => "n",
        50 => "m",
        51 => "comma",
        52 => "dot",
        53 => "slash",
        54 => "rshift",
        56 => "lalt",
        57 => "space",
        58 => "capslock",
        59 => "f1",
        60 => "f2",
        61 => "f3",
        62 => "f4",
        63 => "f5",
        64 => "f6",
        65 => "f7",
        66 => "f8",
        67 => "f9",
        68 => "f10",
        69 => "numlock",
        70 => "scrolllock",
        71 => "kp7",
        72 => "kp8",
        73 => "kp9",
        75 => "kp4",
        76 => "kp5",
        77 => "kp6",
        79 => "kp1",
        80 => "kp2",
        81 => "kp3",
        82 => "kp0",
        87 => "f11",
        88 => "f12",
        96 => "enter",
        97 => "rctrl",
        99 => "printscreen",
        100 => "ralt",
        102 => "home",
        103 => "up",
        104 => "pageup",
        105 => "left",
        106 => "right",
        107 => "end",
        108 => "down",
        109 => "pagedown",
        110 => "insert",
        111 => "delete",
        113 => "mute",
        114 => "volumedown",
        115 => "volumeup",
        119 => "pause",
        125 => "lsuper",
        126 => "super",
        127 => "menu",
        163 => "nexttrack",
        164 => "playpause",
        165 => "prevtrack",
        166 => "stop",
        _ => return None,
    })
}

fn key_code(name: &str) -> Result<AtSet1Key, String> {
    lookup_at_set1_key(name).ok_or_else(|| format!("Unsupported key: {name}"))
}

fn push_make(out: &mut Vec<u8>, code: AtSet1Key) {
    match code {
        AtSet1Key::Standard { extended, scancode } => {
            if extended {
                out.push(E0_PREFIX);
            }
            out.push(scancode);
        }
        AtSet1Key::Pause => out.extend_from_slice(&PAUSE_MAKE_SEQUENCE),
    }
}

fn push_break(out: &mut Vec<u8>, code: AtSet1Key) {
    match code {
        AtSet1Key::Standard { extended, scancode } => {
            if extended {
                out.push(E0_PREFIX);
            }
            out.push(scancode | BREAK_BIT);
        }
        AtSet1Key::Pause => {}
    }
}

fn encode_binding(binding: &MacroBinding, key_index: usize) -> Result<Vec<u8>, String> {
    // Byte 0 is filled with the total record length (including byte 0 itself).
    let mut slot = vec![0u8];
    match binding {
        MacroBinding::Default => {
            let sc = DEFAULT_MACRO_SCANCODES[key_index];
            slot.push(sc);
            slot.push(sc | BREAK_BIT);
        }
        MacroBinding::Shortcut { keys } => {
            if keys.is_empty() {
                return Err("Shortcut binding has no keys".to_string());
            }
            let mut codes = Vec::with_capacity(keys.len());
            for key in keys {
                codes.push(key_code(key)?);
            }
            for &code in &codes {
                push_make(&mut slot, code);
            }
            for &code in codes.iter().rev() {
                push_break(&mut slot, code);
            }
        }
        MacroBinding::Sequence { steps } => {
            if steps.is_empty() {
                return Err("Sequence binding has no steps".to_string());
            }
            let mut codes = Vec::with_capacity(steps.len());
            for step in steps {
                let code = key_code(&step.key)?;
                codes.push((code, step.pressed));
            }
            for (code, pressed) in codes {
                if pressed {
                    push_make(&mut slot, code);
                } else {
                    push_break(&mut slot, code);
                }
            }
        }
    }
    if slot.len() < 2 {
        return Err("Macro binding produced no scancodes".to_string());
    }
    if slot.len() > MACRO_SLOT_SIZE {
        return Err(format!(
            "Macro slot exceeds {MACRO_SLOT_SIZE} bytes ({} bytes)",
            slot.len()
        ));
    }
    slot[0] = slot.len() as u8;
    Ok(slot)
}

/// Encode a full macro configuration into the packed 4096-byte EC `OFDA` table.
pub fn encode_macro_table(config: &MacroConfig) -> Result<Vec<u8>, String> {
    let mut table = vec![0u8; MACRO_TABLE_SIZE];
    let mut offset = 0usize;
    for &layer_idx in &OFDA_LAYER_ORDER {
        for (key_idx, binding) in config.layers[layer_idx].iter().enumerate() {
            let slot = encode_binding(binding, key_idx)?;
            if offset + slot.len() > MACRO_TABLE_SIZE {
                return Err(format!(
                    "Packed macro table exceeds {MACRO_TABLE_SIZE} bytes"
                ));
            }
            table[offset..offset + slot.len()].copy_from_slice(&slot);
            offset += slot.len();
        }
    }
    Ok(table)
}

/// Human-readable key name for a canonical AT Set 1 key identifier.
pub fn format_key_name(key: &str) -> String {
    let trimmed = key.trim();
    let normalized = trimmed.to_ascii_lowercase();
    match normalized.as_str() {
        "ctrl" | "lctrl" | "rctrl" => "Ctrl".to_string(),
        "shift" | "lshift" | "rshift" => "Shift".to_string(),
        "alt" | "lalt" | "ralt" => "Alt".to_string(),
        "super" | "lsuper" | "meta" => "Super".to_string(),
        "esc" => "Esc".to_string(),
        "enter" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "space" => "Space".to_string(),
        "backspace" => "Backspace".to_string(),
        "capslock" => "Caps Lock".to_string(),
        "insert" => "Insert".to_string(),
        "delete" => "Delete".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "pageup" => "Page Up".to_string(),
        "pagedown" => "Page Down".to_string(),
        "pause" => "Pause".to_string(),
        "printscreen" | "print" | "sysrq" => "PrintScreen".to_string(),
        "scrolllock" => "ScrollLock".to_string(),
        "numlock" => "NumLock".to_string(),
        "menu" => "Menu".to_string(),
        "playpause" | "audiopause" | "audioplay" => "Play/Pause".to_string(),
        "stop" | "audiostop" => "Stop".to_string(),
        "prevtrack" | "audioprev" => "Prev".to_string(),
        "nexttrack" | "audionext" => "Next".to_string(),
        "mute" | "audiomute" => "Mute".to_string(),
        "volumedown" => "Vol Down".to_string(),
        "volumeup" => "Vol Up".to_string(),
        "minus" => "-".to_string(),
        "equal" => "=".to_string(),
        "leftbrace" => "[".to_string(),
        "rightbrace" => "]".to_string(),
        "backslash" => "\\".to_string(),
        "semicolon" => ";".to_string(),
        "apostrophe" => "'".to_string(),
        "grave" => "`".to_string(),
        "comma" => ",".to_string(),
        "dot" => ".".to_string(),
        "slash" => "/".to_string(),
        other => {
            if let Some(rest) = other.strip_prefix("kp")
                && !rest.is_empty()
            {
                return format!("Num {}", rest.to_ascii_uppercase());
            }
            if let Some(rest) = other.strip_prefix('f')
                && !rest.is_empty()
                && rest.chars().all(|c| c.is_ascii_digit())
            {
                return format!("F{rest}");
            }
            if other.chars().count() == 1 {
                return other.to_ascii_uppercase();
            }
            let mut chars = normalized.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = first.to_ascii_uppercase().to_string();
                    out.push_str(chars.as_str());
                    out
                }
                None => trimmed.to_string(),
            }
        }
    }
}

/// Format a shortcut key chord with ` + ` separators (e.g. `Alt + Super + V`).
pub fn format_shortcut_keys(keys: &[String]) -> String {
    keys.iter()
        .map(|key| format_key_name(key))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Format a macro key sequence as press/release tokens separated by spaces.
pub fn format_sequence_steps(steps: &[MacroStep]) -> String {
    steps
        .iter()
        .map(|step| {
            let key = format_key_name(&step.key);
            if step.pressed { key } else { format!("-{key}") }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Default firmware key name for a P1-P6 macro key (`F13`..`F18`).
pub fn default_macro_key_name(key_index: usize) -> String {
    format!("F{}", 13usize.saturating_add(key_index))
}

impl MacroBinding {
    /// Human-readable label for UI display. `key_index` is 0-based.
    pub fn display_label(&self, key_index: usize) -> String {
        match self {
            MacroBinding::Default => {
                format!("Default ({})", default_macro_key_name(key_index))
            }
            MacroBinding::Shortcut { keys } => {
                if keys.is_empty() {
                    "Empty shortcut".to_string()
                } else {
                    format_shortcut_keys(keys)
                }
            }
            MacroBinding::Sequence { steps } => {
                if steps.is_empty() {
                    "Empty sequence".to_string()
                } else {
                    format!("Sequence: {}", format_sequence_steps(steps))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walk the packed `OFDA` table using the exact same logic as DSDT `_QE4`.
    fn extract_ofda_record(table: &[u8], record_index_0based: usize) -> &[u8] {
        let mut offset = 0usize;
        for _ in 0..record_index_0based {
            let len = table[offset] as usize;
            assert!(len > 0, "record length must be non-zero");
            offset += len;
        }
        let len = table[offset] as usize;
        &table[offset..offset + len]
    }

    #[test]
    fn default_table_has_expected_slots() {
        let table = encode_macro_table(&MacroConfig::default()).expect("encode default table");
        assert_eq!(table.len(), MACRO_TABLE_SIZE);
        assert_eq!(extract_ofda_record(&table, 0), &[0x03, 0x4f, 0xcf]);
        assert_eq!(extract_ofda_record(&table, 1), &[0x03, 0x50, 0xd0]);
        assert_eq!(extract_ofda_record(&table, 8), &[0x03, 0x51, 0xd1]);
        assert_eq!(extract_ofda_record(&table, 29), &[0x03, 0x4d, 0xcd]);
        // 30 default records * 3 bytes = 90 bytes; remaining bytes are zero.
        assert!(table[90..].iter().all(|&b| b == 0));
    }

    #[test]
    fn shortcut_with_modifiers_encodes_make_then_reverse_break() {
        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["ctrl".into(), "shift".into(), "a".into()],
        };
        let table = encode_macro_table(&cfg).expect("encode shortcut");
        // 1 length byte + 3 make + 3 break = 7 bytes (0x07).
        assert_eq!(
            extract_ofda_record(&table, 0),
            &[0x07, 0x1d, 0x2a, 0x1e, 0x9e, 0xaa, 0x9d]
        );
        // Next record (L1 P2) immediately follows at offset 7.
        assert_eq!(extract_ofda_record(&table, 1), &[0x03, 0x50, 0xd0]);
    }

    #[test]
    fn e0_extended_keys_encode_with_prefix() {
        assert_eq!(key_name_to_at_set1("Up"), Some((true, 0x48)));
        assert_eq!(key_name_to_at_set1("RCTRL"), Some((true, 0x1d)));
        assert_eq!(key_name_to_at_set1("kp5"), Some((false, 0x4c)));
        assert_eq!(key_name_to_at_set1("SUPER"), Some((true, 0x5b)));
        assert_eq!(key_name_to_at_set1("lctrl"), Some((false, 0x1d)));
        assert_eq!(key_name_to_at_set1("delete"), Some((true, 0x53)));
        assert_eq!(key_name_to_at_set1("unknown-key"), None);
        assert_eq!(key_name_to_at_set1(""), None);

        let mut cfg = MacroConfig::default();
        cfg.layers[0][1] = MacroBinding::Shortcut {
            keys: vec!["rctrl".into(), "up".into()],
        };
        let table = encode_macro_table(&cfg).expect("encode e0 shortcut");
        // 1 length byte + 4 make + 4 break = 9 bytes (0x09).
        assert_eq!(
            extract_ofda_record(&table, 1),
            &[0x09, 0xe0, 0x1d, 0xe0, 0x48, 0xe0, 0xc8, 0xe0, 0x9d]
        );
        // L1 P3 follows cleanly.
        assert_eq!(extract_ofda_record(&table, 2), &[0x03, 0x51, 0xd1]);
    }

    #[test]
    fn sequence_encodes_make_and_break_steps_in_order() {
        let mut cfg = MacroConfig::default();
        // Layer index 2 (Layer 3) maps to OFDA layer slot 3 (records 18..24).
        cfg.layers[2][4] = MacroBinding::Sequence {
            steps: vec![
                MacroStep {
                    key: "a".into(),
                    pressed: true,
                },
                MacroStep {
                    key: "b".into(),
                    pressed: true,
                },
                MacroStep {
                    key: "b".into(),
                    pressed: false,
                },
                MacroStep {
                    key: "a".into(),
                    pressed: false,
                },
            ],
        };
        let table = encode_macro_table(&cfg).expect("encode sequence");
        let rec_idx = 3 * MACRO_KEYS_PER_LAYER + 4;
        assert_eq!(
            extract_ofda_record(&table, rec_idx),
            &[0x05, 0x1e, 0x30, 0xb0, 0x9e]
        );
    }

    #[test]
    fn rejects_empty_and_overflowing_bindings() {
        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut { keys: vec![] };
        assert!(encode_macro_table(&cfg).is_err());

        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Sequence { steps: vec![] };
        assert!(encode_macro_table(&cfg).is_err());

        // 1 length byte + 80 make + 80 break = 161 bytes > 160 (0xA0).
        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["a".into(); 80],
        };
        assert!(encode_macro_table(&cfg).is_err());

        // 1 length byte + 79 make + 79 break = 159 bytes <= 160.
        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["a".into(); 79],
        };
        assert_eq!(encode_macro_table(&cfg).map(|t| t.len()), Ok(4096));

        // 1 length byte + 160 single-byte steps = 161 bytes > 160.
        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Sequence {
            steps: (0..160)
                .map(|i| MacroStep {
                    key: "a".into(),
                    pressed: i % 2 == 0,
                })
                .collect(),
        };
        assert!(encode_macro_table(&cfg).is_err());
    }

    #[test]
    fn rejects_unknown_keys_in_encoder() {
        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["ctrl".into(), "notakey".into()],
        };
        assert!(encode_macro_table(&cfg).is_err());

        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Sequence {
            steps: vec![MacroStep {
                key: "0x64".into(),
                pressed: true,
            }],
        };
        assert!(encode_macro_table(&cfg).is_err());
    }

    #[test]
    fn pause_special_sequence_is_self_releasing() {
        assert_eq!(PAUSE_MAKE_SEQUENCE, [0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5]);
        assert!(is_supported_macro_key("Pause"));
        assert_eq!(key_name_to_at_set1("pause"), None);

        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["pause".into()],
        };
        let table = encode_macro_table(&cfg).expect("encode pause shortcut");
        assert_eq!(
            extract_ofda_record(&table, 0),
            &[0x07, 0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5]
        );
        // Next record stays aligned after the 6-byte self-releasing sequence.
        assert_eq!(extract_ofda_record(&table, 1), &[0x03, 0x50, 0xd0]);

        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Sequence {
            steps: vec![
                MacroStep {
                    key: "pause".into(),
                    pressed: true,
                },
                MacroStep {
                    key: "pause".into(),
                    pressed: false,
                },
                MacroStep {
                    key: "a".into(),
                    pressed: true,
                },
            ],
        };
        let table = encode_macro_table(&cfg).expect("encode pause sequence");
        assert_eq!(
            extract_ofda_record(&table, 0),
            &[0x08, 0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5, 0x1e]
        );
    }

    #[test]
    fn media_and_special_keys_map_and_encode() {
        let cases = [
            ("printscreen", (true, 0x37)),
            ("print", (true, 0x37)),
            ("sysrq", (true, 0x37)),
            ("scrolllock", (false, 0x46)),
            ("numlock", (false, 0x45)),
            ("menu", (true, 0x5d)),
            ("playpause", (true, 0x22)),
            ("audiopause", (true, 0x22)),
            ("audioplay", (true, 0x22)),
            ("stop", (true, 0x24)),
            ("audiostop", (true, 0x24)),
            ("prevtrack", (true, 0x10)),
            ("audioprev", (true, 0x10)),
            ("nexttrack", (true, 0x19)),
            ("audionext", (true, 0x19)),
            ("mute", (true, 0x20)),
            ("audiomute", (true, 0x20)),
            ("volumedown", (true, 0x2e)),
            ("volumeup", (true, 0x30)),
        ];
        for &(name, expected) in &cases {
            assert_eq!(key_name_to_at_set1(name), Some(expected), "{name}");
            assert!(is_supported_macro_key(name), "{name}");
        }
        assert!(is_supported_macro_key("PAUSE"));
        assert!(!is_supported_macro_key("notakey"));

        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["printscreen".into(), "playpause".into(), "mute".into()],
        };
        let table = encode_macro_table(&cfg).expect("encode media shortcut");
        // 1 + 3*2 make + 3*2 break = 13 bytes (0x0d).
        assert_eq!(
            extract_ofda_record(&table, 0),
            &[
                0x0d, 0xe0, 0x37, 0xe0, 0x22, 0xe0, 0x20, 0xe0, 0xa0, 0xe0, 0xa2, 0xe0, 0xb7
            ]
        );

        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["scrolllock".into(), "numlock".into(), "menu".into()],
        };
        let table = encode_macro_table(&cfg).expect("encode lock/menu shortcut");
        assert_eq!(
            extract_ofda_record(&table, 0),
            &[0x09, 0x46, 0x45, 0xe0, 0x5d, 0xe0, 0xdd, 0xc5, 0xc6]
        );
    }

    #[test]
    fn arrows_map_to_extended_scancodes() {
        let cases = [
            ("up", (true, 0x48)),
            ("down", (true, 0x50)),
            ("left", (true, 0x4b)),
            ("right", (true, 0x4d)),
        ];
        for &(name, expected) in &cases {
            assert_eq!(key_name_to_at_set1(name), Some(expected), "{name}");
            assert!(is_supported_macro_key(name));
        }
        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["up".into(), "down".into(), "left".into(), "right".into()],
        };
        let table = encode_macro_table(&cfg).expect("encode arrows shortcut");
        assert_eq!(
            extract_ofda_record(&table, 0),
            &[
                0x11, 0xe0, 0x48, 0xe0, 0x50, 0xe0, 0x4b, 0xe0, 0x4d, 0xe0, 0xcd, 0xe0, 0xcb, 0xe0,
                0xd0, 0xe0, 0xc8
            ]
        );
    }

    #[test]
    fn evdev_codes_map_to_canonical_names() {
        let cases = [
            (1, "esc"),
            (2, "1"),
            (11, "0"),
            (12, "minus"),
            (13, "equal"),
            (14, "backspace"),
            (15, "tab"),
            (16, "q"),
            (25, "p"),
            (26, "leftbrace"),
            (27, "rightbrace"),
            (28, "enter"),
            (29, "lctrl"),
            (30, "a"),
            (38, "l"),
            (39, "semicolon"),
            (40, "apostrophe"),
            (41, "grave"),
            (42, "lshift"),
            (43, "backslash"),
            (44, "z"),
            (50, "m"),
            (51, "comma"),
            (52, "dot"),
            (53, "slash"),
            (54, "rshift"),
            (56, "lalt"),
            (57, "space"),
            (58, "capslock"),
            (59, "f1"),
            (68, "f10"),
            (69, "numlock"),
            (70, "scrolllock"),
            (71, "kp7"),
            (73, "kp9"),
            (75, "kp4"),
            (77, "kp6"),
            (79, "kp1"),
            (82, "kp0"),
            (87, "f11"),
            (88, "f12"),
            (96, "enter"),
            (97, "rctrl"),
            (99, "printscreen"),
            (100, "ralt"),
            (102, "home"),
            (103, "up"),
            (104, "pageup"),
            (105, "left"),
            (106, "right"),
            (107, "end"),
            (108, "down"),
            (109, "pagedown"),
            (110, "insert"),
            (111, "delete"),
            (113, "mute"),
            (114, "volumedown"),
            (115, "volumeup"),
            (119, "pause"),
            (125, "lsuper"),
            (126, "super"),
            (127, "menu"),
            (163, "nexttrack"),
            (164, "playpause"),
            (165, "prevtrack"),
            (166, "stop"),
        ];
        for &(code, name) in &cases {
            assert_eq!(evdev_code_to_macro_key(code), Some(name), "evdev {code}");
            assert!(is_supported_macro_key(name), "{name}");
        }
        for code in 0u16..=255 {
            if let Some(name) = evdev_code_to_macro_key(code) {
                assert!(
                    is_supported_macro_key(name),
                    "evdev {code} mapped to unsupported {name}"
                );
            }
        }
        assert_eq!(evdev_code_to_macro_key(0), None);
        assert_eq!(evdev_code_to_macro_key(55), None);
        assert_eq!(evdev_code_to_macro_key(74), None);
        assert_eq!(evdev_code_to_macro_key(167), None);
    }

    #[test]
    fn format_key_names_pretty_prints_special_keys() {
        let cases = [
            ("pause", "Pause"),
            ("printscreen", "PrintScreen"),
            ("scrolllock", "ScrollLock"),
            ("numlock", "NumLock"),
            ("menu", "Menu"),
            ("playpause", "Play/Pause"),
            ("stop", "Stop"),
            ("prevtrack", "Prev"),
            ("nexttrack", "Next"),
            ("mute", "Mute"),
            ("volumedown", "Vol Down"),
            ("volumeup", "Vol Up"),
        ];
        for &(key, expected) in &cases {
            assert_eq!(format_key_name(key), expected, "{key}");
        }
    }

    #[test]
    fn json_roundtrip_and_display_labels() {
        let mut cfg = MacroConfig::default();
        assert_eq!(cfg.version, 1);
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["ctrl".into(), "c".into()],
        };
        cfg.layers[0][1] = MacroBinding::Sequence {
            steps: vec![
                MacroStep {
                    key: "a".into(),
                    pressed: true,
                },
                MacroStep {
                    key: "a".into(),
                    pressed: false,
                },
            ],
        };
        let json = serde_json::to_string(&cfg).expect("serialize config");
        assert!(json.contains("\"type\":\"default\""));
        assert!(json.contains("\"type\":\"shortcut\""));
        assert!(json.contains("\"type\":\"sequence\""));
        let parsed: MacroConfig = serde_json::from_str(&json).expect("deserialize config");
        assert_eq!(parsed, cfg);
        assert_eq!(cfg.layers[0][0].display_label(0), "Ctrl + C");
        assert_eq!(cfg.layers[0][1].display_label(1), "Sequence: A -A");
        assert_eq!(MacroBinding::Default.display_label(3), "Default (F16)");
        assert_eq!(
            MacroBinding::Shortcut {
                keys: vec!["alt".into(), "super".into(), "v".into()],
            }
            .display_label(0),
            "Alt + Super + V"
        );
    }

    #[test]
    fn sequence_producing_no_scancodes_is_rejected() {
        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Sequence {
            steps: vec![MacroStep {
                key: "pause".into(),
                pressed: false,
            }],
        };
        let err = encode_macro_table(&cfg).expect_err("pause-only release must be rejected");
        assert!(err.contains("no scancodes"), "{err}");
    }
}
