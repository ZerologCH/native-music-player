//! Adaptive performance profiles and safety advisories.
//!
//! Enforces the core power-management invariant that [`PerformanceProfile::Automatic`]
//! **never** selects [`PerformanceProfile::ExtremePerformance`] on battery power
//! (and keeps `ExtremePerformance` strictly opt-in with explicit battery/heat warnings).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::capabilities::{LowMemoryTier, PowerSource, SystemCapabilities};

/// Battery percentage at or below which `Automatic` switches to `Eco` on battery.
pub const AUTOMATIC_ECO_BATTERY_THRESHOLD_PERCENT: u8 = 30;

/// Explicit user-facing warning metadata for high-power profiles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileWarning {
    /// Short warning headline suitable for UI banners and settings tooltips.
    pub title: String,
    /// Explanation of expected battery drain impact.
    pub battery_warning: String,
    /// Explanation of expected thermal / fan noise impact.
    pub thermal_warning: String,
    /// Whether `PerformanceProfile::Automatic` is permitted to select this profile on battery.
    pub allowed_for_automatic_on_battery: bool,
    /// Whether this profile requires explicit user opt-in.
    pub requires_explicit_opt_in: bool,
}

/// User-selectable performance profile for ZeroLog Music.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PerformanceProfile {
    /// Automatically chooses between [`Self::Eco`] and [`Self::Balanced`] based on
    /// detected RAM tier and battery/AC status. Never selects [`Self::ExtremePerformance`]
    /// on battery power.
    #[default]
    Automatic,
    /// Standard desktop responsiveness with bounded caches and event-driven rendering.
    Balanced,
    /// Ultra-low RAM and battery usage: 8 MiB artwork cap, single-thread image decode,
    /// no animations or ambient tint, throttled progress ticks.
    Eco,
    /// Explicit opt-in maximum responsiveness profile with larger caches and uncapped
    /// interactive rendering (never busy-looping when static). Carries explicit battery
    /// and heat warning metadata.
    ExtremePerformance,
}

impl PerformanceProfile {
    const ALL: [PerformanceProfile; 4] = [
        PerformanceProfile::Automatic,
        PerformanceProfile::Balanced,
        PerformanceProfile::Eco,
        PerformanceProfile::ExtremePerformance,
    ];

