//! System log retention and flush settings: shared by the runtime writer, the credential
//! record and the web console. Bounds are enforced here so every caller agrees on them.

/// Seconds between time-based flushes. Diagnostics keep a bounded loss window without syncing
/// every low-volume line; warn/error lines flush on their own.
pub const LOG_FLUSH_SECS_DEFAULT: u16 = 30;
pub const LOG_FLUSH_SECS_MIN: u16 = 5;
pub const LOG_FLUSH_SECS_MAX: u16 = 600;

/// One log segment rolls at this size.
pub const LOG_SEGMENT_BYTES_DEFAULT: u32 = 512 * 1024;
pub const LOG_SEGMENT_BYTES_MIN: u32 = 64 * 1024;
pub const LOG_SEGMENT_BYTES_MAX: u32 = 4 * 1024 * 1024;

/// All `logs/system-*.log` files together stay under this cap.
pub const LOG_TOTAL_BYTES_DEFAULT: u32 = 2 * 1024 * 1024;
pub const LOG_TOTAL_BYTES_MIN: u32 = 256 * 1024;
pub const LOG_TOTAL_BYTES_MAX: u32 = 16 * 1024 * 1024;

/// Dated logs older than this many days are removed.
pub const LOG_RETENTION_DAYS_DEFAULT: u16 = 30;
pub const LOG_RETENTION_DAYS_MIN: u16 = 1;
pub const LOG_RETENTION_DAYS_MAX: u16 = 365;

