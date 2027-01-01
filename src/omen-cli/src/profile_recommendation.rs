use anyhow::{Context, Result};
use futures::StreamExt;
use omen_types::{BatteryStatus, PowerProxy, SysMonProxy, SystemStats, TelemetryUpdatedStream};
use serde::Deserialize;
use std::time::Duration;
use zbus::Connection;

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
            && (matches!(s.cpu_load, 0.8..=1.0) || matches!(s.gpu_load, 0.8..=1.0))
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
        let ac_heavy = [sample(true, 0.9), sample(true, 0.8)];
        assert_eq!(suggested_profile(&ac_heavy).0, "performance");
        let gpu_heavy = SystemStats {
            gpu_load: 0.9,
            ..sample(true, 0.1)
        };
        assert_eq!(suggested_profile(&[gpu_heavy]).0, "performance");
        assert_eq!(suggested_profile(&[sample(true, 0.7)]).0, "balanced");
        assert_eq!(
            suggested_profile(&[sample(true, 0.95), sample(false, 0.95)]).0,
            "power-saver"
        );
        assert_eq!(suggested_profile(&[SystemStats::default()]).0, "balanced");
        assert!(supports_profile(&["quiet".into()], "power-saver"));
        assert!(!supports_profile(&["balanced".into()], "performance"));
    }
}
