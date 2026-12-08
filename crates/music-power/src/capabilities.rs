//! Host hardware and power capability detection for adaptive low-memory budgeting.
//!
//! Reads `/proc/meminfo` and `/sys/class/power_supply/*` on Linux using pure standard
//! library file I/O (zero `unsafe` code, zero network calls) and falls back to safe,
//! conservative defaults on other platforms or restricted containers.

use std::fmt;
use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

/// Upper bound (inclusive, in MiB) for the [`LowMemoryTier::UltraLow1GiB`] tier.
///
/// Systems with 1 GiB to 1.5 GiB total RAM (including 1 GiB SBCs, VMs, and netbooks
/// with shared iGPU RAM) are classified as `UltraLow1GiB`.
pub const ULTRA_LOW_MEMORY_MAX_MIB: u64 = 1_536;

/// Upper bound (inclusive, in MiB) for the [`LowMemoryTier::Low2GiB`] tier.
///
/// Systems with > 1.5 GiB and <= 2.5 GiB total RAM are classified as `Low2GiB`.
pub const LOW_MEMORY_MAX_MIB: u64 = 2_560;

/// Conservative fallback total RAM (MiB) used when OS memory probing is unavailable.
pub const FALLBACK_TOTAL_RAM_MIB: u64 = 4_096;

/// Conservative fallback available RAM (MiB) used when OS memory probing is unavailable.
pub const FALLBACK_AVAILABLE_RAM_MIB: u64 = 2_048;

/// Detected electrical power source of the host device.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PowerSource {
    /// Connected to mains / AC power.
    Ac,
    /// Running on battery power (discharging).
    Battery,
    /// Power source could not be determined (e.g., desktop without ACPI supply or non-Linux).
    #[default]
    Unknown,
}

impl PowerSource {
    /// Stable lowercase identifier for serialization and diagnostics.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ac => "ac",
            Self::Battery => "battery",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for PowerSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Host memory tier used to clamp cache sizes, decode concurrency, and visual effects.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LowMemoryTier {
    /// Ultra-constrained 1 GiB-class device (`<= 1536 MiB` total RAM).
    UltraLow1GiB,
    /// Constrained 2 GiB-class device (`<= 2560 MiB` total RAM).
    Low2GiB,
    /// Standard desktop or laptop device (`> 2560 MiB` total RAM).
    Standard,
}

impl LowMemoryTier {
    /// Classifies a host into a [`LowMemoryTier`] from total physical RAM in MiB.
    #[must_use]
    pub const fn from_total_ram_mib(total_ram_mib: u64) -> Self {
        if total_ram_mib <= ULTRA_LOW_MEMORY_MAX_MIB {
            Self::UltraLow1GiB
        } else if total_ram_mib <= LOW_MEMORY_MAX_MIB {
            Self::Low2GiB
        } else {
            Self::Standard
        }
    }

    /// Stable lowercase identifier for serialization and diagnostics.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UltraLow1GiB => "ultra_low_1gib",
            Self::Low2GiB => "low_2gib",
            Self::Standard => "standard",
        }
    }

    /// Human-readable display label.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::UltraLow1GiB => "Ultra-Low Memory (<= 1.5 GiB)",
            Self::Low2GiB => "Low Memory (<= 2.5 GiB)",
            Self::Standard => "Standard Memory (> 2.5 GiB)",
        }
    }
}

impl fmt::Display for LowMemoryTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Raw sysfs reading from a single `/sys/class/power_supply/<name>` directory.
///
/// Exposed publicly so power classification logic can be tested deterministically
/// without depending on host hardware state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerSupplyReading {
    /// Supply type from `type` (e.g., `"Mains"`, `"Battery"`, `"USB"`).
    pub supply_type: Option<String>,
    /// Value of `online` (`Some(true)` for `"1"`, `Some(false)` for `"0"`).
    pub online: Option<bool>,
    /// Battery status from `status` (e.g., `"Discharging"`, `"Charging"`, `"Full"`).
    pub status: Option<String>,
    /// Battery charge percentage from `capacity` (`0..=100`).
    pub capacity_percent: Option<u8>,
}

