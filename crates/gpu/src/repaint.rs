//! Render-on-demand repaint policy for ultra-low idle GPU/CPU utilization.
//!
//! Ensures the desktop UI renders at:
//! - **0 FPS** (`RepaintDecision::Wait`) when idle & static, or when minimized.
//! - **2 Hz** (`RepaintDecision::AfterMs(500)`) for sparse playback progress ticks
//!   while audio is playing and the window is visible — never spinning at 60/144 FPS.
//! - **Up to 60 FPS** (`RepaintDecision::Immediate`) only during active user
//!   interaction or explicit short-lived UI animations.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Default interval between sparse playback progress bar repaints (500 ms = 2 Hz).
pub const DEFAULT_PROGRESS_TICK_MS: u64 = 500;

/// Default grace window after a pointer/keyboard event during which immediate
/// frames are requested so interactions settle smoothly (250 ms).
pub const DEFAULT_INTERACTION_WINDOW_MS: u64 = 250;

/// Next-frame scheduling decision returned by [`RepaintPolicy`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RepaintDecision {
    /// Do not schedule a timer repaint; wait for the next OS/UI event (0 FPS).
    Wait,
    /// Schedule a single repaint after the specified number of milliseconds.
    AfterMs(u64),
    /// Request an immediate repaint (capped by v-sync / display up to 60 FPS).
    Immediate,
}

impl RepaintDecision {
    /// Converts this decision into an optional [`Duration`] for `egui::Context`.
    ///
    /// - `Wait` -> `None` (no timer scheduled)
    /// - `AfterMs(ms)` -> `Some(Duration::from_millis(ms))`
    /// - `Immediate` -> `Some(Duration::ZERO)`
    pub fn as_duration(&self) -> Option<Duration> {
        match self {
            Self::Wait => None,
            Self::AfterMs(ms) => Some(Duration::from_millis(*ms)),
            Self::Immediate => Some(Duration::ZERO),
        }
    }
}

/// Stateful render-on-demand tracker for scheduling UI repaints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepaintPolicy {
    /// Whether the main application window is currently minimized or hidden to tray.
    pub is_minimized: bool,
    /// Whether audio playback is currently active.
    pub is_playing: bool,
    /// Monotonic timestamp (ms) of the most recent user UI interaction.
    pub last_interaction_ms: Option<u64>,
    /// Monotonic timestamp (ms) of the most recent playback progress tick repaint.
    pub last_progress_tick_ms: Option<u64>,
    /// Whether an explicit short-lived UI animation is currently running.
    pub active_animation: bool,
    progress_tick_ms: u64,
    interaction_window_ms: u64,
    total_repaints: u64,
}

impl Default for RepaintPolicy {
    fn default() -> Self {
        Self::with_intervals(DEFAULT_PROGRESS_TICK_MS, DEFAULT_INTERACTION_WINDOW_MS)
    }
}

impl RepaintPolicy {
    /// Creates a new [`RepaintPolicy`] with default intervals (500 ms progress
    /// ticks, 250 ms active-interaction window).
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new [`RepaintPolicy`] with custom progress tick and
    /// interaction window durations in milliseconds.
    pub fn with_intervals(progress_tick_ms: u64, interaction_window_ms: u64) -> Self {
        Self {
            is_minimized: false,
            is_playing: false,
            last_interaction_ms: None,
            last_progress_tick_ms: None,
            active_animation: false,
            progress_tick_ms: progress_tick_ms.max(1),
            interaction_window_ms,
            total_repaints: 0,
        }
    }

    /// Updates whether the window is minimized (or hidden in system tray).
    pub fn set_minimized(&mut self, minimized: bool) {
        self.is_minimized = minimized;
    }

    /// Updates whether audio playback is currently active.
    pub fn set_playing(&mut self, playing: bool) {
        if self.is_playing != playing {
            self.is_playing = playing;
            if !playing {
                self.last_progress_tick_ms = None;
            }
        }
    }

    /// Updates whether an active UI animation requires smooth frames.
    pub fn set_active_animation(&mut self, active: bool) {
        self.active_animation = active;
    }

    /// Records a user interaction (mouse movement, click, scroll, key press)
    /// at monotonic timestamp `now_ms`.
    pub fn record_interaction(&mut self, now_ms: u64) {
        self.last_interaction_ms = Some(now_ms);
    }

    /// Records that a playback progress tick was rendered at `now_ms`.
    pub fn record_progress_tick(&mut self, now_ms: u64) {
        self.last_progress_tick_ms = Some(now_ms);
    }

    /// Increments the cumulative frame repaint counter.
    pub fn record_repaint(&mut self) {
        self.total_repaints = self.total_repaints.saturating_add(1);
    }

    /// Records a completed frame paint at `now_ms`, advancing the progress-tick
    /// timestamp when due, and returns the [`RepaintDecision`] for the next frame.
    pub fn on_frame_painted(&mut self, now_ms: u64) -> RepaintDecision {
        self.record_repaint();
        if !self.is_minimized && self.is_playing && self.should_tick_progress(now_ms) {
            self.last_progress_tick_ms = Some(now_ms);
        }
        self.decide(now_ms)
    }

    /// Returns `true` if `now_ms` falls within the active UI interaction window.
    pub fn is_interacting(&self, now_ms: u64) -> bool {
        match self.last_interaction_ms {
            Some(last) if now_ms >= last => (now_ms - last) < self.interaction_window_ms,
            _ => false,
        }
    }

    /// Returns `true` if the window is visible, playing, and enough time has
    /// elapsed since the last progress tick.
    pub fn should_tick_progress(&self, now_ms: u64) -> bool {
        if self.is_minimized || !self.is_playing {
            return false;
        }
        match self.last_progress_tick_ms {
            None => true,
            Some(last) => now_ms.saturating_sub(last) >= self.progress_tick_ms,
        }
    }

