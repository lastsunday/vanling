//! PCF8591 channel meanings per chip address: software mapping only, persisted with the
//! credential record and shared by the device page and the web console.

/// The eight I²C addresses a PCF8591 can answer on.
pub const PCF_ADDRESSES: [u8; 8] = [0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F];

/// Four analog inputs per chip.
pub const PCF_CHANNELS: usize = 4;

/// Eight chips times four channels, one byte per channel in the credential record.
pub const PCF_CONFIG_BYTES: usize = PCF_ADDRESSES.len() * PCF_CHANNELS;

/// What one analog input means. Codes `0..=4` are the wire and storage format.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum PcfChannelKind {
    #[default]
    Unconfigured = 0,
    RawAdc = 1,
    Ldr = 2,
    Ntc10k = 3,
    Potentiometer = 4,
}

impl PcfChannelKind {
    pub const ALL: [Self; 5] = [
        Self::Unconfigured,
        Self::RawAdc,
        Self::Ldr,
        Self::Ntc10k,
        Self::Potentiometer,
    ];

    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Unconfigured),
            1 => Some(Self::RawAdc),
            2 => Some(Self::Ldr),
            3 => Some(Self::Ntc10k),
            4 => Some(Self::Potentiometer),
            _ => None,
        }
    }
}

/// A named four-channel mapping offered at the top of each chip block. `Custom` is derived
/// from the four channel kinds and never persisted on its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum PcfPreset {
    #[default]
    Custom = 0,
    Yl40 = 1,
    AllRaw = 2,
}

impl PcfPreset {
    pub const ALL: [Self; 3] = [Self::Custom, Self::Yl40, Self::AllRaw];

    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Custom),
            1 => Some(Self::Yl40),
            2 => Some(Self::AllRaw),
            _ => None,
        }
    }
}

/// YL-40's onboard LDR, NTC and potentiometer; AIN2 is unconnected and floats, so it is left
/// unconfigured instead of presenting a meaningless raw ADC reading.
pub const YL40_CHANNELS: [PcfChannelKind; PCF_CHANNELS] = [
    PcfChannelKind::Ldr,
    PcfChannelKind::Ntc10k,
    PcfChannelKind::Unconfigured,
    PcfChannelKind::Potentiometer,
];

pub const ALL_RAW_CHANNELS: [PcfChannelKind; PCF_CHANNELS] = [PcfChannelKind::RawAdc; PCF_CHANNELS];

/// The configured meaning of every channel on every possible PCF8591 address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PcfConfig {
    channels: [[PcfChannelKind; PCF_CHANNELS]; 8],
}

impl Default for PcfConfig {
    fn default() -> Self {
        Self {
            channels: [[PcfChannelKind::Unconfigured; PCF_CHANNELS]; 8],
        }
    }
}

impl PcfConfig {
    pub const DEFAULT: Self = Self {
        channels: [[PcfChannelKind::Unconfigured; PCF_CHANNELS]; 8],
    };

    pub const fn address_index(address: u8) -> Option<usize> {
        if address >= 0x48 && address <= 0x4F {
            Some((address - 0x48) as usize)
        } else {
            None
        }
    }

    pub fn channel(&self, address: u8, channel: u8) -> Option<PcfChannelKind> {
        let index = Self::address_index(address)?;
        let channel = usize::from(channel);
        (channel < PCF_CHANNELS).then(|| self.channels[index][channel])
    }

    pub fn channels(&self, address: u8) -> Option<[PcfChannelKind; PCF_CHANNELS]> {
        let index = Self::address_index(address)?;
        Some(self.channels[index])
    }

    /// Replaces one channel's kind; `false` for an unknown address or channel.
    pub fn set_channel(&mut self, address: u8, channel: u8, kind: PcfChannelKind) -> bool {
        let Some(index) = Self::address_index(address) else {
            return false;
        };
        let Some(slot) = self.channels[index].get_mut(usize::from(channel)) else {
            return false;
        };
        *slot = kind;
        true
    }

    /// Applies a module preset to one chip; `Custom` leaves every channel untouched.
    pub fn apply_preset(&mut self, address: u8, preset: PcfPreset) -> bool {
        let Some(index) = Self::address_index(address) else {
            return false;
        };
        match preset {
            PcfPreset::Custom => {}
            PcfPreset::Yl40 => self.channels[index] = YL40_CHANNELS,
            PcfPreset::AllRaw => self.channels[index] = ALL_RAW_CHANNELS,
        }
        true
    }

    /// The preset the four channels currently spell out.
    pub fn preset(&self, address: u8) -> PcfPreset {
        let Some(rows) = self.channels(address) else {
            return PcfPreset::Custom;
        };
        if rows == ALL_RAW_CHANNELS {
            PcfPreset::AllRaw
        } else if rows == YL40_CHANNELS {
            PcfPreset::Yl40
        } else {
            PcfPreset::Custom
        }
    }

    pub fn to_bytes(&self) -> [u8; PCF_CONFIG_BYTES] {
        let mut out = [0u8; PCF_CONFIG_BYTES];
        for (index, row) in self.channels.iter().enumerate() {
            for (channel, kind) in row.iter().enumerate() {
                out[index * PCF_CHANNELS + channel] = kind.code();
            }
        }
        out
    }

    pub fn from_bytes(bytes: &[u8; PCF_CONFIG_BYTES]) -> Option<Self> {
        let mut config = Self::default();
        for (index, row) in config.channels.iter_mut().enumerate() {
            for (channel, slot) in row.iter_mut().enumerate() {
                *slot = PcfChannelKind::from_code(bytes[index * PCF_CHANNELS + channel])?;
            }
        }
        Some(config)
    }
}

