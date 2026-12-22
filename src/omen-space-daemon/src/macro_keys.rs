//! Persist and apply the 5x6 macro key table used by HP OMEN laptops.

use log::{info, warn};
use omen_types::macro_keys::{encode_macro_table, MacroConfig};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const SYSFS_MACRO_TABLE_PATH: &str = "/sys/devices/platform/hp-wmi/macro_table";
pub const SYSFS_MACRO_ENABLE_PATH: &str = "/sys/devices/platform/hp-wmi/macro_keys_enable";
pub const SYSFS_MACRO_SOURCE_PATH: &str = "/sys/devices/platform/hp-wmi/macro_keys_source";
pub const CONFIG_PATH: &str = "/etc/omen-space/macros.json";
/// Hard upper bound on incoming D-Bus macro configuration JSON payloads.
pub const MAX_CONFIG_JSON_BYTES: usize = 64 * 1024;

static WRITE_LOCK: Mutex<()> = Mutex::new(());
static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn is_supported() -> bool {
    Path::new(SYSFS_MACRO_TABLE_PATH).exists()
}

pub fn is_toggle_available() -> bool {
    Path::new(SYSFS_MACRO_ENABLE_PATH).exists()
}

fn macro_source_from_paths(source_path: &Path, table_path: &Path) -> String {
    if let Ok(raw) = fs::read_to_string(source_path) {
        match raw.trim() {
            "verified" => return "verified".to_string(),
            "experimental" => return "experimental".to_string(),
            "off" => return "off".to_string(),
            _ => {}
        }
    }
    if table_path.exists() {
        "experimental".to_string()
    } else {
        "off".to_string()
    }
}

pub fn macro_source() -> String {
    macro_source_from_paths(
        Path::new(SYSFS_MACRO_SOURCE_PATH),
        Path::new(SYSFS_MACRO_TABLE_PATH),
    )
}

fn set_hardware_enabled_at(enabled: bool, sysfs_path: &Path) -> Result<(), String> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = OpenOptions::new()
        .write(true)
        .open(sysfs_path)
        .map_err(|e| format!("Failed to open {}: {e}", sysfs_path.display()))?;
    let val = if enabled { b"1\n" } else { b"0\n" };
    file.write_all(val)
        .map_err(|e| format!("Failed to write {}: {e}", sysfs_path.display()))
}

pub fn set_hardware_enabled(enabled: bool) -> Result<(), String> {
    set_hardware_enabled_at(enabled, Path::new(SYSFS_MACRO_ENABLE_PATH))
}

pub(crate) fn parse_config_json(raw: &str) -> Result<MacroConfig, String> {
    if raw.len() > MAX_CONFIG_JSON_BYTES {
        return Err(format!(
            "Macro config JSON exceeds {MAX_CONFIG_JSON_BYTES} bytes ({} bytes)",
            raw.len()
        ));
    }
    let config: MacroConfig =
        serde_json::from_str(raw).map_err(|e| format!("Invalid macro config JSON: {e}"))?;
    encode_macro_table(&config)?;
    Ok(config)
}

/// Settings backup: parse and validate an imported `macros.json` section.
pub(crate) fn validate_backup_section(
    value: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let config: MacroConfig = serde_json::from_value(value).map_err(|e| e.to_string())?;
    encode_macro_table(&config)?;
    serde_json::to_value(&config).map_err(|e| e.to_string())
}

fn load_config_from(path: &Path) -> MacroConfig {
    let Ok(raw) = fs::read_to_string(path) else {
        return MacroConfig::default();
    };
    match parse_config_json(&raw) {
        Ok(config) => config,
        Err(e) => {
            warn!(
                "Macro config at {} is invalid ({e}); using defaults",
                path.display()
            );
            MacroConfig::default()
        }
    }
}

pub fn load_config() -> MacroConfig {
    load_config_from(Path::new(CONFIG_PATH))
}

