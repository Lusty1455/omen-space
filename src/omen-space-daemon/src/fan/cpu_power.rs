//! Tells Auto mode when the CPU needs a lot of power.
//!
//! On Victus-S boards the firmware cuts the CPU to about 35 W two minutes after it was given the
//! fans. The CPU can then stay too cool for Auto mode to take them back, so looking at the
//! temperature alone would leave it slow. Only used on boards with `auto_fan_on_cpu_power`.

use std::time::Instant;

/// The energy the CPU has used so far, in microjoules. Starts over from zero now and then.
pub const ENERGY_COUNTER: &str = "/sys/class/powercap/intel-rapl:0/energy_uj";

/// Well above idle, and below what the firmware still allows (34 W on board 8BC2).
const BUSY_WATTS: f64 = 25.0;
/// Readings in a row, one per second, so that just starting a program doesn't count.
const BUSY_READINGS: u32 = 3;

#[derive(Default)]
pub struct CpuPower {
    last: Option<(u64, Instant)>,
    readings_above: u32,
}

impl CpuPower {
    /// Takes a new reading of the energy counter, `None` if there is no counter.
    pub fn is_busy(&mut self, energy_uj: Option<u64>, now: Instant) -> bool {
        let last = std::mem::replace(&mut self.last, energy_uj.map(|energy| (energy, now)));
        if let (Some(energy), Some((last_energy, last_time))) = (energy_uj, last) {
            let seconds = now.duration_since(last_time).as_secs_f64();
            // No answer for the second in which the counter starts over.
            if let Some(used) = energy.checked_sub(last_energy).filter(|_| seconds > 0.0) {
                let watts = used as f64 / 1_000_000.0 / seconds;
                self.readings_above = if watts >= BUSY_WATTS {
                    self.readings_above.saturating_add(1)
                } else {
                    0
                };
            }
        }
        self.readings_above >= BUSY_READINGS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Feeds one reading per second with the given watts, and returns the answer after each.
    fn busy_after(power: &mut CpuPower, start: u64, watts: &[u64]) -> Vec<bool> {
        let (mut energy, mut now) = (start, Instant::now());
        power.is_busy(Some(energy), now);
        watts
            .iter()
            .map(|w| {
                energy += w * 1_000_000;
                now += Duration::from_secs(1);
                power.is_busy(Some(energy), now)
            })
            .collect()
    }

    #[test]
    fn a_cpu_held_at_the_firmware_limit_is_busy() {
        let got = busy_after(&mut CpuPower::default(), 0, &[34, 34, 34, 34]);
        assert_eq!(got, [false, false, true, true]);
    }

    #[test]
    fn idle_and_short_bursts_are_not_busy() {
        let got = busy_after(&mut CpuPower::default(), 0, &[10, 10, 60, 60, 10, 60, 60]);
        assert_eq!(got, [false; 7]);
    }

    #[test]
    fn stops_being_busy_when_the_load_ends() {
        let got = busy_after(&mut CpuPower::default(), 0, &[50, 50, 50, 10]);
        assert_eq!(got, [false, false, true, false]);
    }

    #[test]
    fn a_counter_that_starts_over_changes_nothing() {
        let (mut power, t) = (CpuPower::default(), Instant::now());
        let at = |s| t + Duration::from_secs(s);
        for s in 0..4 {
            power.is_busy(Some(900_000_000 + s * 40_000_000), at(s));
        }
        assert!(power.is_busy(Some(5_000_000), at(4)), "still busy");
        assert!(power.is_busy(Some(45_000_000), at(5)), "and after it");

        let mut idle = CpuPower::default();
        idle.is_busy(Some(900_000_000), at(0));
        assert!(!idle.is_busy(Some(5_000_000), at(1)));
    }

    #[test]
    fn without_a_counter_it_is_never_busy() {
        let (mut power, t) = (CpuPower::default(), Instant::now());
        for s in 0..5 {
            assert!(!power.is_busy(None, t + Duration::from_secs(s)));
        }
    }
}