    /// Computes the next [`RepaintDecision`] at monotonic timestamp `now_ms`.
    ///
    /// Priority rules:
    /// 1. Minimized -> [`RepaintDecision::Wait`] (0 FPS regardless of playback/animation).
    /// 2. Active animation or active UI interaction -> [`RepaintDecision::Immediate`].
    /// 3. Playing & visible -> [`RepaintDecision::AfterMs`] (500 ms default, or
    ///    remaining ms until the next 500 ms tick boundary).
    /// 4. Idle & static window -> [`RepaintDecision::Wait`] (0 FPS).
    pub fn decide(&self, now_ms: u64) -> RepaintDecision {
        if self.is_minimized {
            return RepaintDecision::Wait;
        }

        if self.active_animation || self.is_interacting(now_ms) {
            return RepaintDecision::Immediate;
        }

        if self.is_playing {
            let delay_ms = match self.last_progress_tick_ms {
                Some(last_tick) if now_ms > last_tick => {
                    let elapsed = now_ms - last_tick;
                    if elapsed < self.progress_tick_ms {
                        self.progress_tick_ms - elapsed
                    } else {
                        self.progress_tick_ms
                    }
                }
                _ => self.progress_tick_ms,
            };
            return RepaintDecision::AfterMs(delay_ms);
        }

        RepaintDecision::Wait
    }

    /// Cumulative number of repaints recorded by this policy.
    pub fn total_repaints(&self) -> u64 {
        self.total_repaints
    }

    /// Configured sparse progress-tick interval in milliseconds.
    pub fn progress_tick_ms(&self) -> u64 {
        self.progress_tick_ms
    }

    /// Configured active-interaction grace window in milliseconds.
    pub fn interaction_window_ms(&self) -> u64 {
        self.interaction_window_ms
    }

    /// Render-on-demand is always active under [`RepaintPolicy`].
    pub fn is_render_on_demand_active(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_static_window_waits_at_zero_fps() {
        let policy = RepaintPolicy::new();
        assert_eq!(policy.decide(0), RepaintDecision::Wait);
        assert_eq!(policy.decide(10_000), RepaintDecision::Wait);
        assert_eq!(RepaintDecision::Wait.as_duration(), None);
        assert!(policy.is_render_on_demand_active());
    }

    #[test]
    fn playing_visible_window_uses_sparse_500ms_progress_ticks() {
        let mut policy = RepaintPolicy::new();
        policy.set_playing(true);

        // Initial playing state schedules a 500 ms sparse tick (never Immediate / 60 FPS).
        assert_eq!(policy.decide(1_000), RepaintDecision::AfterMs(500));

        // Frame painted at t=1000 updates progress tick timestamp and schedules +500 ms.
        assert_eq!(
            policy.on_frame_painted(1_000),
            RepaintDecision::AfterMs(500)
        );
        assert_eq!(policy.total_repaints(), 1);
        assert_eq!(policy.last_progress_tick_ms, Some(1_000));

        // Spurious frame at t=1200 waits the remaining 300 ms to stay aligned to 500 ms cadence.
        assert_eq!(policy.decide(1_200), RepaintDecision::AfterMs(300));
        assert!(!policy.should_tick_progress(1_200));

        // At t=1500 the progress tick is due and resets the next wait to 500 ms.
        assert!(policy.should_tick_progress(1_500));
        assert_eq!(
            policy.on_frame_painted(1_500),
            RepaintDecision::AfterMs(500)
        );
        assert_eq!(policy.total_repaints(), 2);

        // Stopping playback returns immediately to 0 FPS Wait.
        policy.set_playing(false);
        assert_eq!(policy.decide(1_600), RepaintDecision::Wait);
        assert_eq!(policy.last_progress_tick_ms, None);
    }

    #[test]
    fn minimized_window_always_waits_even_while_playing_or_interacting() {
        let mut policy = RepaintPolicy::new();
        policy.set_playing(true);
        policy.set_active_animation(true);
        policy.record_interaction(5_000);
        policy.set_minimized(true);

        assert_eq!(policy.decide(5_000), RepaintDecision::Wait);
        assert_eq!(policy.decide(5_050), RepaintDecision::Wait);
        assert!(!policy.should_tick_progress(6_000));

        // Restoring window resumes normal policy.
        policy.set_minimized(false);
        assert_eq!(policy.decide(5_050), RepaintDecision::Immediate);
        policy.set_active_animation(false);
        assert_eq!(policy.decide(6_000), RepaintDecision::AfterMs(500));
    }

    #[test]
    fn active_ui_interaction_returns_immediate_then_settles() {
        let mut policy = RepaintPolicy::new();
        policy.record_interaction(2_000);

        // During the 250 ms interaction grace window: Immediate (up to 60 FPS).
        assert_eq!(policy.decide(2_000), RepaintDecision::Immediate);
        assert_eq!(policy.decide(2_100), RepaintDecision::Immediate);
        assert_eq!(policy.decide(2_249), RepaintDecision::Immediate);
        assert_eq!(
            RepaintDecision::Immediate.as_duration(),
            Some(Duration::ZERO)
        );

        // Once the interaction window expires while idle: drops back to 0 FPS Wait.
        assert_eq!(policy.decide(2_250), RepaintDecision::Wait);

        // Once the interaction window expires while playing: drops back to 500 ms sparse tick.
        policy.set_playing(true);
        assert_eq!(policy.decide(2_250), RepaintDecision::AfterMs(500));
        assert_eq!(
            RepaintDecision::AfterMs(500).as_duration(),
            Some(Duration::from_millis(500))
        );
    }
}