    /// Returns all supported [`PerformanceProfile`] variants in canonical order.
    #[must_use]
    pub const fn all() -> &'static [PerformanceProfile] {
        &Self::ALL
    }

    /// Stable lowercase identifier suitable for settings storage and CLI flags.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Automatic => "automatic",
            Self::Balanced => "balanced",
            Self::Eco => "eco",
            Self::ExtremePerformance => "extreme_performance",
        }
    }

    /// Human-readable display label.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Balanced => "Balanced",
            Self::Eco => "Eco",
            Self::ExtremePerformance => "Extreme Performance",
        }
    }

    /// Concise user-facing description of the profile behavior.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Automatic => {
                "Adapts between Eco and Balanced using detected RAM tier and AC/battery status."
            }
            Self::Balanced => {
                "Bounded caches, event-driven rendering, and smooth interactions for daily use."
            }
            Self::Eco => {
                "Minimal RAM and battery draw for 1 GiB devices and extended unplugged playback."
            }
            Self::ExtremePerformance => {
                "Maximum interactive throughput and larger artwork cache; increases battery drain and heat."
            }
        }
    }

    /// Returns `true` if this profile carries explicit battery/thermal warning metadata.
    #[must_use]
    pub const fn has_battery_or_heat_warning(self) -> bool {
        matches!(self, Self::ExtremePerformance)
    }

    /// Returns explicit battery/heat warning metadata when applicable.
    #[must_use]
    pub fn warning(self) -> Option<ProfileWarning> {
        match self {
            Self::ExtremePerformance => Some(ProfileWarning {
                title: "High Battery Drain & Heat Warning".to_string(),
                battery_warning: "Extreme Performance increases GPU/CPU power draw during active \
                    interaction and decoding, significantly reducing laptop battery runtime."
                    .to_string(),
                thermal_warning: "Sustained uncapped interactive frames and higher decode \
                    concurrency increase device heat and fan noise."
                    .to_string(),
                allowed_for_automatic_on_battery: false,
                requires_explicit_opt_in: true,
            }),
            Self::Automatic | Self::Balanced | Self::Eco => None,
        }
    }

    /// Resolves this requested profile against detected [`SystemCapabilities`].
    ///
    /// Guarantees:
    /// - The returned `effective` profile is always concrete (`Eco`, `Balanced`, or
    ///   `ExtremePerformance`, never `Automatic`).
    /// - [`Self::Automatic`] **never** resolves to [`Self::ExtremePerformance`] on battery
    ///   (and keeps `ExtremePerformance` strictly opt-in).
    #[must_use]
    pub fn resolve(self, caps: &SystemCapabilities) -> ProfileResolution {
        let tier = caps.memory_tier();
        match self {
            Self::Automatic => {
                if tier == LowMemoryTier::UltraLow1GiB {
                    ProfileResolution {
                        requested: self,
                        effective: Self::Eco,
                        reason: "Ultra-low 1 GiB memory tier detected; Automatic selected Eco."
                            .to_string(),
                        battery_guard_applied: caps.is_on_battery(),
                        warning: None,
                    }
                } else if caps.power_source == PowerSource::Battery {
                    let low_battery = caps
                        .battery_percent
                        .is_some_and(|pct| pct <= AUTOMATIC_ECO_BATTERY_THRESHOLD_PERCENT);
                    if tier == LowMemoryTier::Low2GiB || low_battery {
                        ProfileResolution {
                            requested: self,
                            effective: Self::Eco,
                            reason: "Battery power with low RAM tier or low charge; Automatic \
                                selected Eco."
                                .to_string(),
                            battery_guard_applied: true,
                            warning: None,
                        }
                    } else {
                        ProfileResolution {
                            requested: self,
                            effective: Self::Balanced,
                            reason: "Battery power detected; Automatic selected Balanced \
                                (ExtremePerformance is never auto-selected on battery)."
                                .to_string(),
                            battery_guard_applied: true,
                            warning: None,
                        }
                    }
                } else {
                    ProfileResolution {
                        requested: self,
                        effective: Self::Balanced,
                        reason: "Automatic selected Balanced (ExtremePerformance requires \
                            explicit opt-in)."
                            .to_string(),
                        battery_guard_applied: false,
                        warning: None,
                    }
                }
            }
            Self::Balanced => ProfileResolution {
                requested: self,
                effective: Self::Balanced,
                reason: "Explicit Balanced profile selected.".to_string(),
                battery_guard_applied: false,
                warning: None,
            },
            Self::Eco => ProfileResolution {
                requested: self,
                effective: Self::Eco,
                reason: "Explicit Eco profile selected.".to_string(),
                battery_guard_applied: false,
                warning: None,
            },
            Self::ExtremePerformance => {
                let reason = if caps.is_on_battery() {
                    "Explicit ExtremePerformance opt-in active on battery (battery/heat warning \
                        applies)."
                        .to_string()
                } else {
                    "Explicit ExtremePerformance opt-in active (battery/heat warning applies)."
                        .to_string()
                };
                ProfileResolution {
                    requested: self,
                    effective: Self::ExtremePerformance,
                    reason,
                    battery_guard_applied: false,
                    warning: self.warning(),
                }
            }
        }
    }
}

impl fmt::Display for PerformanceProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PerformanceProfile {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "automatic" | "auto" => Ok(Self::Automatic),
            "balanced" => Ok(Self::Balanced),
            "eco" => Ok(Self::Eco),
            "extreme_performance" | "extreme-performance" | "extreme" => {
                Ok(Self::ExtremePerformance)
            }
            other => Err(format!("unknown performance profile: {other}")),
        }
    }
}

