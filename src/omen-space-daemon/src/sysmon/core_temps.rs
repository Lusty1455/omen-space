//! Per-core CPU temperatures (Intel `coretemp`) and per-chiplet temperatures
//! (AMD `k10temp` / `zenpower`).
//!
//! Display-only: fan curves stay on the package sensor (`cpu_temp`) so a single
//! hot core does not cause fan surging.
//!
//! Sensors seen once remain in the list with `temp_c: None` when a reading is
//! temporarily missing (for example, parked cores or cores below the reporting
//! floor on newer kernels) so subsequent core labels never shift.
//!
//! Based on the design discussed in #584 (credit to @corruptnova for the
//! `CoreKind`/`Option<i32>` schema, `topology/core_id` mapping, and
//! `cpu_lowpower` discovery).

use omen_types::{CoreKind, CoreTemp};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const RESCAN_EVERY: Duration = Duration::from_secs(10);

static KNOWN_SENSORS: Mutex<KnownSensors> = Mutex::new(KnownSensors {
    sensors: Vec::new(),
    last_scan: None,
});

/// Current per-core or per-chiplet temperatures sorted by numeric label order.
pub(crate) fn current_core_temps() -> Vec<CoreTemp> {
    let mut known = KNOWN_SENSORS.lock().unwrap_or_else(|e| e.into_inner());
    known.read_temps(Path::new("/sys"), Instant::now())
}

#[derive(Default)]
struct KnownSensors {
    sensors: Vec<CoreSensor>,
    last_scan: Option<Instant>,
}

struct CoreSensor {
    label: String,
    number: u32,
    kind: CoreKind,
    input: Option<PathBuf>,
}

impl KnownSensors {
    fn read_temps(&mut self, sys: &Path, now: Instant) -> Vec<CoreTemp> {
        let scan_is_due = self
            .last_scan
            .is_none_or(|last| now.duration_since(last) >= RESCAN_EVERY);
        if scan_is_due {
            self.merge(find_sensors(sys));
            self.last_scan = Some(now);
        }
        self.sensors.iter().map(CoreSensor::read_temp).collect()
    }

    fn merge(&mut self, found: Vec<CoreSensor>) {
        // Clear old input paths so kernels before 6.8 cannot alias a vanished
        // sensor's tempN_input onto a different core.
        for known in &mut self.sensors {
            known.input = None;
        }
        for sensor in found {
            if let Some(known) = self.sensors.iter_mut().find(|k| k.label == sensor.label) {
                *known = sensor;
            } else {
                self.sensors.push(sensor);
            }
        }
        self.sensors.sort_by_key(|s| s.number);
    }
}

impl CoreSensor {
    fn read_temp(&self) -> CoreTemp {
        let millidegrees: Option<i32> = self
            .input
            .as_deref()
            .and_then(|file| read_trimmed(file)?.parse().ok());
        CoreTemp {
            label: self.label.clone(),
            kind: self.kind,
            temp_c: millidegrees.map(|t| t / 1000),
        }
    }
}

fn find_sensors(sys: &Path) -> Vec<CoreSensor> {
    let mut found = Vec::new();
    for hwmon in entries(&sys.join("class/hwmon")) {
        match read_trimmed(&hwmon.join("name")).as_deref() {
            Some("coretemp") => found.extend(intel_cores(sys, &hwmon)),
            Some("k10temp" | "zenpower") => found.extend(amd_chiplets(&hwmon)),
            _ => {}
        }
    }
    found
}

fn intel_cores(sys: &Path, hwmon: &Path) -> Vec<CoreSensor> {
    let p_cores = core_ids(sys, "cpu_core");
    let e_cores = core_ids(sys, "cpu_atom");
    let lp_cores = core_ids(sys, "cpu_lowpower");

    sensors_labelled("Core ", hwmon, |core_id| {
        if p_cores.contains(&core_id) {
            CoreKind::Performance
        } else if e_cores.contains(&core_id) {
            CoreKind::Efficiency
        } else if lp_cores.contains(&core_id) {
            CoreKind::LowPower
        } else {
            CoreKind::Core
        }
    })
}

