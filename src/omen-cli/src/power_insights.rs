use anyhow::{ensure, Context, Result};
use futures::StreamExt;
use omen_types::{BatteryStatus, PowerProxy, SysMonProxy, SystemStats, TelemetryUpdatedStream};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    time::{Duration, Instant},
};
use zbus::Connection;

const MAX_GAP: Duration = Duration::from_secs(10);

async fn next_sample(stream: &mut TelemetryUpdatedStream) -> Result<SystemStats> {
    let signal = tokio::time::timeout(Duration::from_secs(12), stream.next())
        .await
        .context("Timed out waiting for OMEN Space telemetry")?
        .context("OMEN Space telemetry stream closed")?;
    Ok(serde_json::from_str(signal.args()?.json_stats())?)
}

#[derive(Deserialize)]
struct Profiles {
    active: String,
    profiles: Vec<String>,
}

fn suggested_profile(samples: &[SystemStats]) -> (&'static str, &'static str) {
    if samples.iter().any(|s| {
        s.battery
            .as_ref()
            .is_some_and(|b| !b.ac_online && matches!(b.status, BatteryStatus::Discharging))
    }) {
        return ("power-saver", "the battery is discharging");
    }
    if samples.iter().all(|s| {
        s.battery.as_ref().is_some_and(|b| b.ac_online)
            && (matches!(s.cpu_load, 80.0..=100.0) || matches!(s.gpu_load, 80.0..=100.0))
    }) {
        return (
            "performance",
            "every sample showed high CPU or GPU load on AC power",
        );
    }
    ("balanced", "the samples favor a general-purpose profile")
}

fn supports_profile(profiles: &[String], target: &str) -> bool {
    profiles.iter().any(|profile| match profile.as_str() {
        "quiet" | "cool" | "low-power" => target == "power-saver",
        other => other == target,
    })
}

pub async fn recommend(conn: &Connection, proxy: &PowerProxy<'_>) -> Result<()> {
    let monitor = SysMonProxy::new(conn).await?;
    let mut stream = monitor.receive_telemetry_updated().await?;
    let mut samples = Vec::with_capacity(3);
    for _ in 0..3 {
        samples.push(next_sample(&mut stream).await?);
    }
    let profiles: Profiles = serde_json::from_str(&proxy.get_power_profile().await?)?;
    let (target, reason) = suggested_profile(&samples);
    println!("Current profile: {}", profiles.active);
    if supports_profile(&profiles.profiles, target) {
        println!("Recommended profile: {target} ({reason}).");
    } else if supports_profile(&profiles.profiles, "balanced") {
        println!("Recommended profile: balanced ({target} is unavailable).");
    } else {
        println!("No recommendation: the daemon did not advertise {target} or balanced.");
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Battery,
    SystemEstimate,
}

fn power(stats: &SystemStats) -> Option<(Source, f64)> {
    let valid = |watts: f64| watts.is_finite() && watts > 0.0;
    if let Some(b) = &stats.battery {
        if !b.ac_online && matches!(b.status, BatteryStatus::Discharging) && valid(b.power_w) {
            return Some((Source::Battery, b.power_w));
        }
    }
    (stats.total_power_partial == Some(false)
        && stats.total_power_estimated == Some(true)
        && valid(stats.total_pwr))
    .then_some((Source::SystemEstimate, stats.total_pwr))
}

#[derive(Serialize, Deserialize)]
struct Interval {
    ended_at: i64,
    source: Source,
    seconds: f64,
    watt_hours: f64,
}

fn interval(
    before: Option<(Source, f64)>,
    after: Option<(Source, f64)>,
    elapsed: Duration,
    ended_at: i64,
) -> Option<Interval> {
    let ((source, first), (next_source, last)) = (before?, after?);
    if source != next_source || elapsed.is_zero() || elapsed > MAX_GAP {
        return None;
    }
    let seconds = elapsed.as_secs_f64();
    Some(Interval {
        ended_at,
        source,
        seconds,
        watt_hours: (first / 2.0 + last / 2.0) * (seconds / 3600.0),
    })
}

fn history_path() -> Result<PathBuf> {
    let dir = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::home_dir().map(|home| home.join(".local/state")))
        .context("Cannot locate the OMEN Space state directory")?;
    Ok(dir.join("omen-space/power-history.jsonl"))
}

pub async fn record(conn: &Connection, count: u32) -> Result<()> {
    let path = history_path()?;
    fs::create_dir_all(path.parent().context("Invalid power history path")?)?;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    file.try_lock()
        .context("Cannot lock power history for recording")?;
    // A recorder interrupted during a write may leave an incomplete last line.
    if file.metadata()?.len() > 0 {
        file.write_all(b"\n")?;
    }
    let monitor = SysMonProxy::new(conn).await?;
    let mut stream = monitor.receive_telemetry_updated().await?;
    let mut previous = power(&next_sample(&mut stream).await?);
    let mut previous_time = Instant::now();
    let mut recorded = 0;
    for _ in 1..count {
        let current = power(&next_sample(&mut stream).await?);
        let now = Instant::now();
        if let Some(row) = interval(
            previous,
            current,
            now - previous_time,
            chrono::Utc::now().timestamp(),
        ) {
            let mut line = serde_json::to_vec(&row)?;
            line.push(b'\n');
            file.write_all(&line)?;
            recorded += 1;
        }
        previous = current;
        previous_time = now;
    }
    println!("Recorded {recorded} power intervals in {}", path.display());
    Ok(())
}

