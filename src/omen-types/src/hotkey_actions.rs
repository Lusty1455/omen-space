//! Software hotkey actions for the OMEN key and P1-P6 macro keys.
//!
//! Persisted in `~/.config/omenspace/settings.json` under the
//! `hotkey_actions` object. The calculator key is intentionally NOT
//! configurable here: it stays native `KEY_CALC` so the desktop environment
//! opens the system calculator.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;

/// Maximum allowed byte length of a custom shell command.
pub const MAX_CUSTOM_COMMAND_BYTES: usize = 1024;

/// Settings key under which the actions object is stored.
pub const SETTINGS_KEY: &str = "hotkey_actions";

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Action performed when the OMEN key or a P1-P6 macro key is pressed.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum HotkeyAction {
    /// Hardware default: F13-F18 passthrough for P keys, launch GUI for OMEN.
    #[default]
    Default,
    /// Launch the Omen Space GUI.
    OpenGui,
    /// Toggle the Quick HUD overlay.
    ToggleOverlay,
    /// Cycle through the available power profiles.
    CyclePowerProfile,
    /// Run a user-supplied shell command.
    RunCommand { command: String },
    /// Ignore the key press entirely.
    Disabled,
}

impl HotkeyAction {
    /// Validate the action payload (only custom commands can be invalid).
    pub fn validate(&self) -> Result<(), String> {
        if let Self::RunCommand { command } = self {
            let trimmed = command.trim();
            if trimmed.is_empty() {
                return Err("Custom command must not be empty".to_string());
            }
            if command.len() > MAX_CUSTOM_COMMAND_BYTES {
                return Err(format!(
                    "Custom command exceeds {MAX_CUSTOM_COMMAND_BYTES} bytes ({} bytes)",
                    command.len()
                ));
            }
            if command.contains('\0') {
                return Err("Custom command must not contain NUL bytes".to_string());
            }
        }
        Ok(())
    }

    /// True when the action replaces the hardware macro slot with a
    /// software-handled action.
    pub fn is_custom_software_action(&self) -> bool {
        !matches!(self, Self::Default)
    }
}

/// Per-key software actions for the OMEN key and P1-P6.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyActionsConfig {
    pub omen: HotkeyAction,
    pub p1: HotkeyAction,
    pub p2: HotkeyAction,
    pub p3: HotkeyAction,
    pub p4: HotkeyAction,
    pub p5: HotkeyAction,
    pub p6: HotkeyAction,
}

impl HotkeyActionsConfig {
    /// Resolve an action by key name (`"omen"`, `"p1"`..`"p6"`).
    /// Unknown keys (including `"calc"` and `"overlay"`) return `None`.
    pub fn action_for_key(&self, key_name: &str) -> Option<HotkeyAction> {
        match key_name.trim().to_ascii_lowercase().as_str() {
            "omen" => Some(self.omen.clone()),
            "p1" => Some(self.p1.clone()),
            "p2" => Some(self.p2.clone()),
            "p3" => Some(self.p3.clone()),
            "p4" => Some(self.p4.clone()),
            "p5" => Some(self.p5.clone()),
            "p6" => Some(self.p6.clone()),
            _ => None,
        }
    }

    /// Resolve an action by zero-based P-key index (`0..=5`).
    pub fn action_for_p_index(&self, index: usize) -> Option<&HotkeyAction> {
        match index {
            0 => Some(&self.p1),
            1 => Some(&self.p2),
            2 => Some(&self.p3),
            3 => Some(&self.p4),
            4 => Some(&self.p5),
            5 => Some(&self.p6),
            _ => None,
        }
    }

    /// Set the action for a zero-based P-key index (`0..=5`).
    pub fn set_action_for_p_index(&mut self, index: usize, action: HotkeyAction) {
        match index {
            0 => self.p1 = action,
            1 => self.p2 = action,
            2 => self.p3 = action,
            3 => self.p4 = action,
            4 => self.p5 = action,
            5 => self.p6 = action,
            _ => {}
        }
    }

    /// Read actions from a parsed `settings.json` value, falling back to
    /// defaults for missing or invalid entries.
    pub fn from_settings(json: &Value) -> Self {
        let Some(raw) = json.get(SETTINGS_KEY) else {
            return Self::default();
        };
        let Ok(cfg) = serde_json::from_value::<Self>(raw.clone()) else {
            return Self::default();
        };
        cfg.sanitized()
    }

    /// Persist actions into a `settings.json` object.
    pub fn write_settings(&self, json: &mut Value) {
        if let (Ok(value), Some(obj)) = (serde_json::to_value(self), json.as_object_mut()) {
            obj.insert(SETTINGS_KEY.to_string(), value);
        }
    }

