//! Экономия не меняет план питания системы и не перезаписывает
//! пользовательские ограничения. Неизвестный источник считаем сетью.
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
    pub minutes: u32,
    pub keep: u32,
}
impl Budget {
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
            minutes: cap(minutes),
            keep: cap(keep),
        }
    }
}

#[derive(Default)]
pub struct Source {
    battery: bool,
    checked: Option<Instant>,
}
impl Source {
    pub fn refresh(&mut self, mode: Energy) -> bool {
        if mode != Energy::Battery {
            self.checked = None;
            return false;
        }
        if self
            .checked
            .is_some_and(|x| x.elapsed() < Duration::from_secs(30))
        {
            return false;
        }
        self.checked = Some(Instant::now());
        let next = on_battery();
        let change = next != self.battery;
        self.battery = next;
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