/// Snapshot of host memory, logical CPU count, and power state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemCapabilities {
    /// Total physical RAM in MiB.
    pub total_ram_mib: u64,
    /// Currently available RAM in MiB (clamped `<= total_ram_mib`).
    pub available_ram_mib: u64,
    /// Number of logical CPU cores (always `>= 1`).
    pub logical_cpu_cores: usize,
    /// Active power source (AC, Battery, or Unknown).
    pub power_source: PowerSource,
    /// Optional battery charge percentage (`0..=100`) if a battery is present.
    pub battery_percent: Option<u8>,
    /// Classified memory tier derived from `total_ram_mib`.
    pub memory_tier: LowMemoryTier,
}

impl SystemCapabilities {
    /// Constructs a validated [`SystemCapabilities`] snapshot.
    #[must_use]
    pub fn new(
        total_ram_mib: u64,
        available_ram_mib: u64,
        logical_cpu_cores: usize,
        power_source: PowerSource,
    ) -> Self {
        let clamped_avail = available_ram_mib.min(total_ram_mib);
        let cores = logical_cpu_cores.max(1);
        let memory_tier = LowMemoryTier::from_total_ram_mib(total_ram_mib);
        Self {
            total_ram_mib,
            available_ram_mib: clamped_avail,
            logical_cpu_cores: cores,
            power_source,
            battery_percent: None,
            memory_tier,
        }
    }

    /// Attaches a battery charge percentage (clamped to `0..=100`).
    #[must_use]
    pub fn with_battery_percent(mut self, percent: u8) -> Self {
        self.battery_percent = Some(percent.min(100));
        self
    }

    /// Detects host capabilities using OS facilities (`/proc/meminfo` and
    /// `/sys/class/power_supply/*` on Linux) with safe fallbacks elsewhere.
    #[must_use]
    pub fn detect() -> Self {
        let logical_cpu_cores = std::thread::available_parallelism()
            .map(NonZeroUsize::get)
            .unwrap_or(1);
        let (total_ram_mib, available_ram_mib) =
            detect_ram_mib().unwrap_or((FALLBACK_TOTAL_RAM_MIB, FALLBACK_AVAILABLE_RAM_MIB));
        let (power_source, battery_percent) = detect_power_source();

        let mut caps = Self::new(
            total_ram_mib,
            available_ram_mib,
            logical_cpu_cores,
            power_source,
        );
        caps.battery_percent = battery_percent.map(|p| p.min(100));
        caps
    }

    /// Convenience constructor simulating a 1 GiB RAM low-end machine.
    #[must_use]
    pub fn simulated_1gib_device(power_source: PowerSource) -> Self {
        Self::new(1_024, 512, 2, power_source)
    }

    /// Convenience constructor simulating a 2 GiB RAM constrained machine.
    #[must_use]
    pub fn simulated_2gib_device(power_source: PowerSource) -> Self {
        Self::new(2_048, 1_024, 2, power_source)
    }

    /// Convenience constructor simulating a standard 16 GiB desktop/laptop.
    #[must_use]
    pub fn simulated_standard_device(power_source: PowerSource) -> Self {
        Self::new(16_384, 8_192, 8, power_source)
    }

    /// Returns `true` if the host is known to be running on battery power.
    #[must_use]
    pub const fn is_on_battery(&self) -> bool {
        matches!(self.power_source, PowerSource::Battery)
    }

    /// Returns the [`LowMemoryTier`] derived from `total_ram_mib`.
    #[must_use]
    pub const fn memory_tier(&self) -> LowMemoryTier {
        LowMemoryTier::from_total_ram_mib(self.total_ram_mib)
    }
}