fn amd_chiplets(hwmon: &Path) -> Vec<CoreSensor> {
    let chiplets = sensors_labelled("Tccd", hwmon, |_| CoreKind::Chiplet);
    // A single chiplet adds no detail beyond the aggregate CPU reading.
    if chiplets.len() <= 1 {
        return Vec::new();
    }
    chiplets
}

fn sensors_labelled(
    prefix: &str,
    hwmon: &Path,
    kind_of: impl Fn(u32) -> CoreKind,
) -> Vec<CoreSensor> {
    let sensor_of = |file: PathBuf| {
        let temp_n = file.file_name()?.to_str()?.strip_suffix("_label")?;
        let label = read_trimmed(&file)?;
        let number = label.strip_prefix(prefix)?.parse().ok()?;
        Some(CoreSensor {
            label,
            number,
            kind: kind_of(number),
            input: Some(hwmon.join(format!("{temp_n}_input"))),
        })
    };
    entries(hwmon).filter_map(sensor_of).collect()
}

/// Map logical CPU numbers from `/sys/devices/<list>/cpus` through
/// `topology/core_id` so they match `coretemp`'s `"Core N"` labels.
fn core_ids(sys: &Path, list: &str) -> Vec<u32> {
    let cpus = read_trimmed(&sys.join("devices").join(list).join("cpus")).unwrap_or_default();
    parse_cpu_list(&cpus)
        .filter_map(|cpu| {
            let rel = format!("devices/system/cpu/cpu{cpu}/topology/core_id");
            read_trimmed(&sys.join(rel))?.parse().ok()
        })
        .collect()
}

fn parse_cpu_list(list: &str) -> impl Iterator<Item = u32> + '_ {
    list.split(',')
        .filter_map(|part| {
            let part = part.trim();
            if part.is_empty() {
                return None;
            }
            let (first, last) = part.split_once('-').unwrap_or((part, part));
            let start: u32 = first.trim().parse().ok()?;
            let end: u32 = last.trim().parse().ok()?;
            (start <= end).then_some(start..=end)
        })
        .flatten()
}

fn read_trimmed(path: &Path) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_string())
}

fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use CoreKind::{Chiplet, Core, Efficiency, LowPower, Performance};

    struct FakeSys(PathBuf);

    impl FakeSys {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("omen-cores-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        fn write(&self, rel: &str, text: &str) {
            let path = self.0.join(rel);
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(path, format!("{text}\n"));
        }

        fn remove(&self, rel: &str) {
            let _ = fs::remove_file(self.0.join(rel));
        }
    }

    impl Drop for FakeSys {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn flat_intel_sorts_naturally_and_skips_package() {
        let sys = FakeSys::new("flat");
        sys.write("class/hwmon/hwmon5/name", "coretemp");
        sys.write("class/hwmon/hwmon5/temp1_label", "Package id 0");
        sys.write("class/hwmon/hwmon5/temp1_input", "62000");
        sys.write("class/hwmon/hwmon5/temp12_label", "Core 10");
        sys.write("class/hwmon/hwmon5/temp12_input", "59000");
        sys.write("class/hwmon/hwmon5/temp4_label", "Core 2");
        sys.write("class/hwmon/hwmon5/temp4_input", "51000");

        let mut known = KnownSensors::default();
        let temps = known.read_temps(&sys.0, Instant::now());
        assert_eq!(
            temps,
            vec![
                CoreTemp {
                    label: "Core 2".into(),
                    kind: Core,
                    temp_c: Some(51),
                },
                CoreTemp {
                    label: "Core 10".into(),
                    kind: Core,
                    temp_c: Some(59),
                },
            ]
        );
    }

    #[test]
    fn hybrid_maps_logical_cpus_via_core_id_and_includes_lowpower() {
        let sys = FakeSys::new("hybrid");
        sys.write("class/hwmon/hwmon3/name", "coretemp");
        sys.write("class/hwmon/hwmon3/temp2_label", "Core 0");
        sys.write("class/hwmon/hwmon3/temp2_input", "70000");
        sys.write("class/hwmon/hwmon3/temp3_label", "Core 8");
        sys.write("class/hwmon/hwmon3/temp3_input", "52000");
        sys.write("class/hwmon/hwmon3/temp4_label", "Core 24");
        sys.write("class/hwmon/hwmon3/temp4_input", "44000");

        // Logical CPU numbers differ from physical core IDs.
        sys.write("devices/cpu_core/cpus", "0-1");
        sys.write("devices/cpu_atom/cpus", "2");
        sys.write("devices/cpu_lowpower/cpus", "3");
        sys.write("devices/system/cpu/cpu0/topology/core_id", "0");
        sys.write("devices/system/cpu/cpu1/topology/core_id", "0");
        sys.write("devices/system/cpu/cpu2/topology/core_id", "8");
        sys.write("devices/system/cpu/cpu3/topology/core_id", "24");

        let mut known = KnownSensors::default();
        let temps = known.read_temps(&sys.0, Instant::now());
        assert_eq!(
            temps,
            vec![
                CoreTemp {
                    label: "Core 0".into(),
                    kind: Performance,
                    temp_c: Some(70),
                },
                CoreTemp {
                    label: "Core 8".into(),
                    kind: Efficiency,
                    temp_c: Some(52),
                },
                CoreTemp {
                    label: "Core 24".into(),
                    kind: LowPower,
                    temp_c: Some(44),
                },
            ]
        );
    }

    #[test]
    fn missing_core_reading_keeps_placeholder_none() {
        let sys = FakeSys::new("missing");
        sys.write("class/hwmon/hwmon5/name", "coretemp");
        sys.write("class/hwmon/hwmon5/temp2_label", "Core 0");
        sys.write("class/hwmon/hwmon5/temp2_input", "48000");
        sys.write("class/hwmon/hwmon5/temp3_label", "Core 1");
        sys.write("class/hwmon/hwmon5/temp3_input", "55000");

        let start = Instant::now();
        let mut known = KnownSensors::default();
        assert_eq!(known.read_temps(&sys.0, start).len(), 2);

        sys.remove("class/hwmon/hwmon5/temp2_label");
        sys.remove("class/hwmon/hwmon5/temp2_input");
        let after = known.read_temps(&sys.0, start + RESCAN_EVERY);
        assert_eq!(
            after,
            vec![
                CoreTemp {
                    label: "Core 0".into(),
                    kind: Core,
                    temp_c: None,
                },
                CoreTemp {
                    label: "Core 1".into(),
                    kind: Core,
                    temp_c: Some(55),
                },
            ]
        );
    }

    #[test]
    fn amd_single_chiplet_is_hidden_and_multi_chiplet_is_kept() {
        let single = FakeSys::new("amd1");
        single.write("class/hwmon/hwmon2/name", "k10temp");
        single.write("class/hwmon/hwmon2/temp1_label", "Tctl");
        single.write("class/hwmon/hwmon2/temp1_input", "60000");
        single.write("class/hwmon/hwmon2/temp3_label", "Tccd1");
        single.write("class/hwmon/hwmon2/temp3_input", "58000");
        assert!(KnownSensors::default()
            .read_temps(&single.0, Instant::now())
            .is_empty());

        let dual = FakeSys::new("amd2");
        dual.write("class/hwmon/hwmon2/name", "zenpower");
        dual.write("class/hwmon/hwmon2/temp3_label", "Tccd1");
        dual.write("class/hwmon/hwmon2/temp3_input", "58000");
        dual.write("class/hwmon/hwmon2/temp4_label", "Tccd2");
        dual.write("class/hwmon/hwmon2/temp4_input", "65000");
        let temps = KnownSensors::default().read_temps(&dual.0, Instant::now());
        assert_eq!(
            temps,
            vec![
                CoreTemp {
                    label: "Tccd1".into(),
                    kind: Chiplet,
                    temp_c: Some(58),
                },
                CoreTemp {
                    label: "Tccd2".into(),
                    kind: Chiplet,
                    temp_c: Some(65),
                },
            ]
        );
    }

    #[test]
    fn parse_cpu_list_handles_ranges_and_whitespace() {
        let parsed: Vec<u32> = parse_cpu_list(" 0-2, 5, , 9-7 ").collect();
        assert_eq!(parsed, vec![0, 1, 2, 5]);
    }
}
