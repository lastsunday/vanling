//! Diagnostics from the integrated chip alone: nothing here reads an external part.

use alloc::boxed::Box;

/// Why the last reset happened, in stable codes shared by firmware and browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ResetReason {
    #[default]
    Unknown = 0,
    PowerOn = 1,
    Software = 2,
    Watchdog = 3,
    BrownOut = 4,
    DeepSleep = 5,
    Other = 6,
}

impl ResetReason {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Unknown,
            1 => Self::PowerOn,
            2 => Self::Software,
            3 => Self::Watchdog,
            4 => Self::BrownOut,
            5 => Self::DeepSleep,
            6 => Self::Other,
            _ => return None,
        })
    }
}

/// The part's revision as the eFuse reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChipRevision {
    pub major: u8,
    pub minor: u8,
}

/// How deep a stack has been, and how large it is, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StackPeak {
    pub used: u32,
    pub total: u32,
}

/// One snapshot of what the integrated chip can report about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChipDiagnostics {
    /// Calibrated internal chip temperature in tenths of a degree Celsius.
    pub temperature_c10: Option<i16>,
    pub reset_reason: ResetReason,
    pub crashed_boots: u16,
    pub second_core_stack: Option<StackPeak>,
    pub chip_revision: Option<ChipRevision>,
}

/// Samples the chip's own diagnostics; what a part cannot measure stays `None`.
pub trait DeviceDiagnostics {
    fn sample(&mut self) -> ChipDiagnostics;
}

/// Board owning the chip diagnostic sampler.
pub trait HasDiagnostics {
    fn take_diagnostics(&mut self) -> Option<Box<dyn DeviceDiagnostics>>;
}

/// Rounds a Celsius reading to tenths, refusing values that are not finite readings.
pub fn tenths_from_celsius(celsius: f32) -> Option<i16> {
    if !celsius.is_finite() {
        return None;
    }
    let scaled = celsius * 10.0;
    if scaled < f32::from(i16::MIN) || scaled > f32::from(i16::MAX) {
        return None;
    }
    Some(if scaled >= 0.0 {
        (scaled + 0.5) as i16
    } else {
        (scaled - 0.5) as i16
    })
}

/// Coordinator-loop busy share over successive one-second windows, in whole percent.
pub struct LoadWindow {
    start_us: Option<u64>,
    busy_us: u64,
    load: Option<u8>,
}

impl LoadWindow {
    pub const WINDOW_US: u64 = 1_000_000;

    pub const fn new() -> Self {
        Self {
            start_us: None,
            busy_us: 0,
            load: None,
        }
    }

    /// Adds one frame's work and answers an estimate once the window is full.
    pub fn observe(&mut self, now_us: u64, busy_us: u64) -> Option<u8> {
        let start = match self.start_us {
            Some(start) => start,
            None => {
                self.start_us = Some(now_us);
                now_us
            }
        };
        self.busy_us = self.busy_us.saturating_add(busy_us);
        let elapsed = now_us.saturating_sub(start);
        if elapsed < Self::WINDOW_US {
            return None;
        }
        let percent = (u128::from(self.busy_us) * 100 / u128::from(elapsed)).min(100) as u8;
        self.load = Some(percent);
        self.start_us = Some(now_us);
        self.busy_us = 0;
        Some(percent)
    }

    pub const fn load(&self) -> Option<u8> {
        self.load
    }
}

impl Default for LoadWindow {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_reason_codes_round_trip_and_reject_unknown_values() {
        for reason in [
            ResetReason::Unknown,
            ResetReason::PowerOn,
            ResetReason::Software,
            ResetReason::Watchdog,
            ResetReason::BrownOut,
            ResetReason::DeepSleep,
            ResetReason::Other,
        ] {
            assert_eq!(ResetReason::from_code(reason.code()), Some(reason));
        }
        assert_eq!(ResetReason::from_code(200), None);
    }

    #[test]
    fn celsius_readings_round_to_tenths_and_reject_non_readings() {
        assert_eq!(tenths_from_celsius(42.46), Some(425));
        assert_eq!(tenths_from_celsius(-5.25), Some(-53));
        assert_eq!(tenths_from_celsius(0.0), Some(0));
        assert_eq!(tenths_from_celsius(f32::NAN), None);
        assert_eq!(tenths_from_celsius(f32::INFINITY), None);
    }

    #[test]
    fn load_waits_for_a_full_window_then_reports_whole_percent() {
        let mut window = LoadWindow::new();
        assert_eq!(window.observe(0, 250_000), None);
        assert_eq!(window.observe(500_000, 250_000), None);
        assert_eq!(window.observe(1_000_000, 500_000), Some(100));
        assert_eq!(window.load(), Some(100));
        assert_eq!(window.observe(1_500_000, 100_000), None);
        assert_eq!(window.observe(2_000_000, 200_000), Some(30));
    }

    #[test]
    fn load_counts_idle_time_in_the_window() {
        let mut window = LoadWindow::new();
        assert_eq!(window.observe(10_000_000, 50_000), None);
        assert_eq!(window.observe(11_000_000, 50_000), Some(10));
    }
}