/// Parses Linux `/proc/meminfo` content and returns `(total_mib, available_mib)`.
///
/// Prefers `MemAvailable:` when present, and falls back to
/// `MemFree + Buffers + Cached` for older kernels.
#[must_use]
pub fn parse_proc_meminfo(content: &str) -> Option<(u64, u64)> {
    let mut mem_total_kib: Option<u64> = None;
    let mut mem_available_kib: Option<u64> = None;
    let mut mem_free_kib: u64 = 0;
    let mut buffers_kib: u64 = 0;
    let mut cached_kib: u64 = 0;
    let mut saw_fallback_field = false;

    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let value = rest
            .split_whitespace()
            .next()
            .and_then(|token| token.parse::<u64>().ok());
        let Some(kib) = value else {
            continue;
        };
        match key.trim() {
            "MemTotal" => mem_total_kib = Some(kib),
            "MemAvailable" => mem_available_kib = Some(kib),
            "MemFree" => {
                mem_free_kib = kib;
                saw_fallback_field = true;
            }
            "Buffers" => {
                buffers_kib = kib;
                saw_fallback_field = true;
            }
            "Cached" => {
                cached_kib = kib;
                saw_fallback_field = true;
            }
            _ => {}
        }
    }

    let total_kib = mem_total_kib?;
    let avail_kib = match mem_available_kib {
        Some(avail) => avail,
        None if saw_fallback_field => mem_free_kib
            .saturating_add(buffers_kib)
            .saturating_add(cached_kib),
        None => total_kib / 2,
    };

    let total_mib = total_kib / 1_024;
    let avail_mib = (avail_kib / 1_024).min(total_mib);
    Some((total_mib, avail_mib))
}

/// Classifies host power source and optional battery percentage from sysfs readings.
#[must_use]
pub fn classify_power_supply_readings(
    readings: &[PowerSupplyReading],
) -> (PowerSource, Option<u8>) {
    let mut any_mains_online = false;
    let mut any_mains_offline = false;
    let mut any_battery_present = false;
    let mut any_battery_discharging = false;
    let mut any_battery_ac_state = false;
    let mut capacity_sum: u32 = 0;
    let mut capacity_count: u32 = 0;

    for reading in readings {
        let supply_type = reading
            .supply_type
            .as_deref()
            .map(str::trim)
            .unwrap_or_default();

        let is_battery = supply_type.eq_ignore_ascii_case("Battery") || reading.status.is_some();
        let is_mains = supply_type.eq_ignore_ascii_case("Mains")
            || supply_type.eq_ignore_ascii_case("USB")
            || (supply_type.is_empty() && reading.online.is_some() && !is_battery);

        if is_battery {
            any_battery_present = true;
            if let Some(status) = reading.status.as_deref().map(str::trim) {
                if status.eq_ignore_ascii_case("Discharging") {
                    any_battery_discharging = true;
                } else if status.eq_ignore_ascii_case("Charging")
                    || status.eq_ignore_ascii_case("Full")
                    || status.eq_ignore_ascii_case("Not charging")
                {
                    any_battery_ac_state = true;
                }
            }
            if let Some(cap) = reading.capacity_percent {
                capacity_sum = capacity_sum.saturating_add(u32::from(cap.min(100)));
                capacity_count = capacity_count.saturating_add(1);
            }
        } else if is_mains {
            match reading.online {
                Some(true) => any_mains_online = true,
                Some(false) => any_mains_offline = true,
                None => {}
            }
        }
    }

    let battery_percent = capacity_sum
        .checked_div(capacity_count)
        .map(|avg| avg.min(100) as u8);

    let source = if any_battery_discharging {
        PowerSource::Battery
    } else if any_mains_online || any_battery_ac_state {
        PowerSource::Ac
    } else if any_mains_offline && any_battery_present {
        PowerSource::Battery
    } else {
        PowerSource::Unknown
    };

    (source, battery_percent)
}

#[cfg(target_os = "linux")]
fn detect_ram_mib() -> Option<(u64, u64)> {
    let content = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_proc_meminfo(&content)
}

#[cfg(not(target_os = "linux"))]
fn detect_ram_mib() -> Option<(u64, u64)> {
    None
}