/// Raw ADC `0..=255` to a rounded `0..=100` percentage.
pub fn percent(raw: u8) -> u8 {
    ((u16::from(raw) * 100 + 127) / 255) as u8
}

/// YL-40 LDR raw ADC to relative brightness: the divider reads lower in more light.
pub fn ldr_percent(raw: u8) -> u8 {
    percent(255 - raw)
}

/// NTC 10K/Beta 3950 on the YL-40 divider, in tenths of a degree Celsius. The endpoints are
/// open/short circuits and report out of range (`None`).
pub fn ntc_c_x10(raw: u8) -> Option<i16> {
    if raw == 0 || raw == 255 {
        return None;
    }
    let denominator = f32::from(255 - raw);
    let resistance = 10_000.0 * f32::from(raw) / denominator;
    let inv_t = 1.0 / 298.15 + libm::logf(resistance / 10_000.0) / 3950.0;
    let celsius_x10 = (1.0 / inv_t - 273.15) * 10.0;
    Some(libm::roundf(celsius_x10) as i16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_codes_round_trip_and_reject_out_of_range() {
        for kind in PcfChannelKind::ALL {
            assert_eq!(PcfChannelKind::from_code(kind.code()), Some(kind));
        }
        assert_eq!(PcfChannelKind::from_code(5), None);
        for preset in PcfPreset::ALL {
            assert_eq!(PcfPreset::from_code(preset.code()), Some(preset));
        }
        assert_eq!(PcfPreset::from_code(3), None);
    }

    #[test]
    fn every_channel_defaults_to_unconfigured_and_addresses_are_bounded() {
        let config = PcfConfig::default();
        for address in PCF_ADDRESSES {
            assert_eq!(
                config.channels(address),
                Some([PcfChannelKind::Unconfigured; 4])
            );
            assert_eq!(config.preset(address), PcfPreset::Custom);
        }
        assert_eq!(config.channels(0x47), None);
        assert_eq!(config.channels(0x50), None);
        let mut bad = config;
        assert!(!bad.set_channel(0x47, 0, PcfChannelKind::RawAdc));
        assert!(!bad.set_channel(0x48, 4, PcfChannelKind::RawAdc));
        assert!(!bad.apply_preset(0x50, PcfPreset::Yl40));
    }

    #[test]
    fn presets_overwrite_four_channels_and_single_edits_derive_custom() {
        let mut config = PcfConfig::default();
        assert!(config.apply_preset(0x48, PcfPreset::Yl40));
        assert_eq!(config.channels(0x48), Some(YL40_CHANNELS));
        assert_eq!(config.preset(0x48), PcfPreset::Yl40);
        assert_eq!(config.preset(0x49), PcfPreset::Custom);

        assert!(config.set_channel(0x48, 2, PcfChannelKind::Ldr));
        assert_eq!(config.preset(0x48), PcfPreset::Custom);
        assert_eq!(
            config.channels(0x48),
            Some([
                PcfChannelKind::Ldr,
                PcfChannelKind::Ntc10k,
                PcfChannelKind::Ldr,
                PcfChannelKind::Potentiometer,
            ]),
            "one edit leaves the other channels alone"
        );

        assert!(config.apply_preset(0x48, PcfPreset::AllRaw));
        assert_eq!(config.channels(0x48), Some(ALL_RAW_CHANNELS));
        assert_eq!(config.preset(0x48), PcfPreset::AllRaw);

        assert!(config.apply_preset(0x48, PcfPreset::Custom));
        assert_eq!(
            config.channels(0x48),
            Some(ALL_RAW_CHANNELS),
            "choosing Custom changes no channel"
        );
    }

    #[test]
    fn config_bytes_round_trip_and_reject_unknown_codes() {
        let mut config = PcfConfig::default();
        assert!(config.apply_preset(0x4F, PcfPreset::Yl40));
        assert!(config.set_channel(0x49, 1, PcfChannelKind::Potentiometer));
        let bytes = config.to_bytes();
        assert_eq!(bytes.len(), 32);
        assert_eq!(bytes[7 * 4], PcfChannelKind::Ldr.code());
        assert_eq!(bytes[1 * 4 + 1], PcfChannelKind::Potentiometer.code());
        assert_eq!(PcfConfig::from_bytes(&bytes), Some(config));
        let mut bad = bytes;
        bad[31] = 5;
        assert_eq!(PcfConfig::from_bytes(&bad), None);
    }

    #[test]
    fn conversions_cover_endpoints_and_ntc_midpoint() {
        assert_eq!(percent(0), 0);
        assert_eq!(percent(1), 0);
        assert_eq!(percent(127), 50);
        assert_eq!(percent(128), 50);
        assert_eq!(percent(254), 100);
        assert_eq!(percent(255), 100);
        assert_eq!(ldr_percent(0), 100);
        assert_eq!(ldr_percent(1), 100);
        assert_eq!(ldr_percent(127), 50);
        assert_eq!(ldr_percent(128), 50);
        assert_eq!(ldr_percent(254), 0);
        assert_eq!(ldr_percent(255), 0);
        assert_eq!(ldr_percent(200), 22);
        assert_eq!(ntc_c_x10(0), None);
        assert_eq!(ntc_c_x10(255), None);
        assert_eq!(ntc_c_x10(1), Some(2391));
        assert_eq!(ntc_c_x10(127), Some(252));
        assert_eq!(ntc_c_x10(128), Some(248));
        assert_eq!(ntc_c_x10(200), Some(-15));
        assert!(ntc_c_x10(32).expect("hot") > 300);
    }
}