/// Result of resolving a requested [`PerformanceProfile`] against host capabilities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileResolution {
    /// Profile requested by configuration or user settings.
    pub requested: PerformanceProfile,
    /// Concrete effective profile (`Eco`, `Balanced`, or `ExtremePerformance`).
    pub effective: PerformanceProfile,
    /// Human-readable explanation of why `effective` was selected.
    pub reason: String,
    /// Indicates whether the battery-safety rule participated in resolution.
    pub battery_guard_applied: bool,
    /// Explicit battery/heat advisory metadata if applicable.
    pub warning: Option<ProfileWarning>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_is_automatic() {
        assert_eq!(PerformanceProfile::default(), PerformanceProfile::Automatic);
    }

    #[test]
    fn automatic_never_selects_extreme_performance_on_battery() {
        let test_cases = [
            SystemCapabilities::simulated_1gib_device(PowerSource::Battery),
            SystemCapabilities::simulated_2gib_device(PowerSource::Battery),
            SystemCapabilities::simulated_standard_device(PowerSource::Battery),
            SystemCapabilities::new(65_536, 50_000, 32, PowerSource::Battery)
                .with_battery_percent(100),
            SystemCapabilities::new(32_768, 24_000, 16, PowerSource::Battery)
                .with_battery_percent(15),
        ];

        for caps in test_cases {
            let resolved = PerformanceProfile::Automatic.resolve(&caps);
            assert_ne!(
                resolved.effective,
                PerformanceProfile::ExtremePerformance,
                "Automatic must NEVER select ExtremePerformance on battery (caps={caps:?})"
            );
            assert_ne!(resolved.effective, PerformanceProfile::Automatic);
            assert!(resolved.battery_guard_applied);
        }
    }

    #[test]
    fn automatic_selects_eco_for_1gib_and_low_battery() {
        let dev_1gib_ac = SystemCapabilities::simulated_1gib_device(PowerSource::Ac);
        assert_eq!(
            PerformanceProfile::Automatic
                .resolve(&dev_1gib_ac)
                .effective,
            PerformanceProfile::Eco
        );

        let low_bat = SystemCapabilities::simulated_standard_device(PowerSource::Battery)
            .with_battery_percent(20);
        assert_eq!(
            PerformanceProfile::Automatic.resolve(&low_bat).effective,
            PerformanceProfile::Eco
        );

        let healthy_bat = SystemCapabilities::simulated_standard_device(PowerSource::Battery)
            .with_battery_percent(90);
        assert_eq!(
            PerformanceProfile::Automatic
                .resolve(&healthy_bat)
                .effective,
            PerformanceProfile::Balanced
        );
    }

    #[test]
    fn extreme_performance_exposes_battery_and_heat_warning_metadata() {
        assert!(PerformanceProfile::ExtremePerformance.has_battery_or_heat_warning());
        let warning = PerformanceProfile::ExtremePerformance
            .warning()
            .expect("ExtremePerformance must expose warning metadata");
        assert!(!warning.allowed_for_automatic_on_battery);
        assert!(warning.requires_explicit_opt_in);
        assert!(warning
            .battery_warning
            .to_ascii_lowercase()
            .contains("battery"));
        assert!(warning
            .thermal_warning
            .to_ascii_lowercase()
            .contains("heat"));

        assert!(!PerformanceProfile::Automatic.has_battery_or_heat_warning());
        assert!(PerformanceProfile::Balanced.warning().is_none());
        assert!(PerformanceProfile::Eco.warning().is_none());
    }

    #[test]
    fn profile_string_roundtrip() {
        for &profile in PerformanceProfile::all() {
            let parsed = profile
                .as_str()
                .parse::<PerformanceProfile>()
                .expect("canonical profile string parses");
            assert_eq!(parsed, profile);
        }
        assert!("invalid".parse::<PerformanceProfile>().is_err());
    }
}