#[cfg(target_os = "linux")]
fn detect_power_source() -> (PowerSource, Option<u8>) {
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return (PowerSource::Unknown, None);
    };

    let mut readings = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let supply_type = read_trimmed_file(&dir.join("type"));
        let online = read_trimmed_file(&dir.join("online")).and_then(|v| match v.as_str() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        });
        let status = read_trimmed_file(&dir.join("status"));
        let capacity_percent =
            read_trimmed_file(&dir.join("capacity")).and_then(|v| v.parse::<u8>().ok());

        readings.push(PowerSupplyReading {
            supply_type,
            online,
            status,
            capacity_percent,
        });
    }

    classify_power_supply_readings(&readings)
}

#[cfg(not(target_os = "linux"))]
fn detect_power_source() -> (PowerSource, Option<u8>) {
    (PowerSource::Unknown, None)
}

#[cfg(target_os = "linux")]
fn read_trimmed_file(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_memory_tier_boundaries_match_spec() {
        assert_eq!(
            LowMemoryTier::from_total_ram_mib(512),
            LowMemoryTier::UltraLow1GiB
        );
        assert_eq!(
            LowMemoryTier::from_total_ram_mib(1_024),
            LowMemoryTier::UltraLow1GiB
        );
        assert_eq!(
            LowMemoryTier::from_total_ram_mib(1_536),
            LowMemoryTier::UltraLow1GiB
        );
        assert_eq!(
            LowMemoryTier::from_total_ram_mib(1_537),
            LowMemoryTier::Low2GiB
        );
        assert_eq!(
            LowMemoryTier::from_total_ram_mib(2_048),
            LowMemoryTier::Low2GiB
        );
        assert_eq!(
            LowMemoryTier::from_total_ram_mib(2_560),
            LowMemoryTier::Low2GiB
        );
        assert_eq!(
            LowMemoryTier::from_total_ram_mib(2_561),
            LowMemoryTier::Standard
        );
        assert_eq!(
            LowMemoryTier::from_total_ram_mib(16_384),
            LowMemoryTier::Standard
        );
    }

    #[test]
    fn parses_linux_proc_meminfo_with_and_without_memavailable() {
        let modern = "\
MemTotal:        1048576 kB
MemFree:          131072 kB
MemAvailable:     524288 kB
Buffers:           65536 kB
Cached:           262144 kB
";
        assert_eq!(parse_proc_meminfo(modern), Some((1_024, 512)));

        let legacy = "\
MemTotal:        2097152 kB
MemFree:          262144 kB
Buffers:          131072 kB
Cached:           393216 kB
";
        assert_eq!(parse_proc_meminfo(legacy), Some((2_048, 768)));
        assert_eq!(parse_proc_meminfo("unrelated text"), None);
    }

    #[test]
    fn classifies_power_supply_readings_deterministically() {
        let discharging = vec![
            PowerSupplyReading {
                supply_type: Some("Mains".to_string()),
                online: Some(false),
                status: None,
                capacity_percent: None,
            },
            PowerSupplyReading {
                supply_type: Some("Battery".to_string()),
                online: None,
                status: Some("Discharging".to_string()),
                capacity_percent: Some(42),
            },
        ];
        assert_eq!(
            classify_power_supply_readings(&discharging),
            (PowerSource::Battery, Some(42))
        );

        let ac_charging = vec![
            PowerSupplyReading {
                supply_type: Some("Mains".to_string()),
                online: Some(true),
                status: None,
                capacity_percent: None,
            },
            PowerSupplyReading {
                supply_type: Some("Battery".to_string()),
                online: None,
                status: Some("Charging".to_string()),
                capacity_percent: Some(85),
            },
        ];
        assert_eq!(
            classify_power_supply_readings(&ac_charging),
            (PowerSource::Ac, Some(85))
        );

        assert_eq!(
            classify_power_supply_readings(&[]),
            (PowerSource::Unknown, None)
        );
    }

    #[test]
    fn live_detect_returns_valid_non_zero_capabilities() {
        let caps = SystemCapabilities::detect();
        assert!(caps.total_ram_mib > 0);
        assert!(caps.available_ram_mib <= caps.total_ram_mib);
        assert!(caps.logical_cpu_cores >= 1);
        assert_eq!(caps.memory_tier, caps.memory_tier());
    }
}