/// Fixed-size encoding in the credential record.
pub const LOG_CONFIG_BYTES: usize = 12;
/// Top bit of the stored flush field marks logging off; older records have it clear (= on).
const LOG_DISABLED_BIT: u16 = 0x8000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogConfig {
    pub enabled: bool,
    pub flush_interval_secs: u16,
    pub segment_bytes: u32,
    pub total_bytes: u32,
    pub retention_days: u16,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl LogConfig {
    pub const DEFAULT: Self = Self {
        enabled: true,
        flush_interval_secs: LOG_FLUSH_SECS_DEFAULT,
        segment_bytes: LOG_SEGMENT_BYTES_DEFAULT,
        total_bytes: LOG_TOTAL_BYTES_DEFAULT,
        retention_days: LOG_RETENTION_DAYS_DEFAULT,
    };

    pub fn flush_interval_ms(self) -> u32 {
        u32::from(self.flush_interval_secs) * 1_000
    }

    /// Rejects values outside the published ranges or a total cap below one segment.
    pub fn validate(self) -> Result<Self, &'static str> {
        if !(LOG_FLUSH_SECS_MIN..=LOG_FLUSH_SECS_MAX).contains(&self.flush_interval_secs) {
            return Err("log flush interval must be 5..600 seconds");
        }
        if !(LOG_SEGMENT_BYTES_MIN..=LOG_SEGMENT_BYTES_MAX).contains(&self.segment_bytes) {
            return Err("log segment size must be 64 KiB..4 MiB");
        }
        if !(LOG_TOTAL_BYTES_MIN..=LOG_TOTAL_BYTES_MAX).contains(&self.total_bytes) {
            return Err("log total cap must be 256 KiB..16 MiB");
        }
        if self.total_bytes < self.segment_bytes {
            return Err("log total cap must be at least one segment");
        }
        if !(LOG_RETENTION_DAYS_MIN..=LOG_RETENTION_DAYS_MAX).contains(&self.retention_days) {
            return Err("log retention must be 1..365 days");
        }
        Ok(self)
    }

    /// Safety net for values arriving from storage or boot wiring; keeps every bound.
    pub fn clamped(self) -> Self {
        let segment_bytes = self
            .segment_bytes
            .clamp(LOG_SEGMENT_BYTES_MIN, LOG_SEGMENT_BYTES_MAX);
        let total_bytes = self
            .total_bytes
            .clamp(LOG_TOTAL_BYTES_MIN, LOG_TOTAL_BYTES_MAX)
            .max(segment_bytes);
        Self {
            enabled: self.enabled,
            flush_interval_secs: self
                .flush_interval_secs
                .clamp(LOG_FLUSH_SECS_MIN, LOG_FLUSH_SECS_MAX),
            segment_bytes,
            total_bytes,
            retention_days: self
                .retention_days
                .clamp(LOG_RETENTION_DAYS_MIN, LOG_RETENTION_DAYS_MAX),
        }
    }

    pub fn to_bytes(self) -> [u8; LOG_CONFIG_BYTES] {
        let mut out = [0u8; LOG_CONFIG_BYTES];
        let flush = if self.enabled {
            self.flush_interval_secs
        } else {
            self.flush_interval_secs | LOG_DISABLED_BIT
        };
        out[0..2].copy_from_slice(&flush.to_le_bytes());
        out[2..4].copy_from_slice(&self.retention_days.to_le_bytes());
        out[4..8].copy_from_slice(&self.segment_bytes.to_le_bytes());
        out[8..12].copy_from_slice(&self.total_bytes.to_le_bytes());
        out
    }

    pub fn from_bytes(bytes: &[u8; LOG_CONFIG_BYTES]) -> Option<Self> {
        let raw_flush = u16::from_le_bytes([bytes[0], bytes[1]]);
        let config = Self {
            enabled: raw_flush & LOG_DISABLED_BIT == 0,
            flush_interval_secs: raw_flush & !LOG_DISABLED_BIT,
            retention_days: u16::from_le_bytes([bytes[2], bytes[3]]),
            segment_bytes: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            total_bytes: u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]),
        };
        config.validate().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_and_respect_the_published_bounds() {
        let config = LogConfig::DEFAULT;
        assert_eq!(config.validate(), Ok(config));
        assert_eq!(LogConfig::from_bytes(&config.to_bytes()), Some(config));
        assert_eq!(config.clamped(), config);
        assert_eq!(config.flush_interval_ms(), 30_000);

        let disabled = LogConfig {
            enabled: false,
            ..config
        };
        assert_eq!(LogConfig::from_bytes(&disabled.to_bytes()), Some(disabled));
    }

    #[test]
    fn old_encoded_configs_still_read_as_enabled() {
        let mut bytes = LogConfig::DEFAULT.to_bytes();
        bytes[0..2].copy_from_slice(&60u16.to_le_bytes());
        let config = LogConfig::from_bytes(&bytes).expect("old 60 s record");
        assert!(config.enabled);
        assert_eq!(config.flush_interval_secs, 60);
    }

    #[test]
    fn validation_refuses_out_of_range_values_and_a_small_total_cap() {
        assert!(
            LogConfig {
                flush_interval_secs: 1,
                ..LogConfig::DEFAULT
            }
            .validate()
            .is_err()
        );
        assert!(
            LogConfig {
                segment_bytes: LOG_SEGMENT_BYTES_MAX + 1,
                ..LogConfig::DEFAULT
            }
            .validate()
            .is_err()
        );
        assert!(
            LogConfig {
                total_bytes: LOG_TOTAL_BYTES_MAX + 1,
                ..LogConfig::DEFAULT
            }
            .validate()
            .is_err()
        );
        assert!(
            LogConfig {
                retention_days: 0,
                ..LogConfig::DEFAULT
            }
            .validate()
            .is_err()
        );
        assert!(
            LogConfig {
                segment_bytes: 2 * 1024 * 1024,
                total_bytes: 1024 * 1024,
                ..LogConfig::DEFAULT
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn clamping_keeps_every_field_inside_the_bounds() {
        let clamped = LogConfig {
            enabled: false,
            flush_interval_secs: 0,
            segment_bytes: 8 * 1024 * 1024,
            total_bytes: 1024,
            retention_days: 999,
        }
        .clamped();
        assert!(!clamped.enabled);
        assert_eq!(clamped.flush_interval_secs, LOG_FLUSH_SECS_MIN);
        assert_eq!(clamped.segment_bytes, LOG_SEGMENT_BYTES_MAX);
        assert_eq!(clamped.total_bytes, LOG_SEGMENT_BYTES_MAX);
        assert_eq!(clamped.retention_days, LOG_RETENTION_DAYS_MAX);
        assert!(clamped.validate().is_ok());
    }
}