#[derive(Default)]
struct Totals {
    intervals: u64,
    seconds: f64,
    watt_hours: f64,
}

fn summarize(reader: impl BufRead, start: i64, end: i64) -> Result<([Totals; 2], usize)> {
    let mut totals: [Totals; 2] = Default::default();
    let mut skipped = 0;
    for line in reader.lines() {
        let line = line?;
        if line.is_empty() {
            continue;
        }
        let Ok(row) = serde_json::from_str::<Interval>(&line) else {
            skipped += 1;
            continue;
        };
        if !(row.seconds > 0.0 && row.seconds <= MAX_GAP.as_secs_f64() && row.watt_hours >= 0.0) {
            skipped += 1;
            continue;
        }
        if row.ended_at < start || row.ended_at > end {
            continue;
        }
        let bucket = &mut totals[match row.source {
            Source::Battery => 0,
            Source::SystemEstimate => 1,
        }];
        bucket.intervals += 1;
        bucket.seconds += row.seconds;
        bucket.watt_hours += row.watt_hours;
    }
    Ok((totals, skipped))
}

pub fn history(hours: u32) -> Result<()> {
    let file = match fs::File::open(history_path()?) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("No power history yet. Start with omen-cli power record.");
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    let now = chrono::Utc::now().timestamp();
    let (totals, skipped) = summarize(BufReader::new(file), now - i64::from(hours) * 3600, now)?;
    if skipped > 0 {
        eprintln!("Skipped {skipped} unreadable power intervals.");
    }
    ensure!(
        totals.iter().all(|row| row.watt_hours.is_finite()),
        "Invalid energy total"
    );
    if totals.iter().all(|row| row.intervals == 0) {
        println!("No recorded power intervals in the last {hours} hours.");
    }
    for (label, row) in ["Measured battery discharge", "Estimated system power"]
        .into_iter()
        .zip(totals)
    {
        if row.intervals > 0 {
            println!(
                "{label}: {:.4} Wh, {:.1} W average over {:.1} s ({} intervals)",
                row.watt_hours,
                row.watt_hours * 3600.0 / row.seconds,
                row.seconds,
                row.intervals
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use omen_types::BatteryTelemetry;

    fn sample(ac_online: bool, load: f64) -> SystemStats {
        SystemStats {
            cpu_load: load,
            battery: Some(BatteryTelemetry {
                ac_online,
                status: BatteryStatus::Discharging,
                power_w: 36.0,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn recommends_profiles_from_source_and_sustained_load() {
        let ac_heavy = [sample(true, 90.0), sample(true, 80.0)];
        assert_eq!(suggested_profile(&ac_heavy).0, "performance");
        assert_eq!(suggested_profile(&[sample(true, 70.0)]).0, "balanced");
        assert_eq!(
            suggested_profile(&[sample(true, 95.0), sample(false, 95.0)]).0,
            "power-saver"
        );
        assert_eq!(suggested_profile(&[SystemStats::default()]).0, "balanced");
        assert!(supports_profile(&["quiet".into()], "power-saver"));
        assert!(!supports_profile(&["balanced".into()], "performance"));
    }

    #[test]
    fn distinguishes_battery_estimates_and_missing_data() {
        let mut s = sample(true, 30.0);
        s.total_pwr = 80.0;
        s.total_power_estimated = Some(true);
        assert_eq!(power(&s), None);
        s.total_power_partial = Some(false);
        assert_eq!(power(&s), Some((Source::SystemEstimate, 80.0)));
        s.battery.as_mut().unwrap().ac_online = false;
        assert_eq!(power(&s), Some((Source::Battery, 36.0)));
    }

    #[test]
    fn integrates_intervals_without_crossing_gaps_or_sources() {
        let first = Some((Source::Battery, 30.0));
        let last = Some((Source::Battery, 42.0));
        let dt = Duration::from_secs(10);
        let row = interval(first, last, dt, 42).unwrap();
        assert!((row.watt_hours - 0.1).abs() < 1e-12);
        assert!(interval(first, last, dt * 2, 42).is_none());
        assert!(interval(first, None, dt, 42).is_none());
        assert!(interval(first, Some((Source::SystemEstimate, 42.0)), dt, 42).is_none());
        assert!(interval(first, last, Duration::ZERO, 42).is_none());

        let encoded = serde_json::to_string(&row).unwrap();
        let log = format!("{encoded}\nbroken\n\n{encoded}\n");
        let (total, skipped) = summarize(log.as_bytes(), 40, 50).unwrap();
        assert_eq!(total[0].intervals, 2);
        assert_eq!(total[0].seconds, 20.0);
        assert_eq!(total[1].intervals, 0);
        assert_eq!(skipped, 1);
        let (total, _) = summarize(log.as_bytes(), 43, 50).unwrap();
        assert_eq!(total[0].intervals, 0);
    }
}