fn save_config_to(config: &MacroConfig, path: &Path) -> Result<(), String> {
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Failed to serialize macro config: {e}"))?;
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Failed to create {}: {e}", dir.display()))?;
        }
    }
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = path.with_extension(format!("json.tmp.{}.{seq}", std::process::id()));
    let write_res = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp_path)
        .and_then(|mut f| {
            f.write_all(json.as_bytes())?;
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

fn write_table_to(table: &[u8], sysfs_path: &Path) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .open(sysfs_path)
        .map_err(|e| format!("Failed to open {}: {e}", sysfs_path.display()))?;
    file.write_all(table)
        .map_err(|e| format!("Failed to write {}: {e}", sysfs_path.display()))
}

fn apply_and_save_to(
    config: &MacroConfig,
    sysfs_path: &Path,
    config_path: &Path,
) -> Result<(), String> {
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let table = encode_macro_table(config)?;
    write_table_to(&table, sysfs_path)?;
    save_config_to(config, config_path)
}

pub fn apply_and_save(config: &MacroConfig) -> Result<(), String> {
    apply_and_save_to(
        config,
        Path::new(SYSFS_MACRO_TABLE_PATH),
        Path::new(CONFIG_PATH),
    )
}

fn reset_and_save_to(sysfs_path: &Path, config_path: &Path) -> Result<(), String> {
    apply_and_save_to(&MacroConfig::default(), sysfs_path, config_path)
}

pub fn reset_and_save() -> Result<(), String> {
    reset_and_save_to(Path::new(SYSFS_MACRO_TABLE_PATH), Path::new(CONFIG_PATH))
}

pub fn restore_on_startup() {
    if !is_supported() {
        info!("Macro table sysfs node not present; skipping macro restore");
        return;
    }
    let config_path = Path::new(CONFIG_PATH);
    if !config_path.exists() {
        info!("No saved macro config at {CONFIG_PATH}; keeping firmware defaults");
        return;
    }
    let raw = match fs::read_to_string(config_path) {
        Ok(raw) => raw,
        Err(e) => {
            warn!("Failed to read {CONFIG_PATH} ({e}); keeping firmware defaults");
            return;
        }
    };
    let config = match parse_config_json(&raw) {
        Ok(config) => config,
        Err(e) => {
            warn!("Macro config at {CONFIG_PATH} is invalid ({e}); keeping firmware defaults");
            return;
        }
    };
    let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match encode_macro_table(&config)
        .and_then(|table| write_table_to(&table, Path::new(SYSFS_MACRO_TABLE_PATH)))
    {
        Ok(()) => info!("Restored macro key configuration from {CONFIG_PATH}"),
        Err(e) => warn!("Failed to restore macro key configuration: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omen_types::macro_keys::MacroBinding;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "omen-macro-keys-{name}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn macro_keys_config_load_save_roundtrip_and_validation() {
        let dir = temp_dir("roundtrip");
        let config_path = dir.join("macros.json");

        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["ctrl".into(), "c".into()],
        };
        save_config_to(&cfg, &config_path).expect("save config");
        assert_eq!(load_config_from(&config_path), cfg);

        // Corrupt JSON falls back to default.
        fs::write(&config_path, "{ not json").expect("write invalid json");
        assert_eq!(load_config_from(&config_path), MacroConfig::default());

        // Unknown keys / empty shortcut fail validation and fall back to default.
        let mut invalid = MacroConfig::default();
        invalid.layers[0][1] = MacroBinding::Shortcut {
            keys: vec!["notakey".into()],
        };
        save_config_to(&invalid, &config_path).expect("save invalid config");
        assert_eq!(load_config_from(&config_path), MacroConfig::default());

        let raw = serde_json::to_string(&invalid).expect("serialize invalid");
        assert!(parse_config_json(&raw).is_err());
        assert!(parse_config_json("{}").is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn macro_keys_apply_save_and_reset_write_4096_bytes() {
        let dir = temp_dir("apply");
        let sysfs_path = dir.join("macro_table");
        let config_path = dir.join("macros.json");
        fs::write(&sysfs_path, b"").expect("create sysfs file");

        let mut cfg = MacroConfig::default();
        cfg.layers[1][2] = MacroBinding::Shortcut {
            keys: vec!["ctrl".into(), "shift".into(), "a".into()],
        };
        apply_and_save_to(&cfg, &sysfs_path, &config_path).expect("apply config");

        let table = fs::read(&sysfs_path).expect("read table");
        assert_eq!(table.len(), 4096);
        assert_eq!(&table[0..3], &[0x03, 0x4f, 0xcf]);
        // Layer index 1 (Layer 2) is packed as OFDA layer slot 4 (records 24..30);
        // key index 2 is record 26, preceded by 26 default 3-byte records (offset 78).
        let offset = (4 * 6 + 2) * 3;
        assert_eq!(
            &table[offset..offset + 7],
            &[0x07, 0x1d, 0x2a, 0x1e, 0x9e, 0xaa, 0x9d]
        );
        assert_eq!(load_config_from(&config_path), cfg);

        reset_and_save_to(&sysfs_path, &config_path).expect("reset config");
        let table = fs::read(&sysfs_path).expect("read reset table");
        assert_eq!(table.len(), 4096);
        assert_eq!(&table[0..3], &[0x03, 0x4f, 0xcf]);
        assert_eq!(load_config_from(&config_path), MacroConfig::default());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn macro_keys_invalid_config_is_rejected_before_hardware_write() {
        let dir = temp_dir("invalid");
        let sysfs_path = dir.join("macro_table");
        let config_path = dir.join("macros.json");
        fs::write(&sysfs_path, b"").expect("create sysfs file");

        let mut cfg = MacroConfig::default();
        cfg.layers[0][0] = MacroBinding::Shortcut { keys: vec![] };
        assert!(apply_and_save_to(&cfg, &sysfs_path, &config_path).is_err());
        assert!(fs::read(&sysfs_path).expect("read table").is_empty());
        assert!(!config_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn macro_keys_validate_backup_section_accepts_valid_and_rejects_invalid() {
        let mut cfg = MacroConfig::default();
        cfg.layers[2][3] = MacroBinding::Shortcut {
            keys: vec!["ctrl".into(), "alt".into(), "f".into()],
        };
        let value = serde_json::to_value(&cfg).expect("serialize config");
        let validated = validate_backup_section(value).expect("valid config accepted");
        assert_eq!(validated, serde_json::to_value(&cfg).unwrap());

        let mut bad_key = MacroConfig::default();
        bad_key.layers[0][0] = MacroBinding::Shortcut {
            keys: vec!["notakey".into()],
        };
        let err =
            validate_backup_section(serde_json::to_value(&bad_key).expect("serialize invalid key"))
                .expect_err("unknown key must be rejected");
        assert!(
            err.contains("notakey") || err.to_lowercase().contains("key"),
            "{err}"
        );

        let mut empty_shortcut = MacroConfig::default();
        empty_shortcut.layers[4][5] = MacroBinding::Shortcut { keys: vec![] };
        assert!(validate_backup_section(
            serde_json::to_value(&empty_shortcut).expect("serialize empty shortcut")
        )
        .is_err());
    }

    #[test]
    fn macro_keys_rejects_oversized_json_and_saves_mode_0600() {
        use std::os::unix::fs::PermissionsExt;

        let oversized = " ".repeat(MAX_CONFIG_JSON_BYTES + 1);
        let err = parse_config_json(&oversized).expect_err("oversized JSON must be rejected");
        assert!(err.contains("exceeds"), "{err}");

        let dir = temp_dir("perms");
        let config_path = dir.join("macros.json");
        save_config_to(&MacroConfig::default(), &config_path).expect("save config");
        let mode = fs::metadata(&config_path)
            .expect("stat saved config")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn macro_source_and_toggle_write() {
        let dir = temp_dir("source");
        let source_path = dir.join("macro_keys_source");
        let table_path = dir.join("macro_table");

        // No source node and no table -> off.
        assert_eq!(macro_source_from_paths(&source_path, &table_path), "off");

        // No source node but table present -> experimental.
        fs::write(&table_path, b"").expect("create table");
        assert_eq!(
            macro_source_from_paths(&source_path, &table_path),
            "experimental"
        );

        // Source node values win.
        for value in ["verified", "experimental", "off"] {
            fs::write(&source_path, format!("{value}\n")).expect("write source");
            assert_eq!(macro_source_from_paths(&source_path, &table_path), value);
        }
        // Unknown content falls back to node presence.
        fs::write(&source_path, "garbage").expect("write garbage");
        assert_eq!(
            macro_source_from_paths(&source_path, &table_path),
            "experimental"
        );

        let enable_path = dir.join("macro_keys_enable");
        fs::write(&enable_path, b"").expect("create enable node");
        set_hardware_enabled_at(true, &enable_path).expect("enable macro keys");
        assert_eq!(fs::read_to_string(&enable_path).unwrap(), "1\n");
        set_hardware_enabled_at(false, &enable_path).expect("disable macro keys");
        assert_eq!(fs::read_to_string(&enable_path).unwrap(), "0\n");
        assert!(set_hardware_enabled_at(true, &dir.join("missing")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
