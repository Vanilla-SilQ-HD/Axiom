//! Экономия не меняет план питания системы и не перезаписывает
//! пользовательские ограничения. Неизвестный источник считаем сетью.
use super::memory::{self, Pressure};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Energy {
    #[default]
    Off,
    Battery,
    Always,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Budget {
    pub energy: bool,
    pub memory: bool,
    pub pressure: Pressure,
    pub minimized: bool,
    pub minutes: u32,
    pub keep: u32,
}
impl Budget {
    fn adapt(mut self, pressure: Pressure) -> Self {
        self.pressure = pressure;
        if pressure != Pressure::Normal {
            // Ноль в настройках оставляет соответствующее ограничение выключенным.
            self.keep = self
                .keep
                .min(if pressure == Pressure::Critical { 1 } else { 2 });
            self.minutes = self.minutes.min(1);
        }
        self
    }
    pub fn idle(self) -> Option<Duration> {
        (self.minutes > 0).then(|| {
            Duration::from_secs(if self.pressure == Pressure::Critical {
                30
            } else {
                60 * u64::from(self.minutes)
            })
        })
    }
    pub fn for_window(mut self, minimized: bool) -> Self {
        self.minimized = minimized;
        self
    }

    fn new(mode: Energy, battery: bool, memory: bool, minutes: u32, keep: u32) -> Self {
        let energy = mode == Energy::Always || mode == Energy::Battery && battery;
        let ceiling = if energy {
            1
        } else if memory {
            2
        } else {
            0
        };
        let cap = |value: u32| {
            if ceiling == 0 {
                value
            } else if value == 0 {
                ceiling
            } else {
                value.min(ceiling)
            }
        };
        Self {
            energy,
            memory,
            pressure: Pressure::Normal,
            minimized: false,
            minutes: cap(minutes),
            keep: cap(keep),
        }
    }
}

#[derive(Default)]
pub struct Source {
    pressure: Pressure,
    mode: Energy,
    battery: bool,
    checked: Option<Instant>,
}
impl Source {
    pub fn refresh(&mut self, mode: Energy) -> bool {
        if mode == self.mode
            && self
                .checked
                .is_some_and(|x| x.elapsed() < Duration::from_secs(25))
        {
            return false;
        }
        self.checked = Some(Instant::now());
        self.mode = mode;
        let pressure = self.pressure.sample(memory::ram());
        let next = mode == Energy::Battery && on_battery();
        let change = next != self.battery || pressure != self.pressure;
        self.battery = next;
        self.pressure = pressure;
        change
    }
    pub fn budget(&self, s: &crate::settings::Settings) -> Budget {
        Budget::new(
            s.energy_saver,
            self.battery,
            s.memory_saver,
            s.sleep_minutes,
            s.live_tabs,
        )
        .adapt(self.pressure)
    }
}

#[cfg(windows)]
fn on_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: указатель действителен до возврата синхронного запроса.
    unsafe {
        GetSystemPowerStatus(&mut status).is_ok()
            && status.ACLineStatus == 0
            && status.BatteryFlag & 128 == 0
    }
}

#[cfg(target_os = "linux")]
fn on_battery() -> bool {
    let Ok(items) = std::fs::read_dir("/sys/class/power_supply") else {
        return false;
    };
    items.flatten().any(|entry| {
        let read =
            |field: &str| std::fs::read_to_string(entry.path().join(field)).unwrap_or_default();
        read("type").trim() == "Battery"
            && read("scope").trim() != "Device"
            && read("status").trim() == "Discharging"
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn on_battery() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_pressure_changes_limits_without_mutating_settings() {
        const MIB: u64 = 1 << 20;
        let mut source = Source::default();
        let mut settings = crate::settings::Settings::default();
        settings.live_tabs = 5;
        settings.sleep_minutes = 10;
        settings.memory_saver = false;
        for (free, keep, seconds) in [
            (1900, 5, 600),
            (1100, 2, 60),
            (500, 1, 30),
            (700, 1, 30),
            (820, 2, 60),
            (1440, 2, 60),
            (1700, 5, 600),
        ] {
            source.pressure = source.pressure.sample(Some((free * MIB, 8192 * MIB)));
            let budget = source.budget(&settings).for_window(true);
            assert_eq!(
                (budget.keep, budget.idle()),
                (keep, Some(Duration::from_secs(seconds)))
            );
            assert!(budget.minimized && !budget.energy);
        }
        assert_eq!((settings.live_tabs, settings.sleep_minutes), (5, 10));
    }

    #[test]
    fn adaptive_limits_do_not_enable_opted_out_timers() {
        let normal = Budget::new(Energy::Off, false, false, 5, 8);
        let low = normal.adapt(Pressure::Low);
        let critical = normal.adapt(Pressure::Critical);
        assert_eq!((low.keep, low.idle()), (2, Some(Duration::from_secs(60))));
        assert_eq!(
            (critical.keep, critical.idle()),
            (1, Some(Duration::from_secs(30)))
        );
        assert_eq!(
            (normal.keep, normal.idle()),
            (8, Some(Duration::from_secs(300)))
        );
        let off = Budget::new(Energy::Off, false, false, 0, 0).adapt(Pressure::Critical);
        assert_eq!((off.keep, off.idle()), (0, None));
        assert!(normal.for_window(true).minimized);
        assert!(!normal.minimized);
    }
    #[test]
    fn source_override_is_temporary_and_respects_stricter_limits() {
        let get = |battery, memory| Budget::new(Energy::Battery, battery, memory, 0, 9);
        assert_eq!((get(false, false).minutes, get(false, false).keep), (0, 9));
        assert_eq!((get(false, true).minutes, get(false, true).keep), (2, 2));
        assert_eq!((get(true, true).minutes, get(true, true).keep), (1, 1));
        assert!(Budget::new(Energy::Always, false, false, 0, 0).energy);
        assert_eq!(Budget::new(Energy::Off, true, true, 15, 1).keep, 1);
        assert_eq!(Budget::new(Energy::Off, true, false, 0, 0).keep, 0);
    }
}