    /// Path to the per-user `settings.json`, if `HOME` is set.
    pub fn user_settings_path() -> Option<PathBuf> {
        std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(".config/omenspace/settings.json"))
    }

    /// Load actions from `~/.config/omenspace/settings.json`.
    pub fn load_from_user_settings() -> Self {
        let Some(path) = Self::user_settings_path() else {
            return Self::default();
        };
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(json) = serde_json::from_str::<Value>(&raw) else {
            return Self::default();
        };
        Self::from_settings(&json)
    }

    /// Save actions into `~/.config/omenspace/settings.json`, preserving
    /// any other keys already present in the file, using an atomic `0600`
    /// temp-file write and rename.
    pub fn save_to_user_settings(&self) -> Result<(), String> {
        let Some(path) = Self::user_settings_path() else {
            return Err("HOME is not set".to_string());
        };
        self.save_to_path(&path)
    }

    pub fn save_to_path(&self, path: &std::path::Path) -> Result<(), String> {
        let mut json: Value = fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
        if !json.is_object() {
            json = Value::Object(serde_json::Map::new());
        }
        self.write_settings(&mut json);
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
        }
        let body = serde_json::to_string_pretty(&json)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp_path = path.with_extension(format!("json.tmp.{}.{seq}", std::process::id()));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        let write_res = opts.open(&tmp_path).and_then(|mut f| {
            f.write_all(body.as_bytes())?;
            f.sync_all()
        });
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Failed to write {}: {e}", tmp_path.display()));
        }
        if let Err(e) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Failed to replace {}: {e}", path.display()));
        }
        Ok(())
    }

    /// Replace any invalid custom command actions with `Disabled` so
    /// malformed settings never reach the tray.
    fn sanitized(mut self) -> Self {
        for action in [
            &mut self.omen,
            &mut self.p1,
            &mut self.p2,
            &mut self.p3,
            &mut self.p4,
            &mut self.p5,
            &mut self.p6,
        ] {
            if action.validate().is_err() {
                *action = HotkeyAction::Disabled;
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roundtrip_settings_json() {
        let mut cfg = HotkeyActionsConfig {
            omen: HotkeyAction::OpenGui,
            ..Default::default()
        };
        cfg.set_action_for_p_index(0, HotkeyAction::ToggleOverlay);
        cfg.set_action_for_p_index(1, HotkeyAction::CyclePowerProfile);
        cfg.set_action_for_p_index(
            2,
            HotkeyAction::RunCommand {
                command: "notify-send hello".to_string(),
            },
        );
        cfg.set_action_for_p_index(5, HotkeyAction::Disabled);

        let mut json = json!({ "overlay_hotkey": "Shift+F2" });
        cfg.write_settings(&mut json);
        // Unrelated settings are preserved.
        assert_eq!(json["overlay_hotkey"], json!("Shift+F2"));

        let restored = HotkeyActionsConfig::from_settings(&json);
        assert_eq!(restored, cfg);
        assert_eq!(restored.action_for_key("omen"), Some(HotkeyAction::OpenGui));
        assert_eq!(
            restored.action_for_key("p1"),
            Some(HotkeyAction::ToggleOverlay)
        );
        assert_eq!(
            restored.action_for_p_index(1),
            Some(&HotkeyAction::CyclePowerProfile)
        );
        assert_eq!(restored.action_for_key("p6"), Some(HotkeyAction::Disabled));
        // Calculator key is not a software action.
        assert_eq!(restored.action_for_key("calc"), None);
    }

    #[test]
    fn validate_rejects_empty_and_oversized_commands() {
        assert!(
            HotkeyAction::RunCommand {
                command: "   ".to_string()
            }
            .validate()
            .is_err()
        );
        assert!(
            HotkeyAction::RunCommand {
                command: "x".repeat(MAX_CUSTOM_COMMAND_BYTES + 1)
            }
            .validate()
            .is_err()
        );
        assert!(
            HotkeyAction::RunCommand {
                command: "echo\0hi".to_string()
            }
            .validate()
            .is_err()
        );
        assert!(
            HotkeyAction::RunCommand {
                command: "notify-send ok".to_string()
            }
            .validate()
            .is_ok()
        );

        // Invalid persisted commands are sanitized to Disabled.
        let json = json!({
            "hotkey_actions": {
                "p1": { "action": "run_command", "command": "" }
            }
        });
        let cfg = HotkeyActionsConfig::from_settings(&json);
        assert_eq!(cfg.p1, HotkeyAction::Disabled);
        assert!(HotkeyAction::OpenGui.is_custom_software_action());
        assert!(!HotkeyAction::Default.is_custom_software_action());
    }

    #[cfg(unix)]
    #[test]
    fn save_to_path_writes_atomically_with_mode_0600() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("omen-hotkey-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");

        let cfg = HotkeyActionsConfig {
            omen: HotkeyAction::CyclePowerProfile,
            ..Default::default()
        };
        cfg.save_to_path(&path).expect("save settings");

        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let raw = fs::read_to_string(&path).expect("read back");
        let parsed: Value = serde_json::from_str(&raw).expect("parse json");
        assert_eq!(
            HotkeyActionsConfig::from_settings(&parsed).omen,
            HotkeyAction::CyclePowerProfile
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
