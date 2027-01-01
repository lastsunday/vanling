//! Credentials at rest: what the saved-network list is written as, and the rule that picks
//! between the two slots it is written in.

use crate::drivers::network::{
    Credentials, LinkHint, MAX_SAVED_NETWORKS, PASSWORD_BYTES, Password, SSID_BYTES, SavedNetworks,
    Ssid,
};
use crate::shared::model::{
    LOG_CONFIG_BYTES, LogConfig, PCF_CONFIG_BYTES, PcfConfig, SNTP_SERVER_BYTES, SntpServer,
    UtcOffset,
};
use crate::web::WebConfig;
use crate::web::key::DeviceKey;

/// The erase granularity of the parts this product is built for, and so the size of one
/// slot: a slot is written by erasing it whole and writing the record, never in place.
pub const SLOT_BYTES: u32 = 4096;

/// How many slots the store keeps.
pub const SLOTS: usize = 2;

/// The whole region a store needs, which is what its partition has to be.
#[cfg(test)]
pub const REGION_BYTES: u32 = SLOT_BYTES * SLOTS as u32;

const ENTRY_BYTES: usize = 1 + SSID_BYTES + 1 + PASSWORD_BYTES + 2 + 8;

/// The CA key is the only secret in this record and never leaves the part.
pub const CA_KEY_BYTES: usize = 32;

/// One extra SAN, enough for a hostname and a few labels.
pub const CERT_NAME_BYTES: usize = 48;

pub const MAX_CERT_NAMES: usize = 4;

const KEY_AT: usize = 12;

const KEY_BYTES: usize = 8;

const CA_AT: usize = KEY_AT + KEY_BYTES;

const NAME_COUNT_BYTES: usize = 1;

const NAME_SLOT_BYTES: usize = 1 + CERT_NAME_BYTES;

const NAMES_AT: usize = CA_AT + CA_KEY_BYTES;

const WEB_AT: usize = NAMES_AT + NAME_COUNT_BYTES + MAX_CERT_NAMES * NAME_SLOT_BYTES;

const BASE_HEADER_BYTES: usize = WEB_AT + 1;

/// The fixed local UTC offset follows the web flags.
const TIMEZONE_AT: usize = BASE_HEADER_BYTES;

const TIMEZONE_BYTES: usize = 2;

/// The selected SNTP server follows the timezone.
const SNTP_AT: usize = TIMEZONE_AT + TIMEZONE_BYTES;

const SNTP_LEN_BYTES: usize = 1;

const SNTP_BYTES: usize = SNTP_LEN_BYTES + SNTP_SERVER_BYTES;

/// Per-chip PCF8591 channel meanings follow the SNTP server.
const PCF_AT: usize = SNTP_AT + SNTP_BYTES;

/// Version 1 stopped after the PCF8591 mapping; old parts still hold such records.
const LEGACY_HEADER_BYTES: usize = PCF_AT + PCF_CONFIG_BYTES;

/// System log flush/retention settings follow the PCF8591 mapping.
const LOG_CONFIG_AT: usize = LEGACY_HEADER_BYTES;

/// The entries start right after this header.
const HEADER_BYTES: usize = LOG_CONFIG_AT + LOG_CONFIG_BYTES;

const CRC_BYTES: usize = 4;

const MAGIC: [u8; 4] = *b"VLNC";

const VERSION_V1: u8 = 1;
const VERSION: u8 = 2;

/// The most a record can occupy.
pub const RECORD_BYTES: usize = HEADER_BYTES + MAX_SAVED_NETWORKS * ENTRY_BYTES + CRC_BYTES;

const _: () = assert!(ENTRY_BYTES.is_multiple_of(4));
const _: () = assert!(RECORD_BYTES as u32 <= SLOT_BYTES);

/// A name the page typed is not a DNS hostname this leaf can carry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InvalidName;

/// The extra DNS names the leaf certificate carries beside the built-in ones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CertNames {
    pub(crate) entries: [[u8; CERT_NAME_BYTES]; MAX_CERT_NAMES],
    pub(crate) lengths: [u8; MAX_CERT_NAMES],
    pub(crate) len: u8,
}

impl CertNames {
    pub const EMPTY: Self = Self {
        entries: [[0; CERT_NAME_BYTES]; MAX_CERT_NAMES],
        lengths: [0; MAX_CERT_NAMES],
        len: 0,
    };

    pub const fn empty() -> Self {
        Self::EMPTY
    }

    pub fn len(&self) -> usize {
        self.len as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> Option<&[u8]> {
        let length = usize::from(*self.lengths.get(index)?);
        (index < self.len()).then(|| &self.entries[index][..length])
    }

    pub fn iter(&self) -> impl Iterator<Item = &[u8]> + '_ {
        (0..self.len()).filter_map(|index| self.get(index))
    }

    /// Replace the list from a comma- or space-separated string. A name is a DNS hostname:
    /// ASCII letters, digits, dots and hyphens, at most [`CERT_NAME_BYTES`].
    pub fn set_from_text(&mut self, text: &str) -> Result<(), InvalidName> {
        *self = Self::EMPTY;
        for name in text.split(|character: char| character == ',' || character.is_whitespace()) {
            if name.is_empty() {
                continue;
            }
            self.push(name.as_bytes())?;
        }
        Ok(())
    }

    fn push(&mut self, name: &[u8]) -> Result<(), InvalidName> {
        if self.len() == MAX_CERT_NAMES || !is_dns_name(name) {
            return Err(InvalidName);
        }
        let slot = self.len();
        let length = name.len();
        for (to, from) in self.entries[slot][..length].iter_mut().zip(name) {
            *to = from.to_ascii_lowercase();
        }
        self.lengths[slot] = length as u8;
        self.len += 1;
        Ok(())
    }
}

fn is_dns_name(name: &[u8]) -> bool {
    if name.is_empty()
        || name.len() > CERT_NAME_BYTES
        || name[0] == b'.'
        || name[name.len() - 1] == b'.'
    {
        return false;
    }
    let mut last = 0;
    for &byte in name {
        if !(byte.is_ascii_lowercase()
            || byte.is_ascii_uppercase()
            || byte.is_ascii_digit()
            || byte == b'.'
            || byte == b'-')
        {
            return false;
        }
        if byte == b'.' && last == b'.' {
            return false;
        }
        last = byte;
    }
    true
}

/// A region of flash the store can keep its records in: whole sectors, erased before they
/// are written, addressed from the region's own start.
pub trait FlashRegion {
    fn len(&self) -> u32;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn read(&mut self, offset: u32, into: &mut [u8]) -> Result<(), RegionError>;

    fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), RegionError>;

    fn erase(&mut self, offset: u32, bytes: u32) -> Result<(), RegionError>;
}

/// Why a region would not do what it was asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegionError {
    Refused,
    Misaligned,
    OutOfRange,
}

/// What opening a store found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opened {
    Loaded,
    Blank,
    Unreadable(RegionError),
}

/// The saved-network list, and the slot it was last written to.
pub struct Store<R> {
    region: R,
    networks: SavedNetworks,
    /// Written by the setup page; `None` means a random key per boot.
    key: Option<DeviceKey>,
    /// The certificate authority's scalar; `None` until the first boot makes one.
    ca: Option<[u8; CA_KEY_BYTES]>,
    names: CertNames,
    /// Which listeners the station runs after setup.
    web: WebConfig,
    /// Local display offset; the RTC itself is always UTC.
    timezone: UtcOffset,
    /// Selected SNTP server for manual and fallback time sync.
    sntp_server: SntpServer,
    /// Per-chip PCF8591 channel meanings; software mapping only.
    pcf_config: PcfConfig,
    /// System log flush interval, segment/total caps and retention.
    log_config: LogConfig,
    sequence: u32,
    next: usize,
}

impl<R: FlashRegion> Store<R> {
    /// Read the region and keep the newest record in it.
    pub fn open(mut region: R) -> (Self, Opened) {
        let mut newest: Option<(usize, u32, Record)> = None;
        let mut unreadable = None;
        for slot in 0..SLOTS {
            match read_slot(&mut region, slot) {
                Ok(Some((sequence, record))) => {
                    if newest.as_ref().is_none_or(|(_, best, _)| sequence > *best) {
                        newest = Some((slot, sequence, record));
                    }
                }
                Ok(None) => {}
                Err(error) => unreadable = Some(error),
            }
        }
        let (store, opened) = match newest {
            Some((slot, sequence, record)) => (
                Self {
                    region,
                    networks: record.networks,
                    key: record.key,
                    ca: record.ca,
                    names: record.names,
                    web: record.web,
                    timezone: record.timezone,
                    sntp_server: record.sntp_server,
                    pcf_config: record.pcf_config,
                    log_config: record.log_config,
                    sequence,
                    next: (slot + 1) % SLOTS,
                },
                Opened::Loaded,
            ),
            None => (
                Self {
                    region,
                    networks: SavedNetworks::empty(),
                    key: None,
                    ca: None,
                    names: CertNames::EMPTY,
                    web: WebConfig::DEFAULT,
                    timezone: UtcOffset::default(),
                    sntp_server: SntpServer::default(),
                    pcf_config: PcfConfig::DEFAULT,
                    log_config: LogConfig::DEFAULT,
                    sequence: 0,
                    next: 0,
                },
                match unreadable {
                    Some(error) => Opened::Unreadable(error),
                    None => Opened::Blank,
                },
            ),
        };
        (store, opened)
    }

    /// The list as the store holds it: newest first, which is the order a reconnect walks
    /// it in.
    pub fn networks(&self) -> &SavedNetworks {
        &self.networks
    }

    /// The key the setup page kept, if any.
    pub fn key(&self) -> Option<DeviceKey> {
        self.key
    }

    /// The certificate authority's scalar, if this part has made one.
    pub fn ca(&self) -> Option<&[u8; CA_KEY_BYTES]> {
        self.ca.as_ref()
    }

    /// Keep a CA scalar; `Ok(false)` when the record already holds it.
    pub fn set_ca(&mut self, ca: Option<[u8; CA_KEY_BYTES]>) -> Result<bool, RegionError> {
        if self.ca == ca {
            return Ok(false);
        }
        self.ca = ca;
        self.write_out()?;
        Ok(true)
    }

    /// The extra leaf SANs the setup page kept.
    pub fn names(&self) -> &CertNames {
        &self.names
    }

    /// Replace the extra SANs; `Ok(false)` when they did not move.
    pub fn set_names(&mut self, names: CertNames) -> Result<bool, RegionError> {
        if self.names == names {
            return Ok(false);
        }
        self.names = names;
        self.write_out()?;
        Ok(true)
    }

    /// Keep this key in the record; `Ok(false)` when the record already names it.
    pub fn set_key(&mut self, key: Option<DeviceKey>) -> Result<bool, RegionError> {
        if self.key == key {
            return Ok(false);
        }
        self.key = key;
        self.write_out()?;
        Ok(true)
    }

    /// Which listeners the station runs after setup.
    pub fn web(&self) -> WebConfig {
        self.web
    }

    pub fn set_web(&mut self, web: WebConfig) -> Result<bool, RegionError> {
        if self.web == web {
            return Ok(false);
        }
        self.web = web;
        self.write_out()?;
        Ok(true)
    }

    /// The fixed local display offset.
    pub fn timezone(&self) -> UtcOffset {
        self.timezone
    }

    /// Keep the local display offset across resets.
    pub fn set_timezone(&mut self, timezone: UtcOffset) -> Result<bool, RegionError> {
        if self.timezone == timezone {
            return Ok(false);
        }
        self.timezone = timezone;
        self.write_out()?;
        Ok(true)
    }

    /// The selected SNTP server.
    pub fn sntp_server(&self) -> SntpServer {
        self.sntp_server
    }

    /// Keep the SNTP server across resets.
    pub fn set_sntp_server(&mut self, server: SntpServer) -> Result<bool, RegionError> {
        if self.sntp_server == server {
            return Ok(false);
        }
        self.sntp_server = server;
        self.write_out()?;
        Ok(true)
    }

    /// The per-chip PCF8591 channel meanings.
    pub fn pcf_config(&self) -> PcfConfig {
        self.pcf_config
    }

    /// Keep the PCF8591 channel meanings across resets.
    pub fn set_pcf_config(&mut self, config: PcfConfig) -> Result<bool, RegionError> {
        if self.pcf_config == config {
            return Ok(false);
        }
        self.pcf_config = config;
        self.write_out()?;
        Ok(true)
    }

    /// The system log flush and retention settings.
    pub fn log_config(&self) -> LogConfig {
        self.log_config
    }

    /// Keep the system log settings across resets.
    pub fn set_log_config(&mut self, config: LogConfig) -> Result<bool, RegionError> {
        let config = config.clamped();
        if self.log_config == config {
            return Ok(false);
        }
        self.log_config = config;
        self.write_out()?;
        Ok(true)
    }

    /// Add a network and write the whole list to the slot the last save did not use.
    pub fn remember(&mut self, credentials: &Credentials) -> Result<bool, RegionError> {
        let replaced = self.networks.remember(credentials);
        self.write_out()?;
        Ok(replaced)
    }

    /// Add a network that has just been associated with, recording where it was found in
    /// the same write rather than writing the list twice.
    pub fn remember_with_hint(
        &mut self,
        credentials: &Credentials,
        hint: LinkHint,
    ) -> Result<bool, RegionError> {
        let replaced = self.networks.remember(credentials);
        if hint.is_known() {
            self.networks.set_hint(&credentials.ssid, hint);
        }
        self.write_out()?;
        Ok(replaced)
    }

    /// Record where a saved network was found.
    pub fn learn(&mut self, ssid: &Ssid, hint: LinkHint) -> Result<bool, RegionError> {
        if !self.networks.set_hint(ssid, hint) {
            return Ok(false);
        }
        self.write_out()?;
        Ok(true)
    }

    /// Drop every saved network with this name and write the whole list to the other slot.
    pub fn forget(&mut self, ssid: &Ssid) -> Result<bool, RegionError> {
        if !self.networks.forget_named(ssid) {
            return Ok(false);
        }
        self.write_out()?;
        Ok(true)
    }

    fn write_out(&mut self) -> Result<(), RegionError> {
        self.sequence = self.sequence.wrapping_add(1);
        let mut record = [0u8; RECORD_BYTES];
        let written = encode(
            &self.networks,
            self.key,
            self.ca,
            self.names,
            self.web,
            self.timezone,
            self.sntp_server,
            self.pcf_config,
            self.log_config,
            self.sequence,
            &mut record,
        );
        let at = self.next as u32 * SLOT_BYTES;
        self.region.erase(at, SLOT_BYTES)?;
        self.region.write(at, &record[..written])?;
        self.next = (self.next + 1) % SLOTS;
        Ok(())
    }
}

struct Record {
    networks: SavedNetworks,
    key: Option<DeviceKey>,
    ca: Option<[u8; CA_KEY_BYTES]>,
    names: CertNames,
    web: WebConfig,
    timezone: UtcOffset,
    sntp_server: SntpServer,
    pcf_config: PcfConfig,
    log_config: LogConfig,
}

fn read_slot<R: FlashRegion>(
    region: &mut R,
    slot: usize,
) -> Result<Option<(u32, Record)>, RegionError> {
    let at = slot as u32 * SLOT_BYTES;
    let mut prefix = [0u8; 12];
    region.read(at, &mut prefix)?;
    if prefix[..MAGIC.len()] != MAGIC {
        return Ok(None);
    }
    let version = prefix[4];
    let header_bytes = match version {
        VERSION => HEADER_BYTES,
        VERSION_V1 => LEGACY_HEADER_BYTES,
        _ => return Ok(None),
    };
    let count = prefix[5] as usize;
    let body = u16::from_le_bytes([prefix[6], prefix[7]]) as usize;
    if count > MAX_SAVED_NETWORKS || body != count * ENTRY_BYTES {
        return Ok(None);
    }
    let total = header_bytes + body + CRC_BYTES;
    if total > RECORD_BYTES {
        return Ok(None);
    }
    let mut record = [0u8; RECORD_BYTES];
    region.read(at, &mut record[..total])?;
    Ok(decode(&record[..total], version))
}

#[allow(clippy::too_many_arguments)]
fn encode(
    networks: &SavedNetworks,
    key: Option<DeviceKey>,
    ca: Option<[u8; CA_KEY_BYTES]>,
    names: CertNames,
    web: WebConfig,
    timezone: UtcOffset,
    sntp_server: SntpServer,
    pcf_config: PcfConfig,
    log_config: LogConfig,
    sequence: u32,
    record: &mut [u8; RECORD_BYTES],
) -> usize {
    let body = networks.len() * ENTRY_BYTES;
    record[..MAGIC.len()].copy_from_slice(&MAGIC);
    record[4] = VERSION;
    record[5] = networks.len() as u8;
    record[6..8].copy_from_slice(&(body as u16).to_le_bytes());
    record[8..12].copy_from_slice(&sequence.to_le_bytes());
    let stored_key = key.map_or([0u8; KEY_BYTES], DeviceKey::to_stored);
    record[KEY_AT..KEY_AT + KEY_BYTES].copy_from_slice(&stored_key);
    record[CA_AT..CA_AT + CA_KEY_BYTES].copy_from_slice(&ca.unwrap_or([0; CA_KEY_BYTES]));
    record[NAMES_AT] = names.len() as u8;
    for index in 0..MAX_CERT_NAMES {
        let at = NAMES_AT + NAME_COUNT_BYTES + index * NAME_SLOT_BYTES;
        let Some(name) = names.get(index) else {
            continue;
        };
        record[at] = name.len() as u8;
        record[at + 1..at + 1 + name.len()].copy_from_slice(name);
    }
    record[WEB_AT] = web.bits();
    record[TIMEZONE_AT..TIMEZONE_AT + TIMEZONE_BYTES]
        .copy_from_slice(&timezone.minutes().to_le_bytes());
    let server = sntp_server.as_bytes();
    record[SNTP_AT] = server.len() as u8;
    record[SNTP_AT + 1..SNTP_AT + 1 + server.len()].copy_from_slice(server);
    record[PCF_AT..PCF_AT + PCF_CONFIG_BYTES].copy_from_slice(&pcf_config.to_bytes());
    record[LOG_CONFIG_AT..LOG_CONFIG_AT + LOG_CONFIG_BYTES].copy_from_slice(&log_config.to_bytes());
    for index in 0..networks.len() {
        let Some(credentials) = networks.get(index) else {
            continue;
        };
        let hint = networks.hint(index);
        let entry = HEADER_BYTES + index * ENTRY_BYTES;
        let ssid = credentials.ssid.as_bytes();
        let password = credentials.password.as_bytes();
        record[entry] = ssid.len() as u8;
        record[entry + 1..entry + 1 + ssid.len()].copy_from_slice(ssid);
        record[entry + 1 + SSID_BYTES] = password.len() as u8;
        record[entry + 2 + SSID_BYTES..entry + 2 + SSID_BYTES + password.len()]
            .copy_from_slice(password);
        let hint_at = entry + 2 + SSID_BYTES + PASSWORD_BYTES;
        record[hint_at..hint_at + 6].copy_from_slice(&hint.bssid);
        record[hint_at + 6] = hint.channel;
    }
    let end = HEADER_BYTES + body;
    let checksum = crc32(&record[..end]).to_le_bytes();
    record[end..end + CRC_BYTES].copy_from_slice(&checksum);
    end + CRC_BYTES
}

fn decode(record: &[u8], version: u8) -> Option<(u32, Record)> {
    if record.len() < BASE_HEADER_BYTES + CRC_BYTES || record[..MAGIC.len()] != MAGIC {
        return None;
    }
    let header_bytes = match version {
        VERSION => HEADER_BYTES,
        VERSION_V1 => LEGACY_HEADER_BYTES,
        _ => return None,
    };
    if record[4] != version || record.len() < header_bytes + CRC_BYTES {
        return None;
    }
    let count = record[5] as usize;
    let body = u16::from_le_bytes([record[6], record[7]]) as usize;
    if count > MAX_SAVED_NETWORKS || body != count * ENTRY_BYTES {
        return None;
    }
    let end = header_bytes + body;
    if end + CRC_BYTES > record.len() {
        return None;
    }
    let declared = u32::from_le_bytes(record[end..end + CRC_BYTES].try_into().ok()?);
    if declared != crc32(&record[..end]) {
        return None;
    }
    let sequence = u32::from_le_bytes(record[8..12].try_into().ok()?);
    let key = DeviceKey::from_stored(record[KEY_AT..KEY_AT + KEY_BYTES].try_into().ok()?);
    let ca = record[CA_AT..CA_AT + CA_KEY_BYTES].try_into().ok()?;
    let name_count = record[NAMES_AT] as usize;
    if name_count > MAX_CERT_NAMES {
        return None;
    }
    let mut names = CertNames::EMPTY;
    for index in 0..name_count {
        let at = NAMES_AT + NAME_COUNT_BYTES + index * NAME_SLOT_BYTES;
        let length = record[at] as usize;
        if length > CERT_NAME_BYTES {
            return None;
        }
        names.entries[index][..length].copy_from_slice(&record[at + 1..at + 1 + length]);
        names.lengths[index] = length as u8;
    }
    names.len = name_count as u8;
    let web = WebConfig::from_bits(record[WEB_AT])?;
    let timezone = UtcOffset::from_minutes(i16::from_le_bytes(
        record[TIMEZONE_AT..TIMEZONE_AT + TIMEZONE_BYTES]
            .try_into()
            .ok()?,
    ))?;
    let server_len = usize::from(record[SNTP_AT]);
    if server_len == 0 || server_len > SNTP_SERVER_BYTES {
        return None;
    }
    let sntp_server = SntpServer::from_octets(&record[SNTP_AT + 1..SNTP_AT + 1 + server_len])?;
    let pcf_bytes: [u8; PCF_CONFIG_BYTES] =
        record[PCF_AT..PCF_AT + PCF_CONFIG_BYTES].try_into().ok()?;
    let pcf_config = PcfConfig::from_bytes(&pcf_bytes)?;
    let log_config = if version == VERSION {
        let bytes: [u8; LOG_CONFIG_BYTES] = record[LOG_CONFIG_AT..LOG_CONFIG_AT + LOG_CONFIG_BYTES]
            .try_into()
            .ok()?;
        LogConfig::from_bytes(&bytes)?
    } else {
        LogConfig::DEFAULT
    };
    let mut networks = SavedNetworks::empty();
    for index in 0..count {
        let entry = header_bytes + index * ENTRY_BYTES;
        let ssid_len = record[entry] as usize;
        let password_len = record[entry + 1 + SSID_BYTES] as usize;
        if ssid_len > SSID_BYTES || password_len > PASSWORD_BYTES {
            return None;
        }
        let hint_at = entry + 2 + SSID_BYTES + PASSWORD_BYTES;
        let hint = LinkHint::new(
            record[hint_at..hint_at + 6].try_into().ok()?,
            record[hint_at + 6],
        );
        networks.place(
            index,
            Ssid::from_octets(&record[entry + 1..entry + 1 + ssid_len]),
            Password::from_bytes(
                &record[entry + 2 + SSID_BYTES..entry + 2 + SSID_BYTES + password_len],
            ),
            if hint.is_known() {
                hint
            } else {
                LinkHint::NONE
            },
        );
    }
    Some((
        sequence,
        Record {
            networks,
            key,
            ca: Some(ca),
            names,
            web,
            timezone,
            sntp_server,
            pcf_config,
            log_config,
        },
    ))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            let carry = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & carry);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        bytes: [u8; REGION_BYTES as usize],
        dead: bool,
        torn: bool,
    }

    impl Fake {
        fn blank() -> Self {
            Self {
                bytes: [0xFF; REGION_BYTES as usize],
                dead: false,
                torn: false,
            }
        }

        fn network(name: &str, password: &str) -> Credentials {
            Credentials::from_text(name, password).expect("a name and passphrase the radio takes")
        }
    }

    impl FlashRegion for &mut Fake {
        fn len(&self) -> u32 {
            self.bytes.len() as u32
        }

        fn read(&mut self, offset: u32, into: &mut [u8]) -> Result<(), RegionError> {
            if self.dead {
                return Err(RegionError::Refused);
            }
            let from = offset as usize;
            into.copy_from_slice(&self.bytes[from..from + into.len()]);
            Ok(())
        }

        fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), RegionError> {
            if self.dead || self.torn {
                return Err(RegionError::Refused);
            }
            let from = offset as usize;
            self.bytes[from..from + bytes.len()].copy_from_slice(bytes);
            Ok(())
        }

        fn erase(&mut self, offset: u32, bytes: u32) -> Result<(), RegionError> {
            if self.dead {
                return Err(RegionError::Refused);
            }
            let from = offset as usize;
            self.bytes[from..from + bytes as usize].fill(0xFF);
            Ok(())
        }
    }

    #[test]
    fn a_part_that_was_never_written_reads_as_blank() {
        let mut fake = Fake::blank();
        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Blank);
        assert!(store.networks().is_empty());
    }

    #[test]
    fn a_saved_network_is_still_there_after_a_reset() {
        let mut fake = Fake::blank();
        let (mut store, _) = Store::open(&mut fake);
        assert_eq!(
            store.remember(&Fake::network("neighbour", "hunter2")),
            Ok(false)
        );

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.networks().len(), 1);
        assert_eq!(
            store.networks().get(0),
            Some(Fake::network("neighbour", "hunter2"))
        );
        assert_eq!(store.networks().get(1), None);
    }

    #[test]
    fn a_hint_survives_a_reset_and_a_retyped_password() {
        let mut fake = Fake::blank();
        let ssid = Fake::network("neighbour", "hunter2").ssid;
        let hint = LinkHint::new([0x02, 0x00, 0x00, 0x00, 0x00, 0x07], 6);
        {
            let (mut store, _) = Store::open(&mut fake);
            store
                .remember_with_hint(&Fake::network("neighbour", "hunter2"), hint)
                .expect("writable");
        }

        let (mut store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.networks().hint_of(&ssid), hint);

        store
            .remember(&Fake::network("neighbour", "other"))
            .expect("writable");
        let (store, _) = Store::open(&mut fake);
        assert_eq!(store.networks().hint_of(&ssid), hint);
        assert_eq!(
            store.networks().get(0),
            Some(Fake::network("neighbour", "other"))
        );
    }

    #[test]
    fn learning_a_channel_writes_once_and_only_when_it_moves() {
        let mut fake = Fake::blank();
        let network = Fake::network("neighbour", "hunter2");
        let first = LinkHint::new([0x02, 0x00, 0x00, 0x00, 0x00, 0x07], 6);
        let second = LinkHint::new([0x02, 0x00, 0x00, 0x00, 0x00, 0x08], 11);
        let (mut store, _) = Store::open(&mut fake);
        store.remember(&network).expect("writable");
        assert_eq!(store.networks().hint_of(&network.ssid), LinkHint::NONE);

        assert_eq!(store.learn(&network.ssid, first), Ok(true));
        assert_eq!(
            store.learn(&network.ssid, first),
            Ok(false),
            "the same access point on the same channel is not a new write"
        );
        assert_eq!(store.learn(&network.ssid, second), Ok(true));
        let (store, _) = Store::open(&mut fake);
        assert_eq!(store.networks().hint_of(&network.ssid), second);
    }

    #[test]
    fn a_record_of_another_version_is_read_as_nothing() {
        let mut fake = Fake::blank();
        let network = Fake::network("neighbour", "hunter2");
        let mut networks = SavedNetworks::empty();
        networks.remember(&network);
        let mut record = [0u8; RECORD_BYTES];
        let written = encode(
            &networks,
            None,
            None,
            CertNames::EMPTY,
            WebConfig::DEFAULT,
            UtcOffset::default(),
            SntpServer::default(),
            PcfConfig::DEFAULT,
            LogConfig::DEFAULT,
            1,
            &mut record,
        );
        for version in [0, 3, 4] {
            record[4] = version;
            let end = HEADER_BYTES + networks.len() * ENTRY_BYTES;
            let checksum = crc32(&record[..end]).to_le_bytes();
            record[end..end + CRC_BYTES].copy_from_slice(&checksum);
            fake.bytes[..written].copy_from_slice(&record[..written]);

            let (store, opened) = Store::open(&mut fake);
            assert_eq!(opened, Opened::Blank, "version {version}");
            assert!(store.networks().is_empty());
            assert_eq!(store.web(), WebConfig::DEFAULT);
        }
    }

    #[test]
    fn the_web_configuration_survives_a_reset_and_only_a_change_writes() {
        let mut fake = Fake::blank();
        let config = WebConfig::resolve(true, true, false).expect("both listeners");
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(store.web(), WebConfig::DEFAULT);
            assert_eq!(store.set_web(config), Ok(true));
            assert_eq!(store.set_web(config), Ok(false), "no second write");
        }

        let (mut store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.web(), config);
        let https_only = WebConfig::resolve(false, true, false).expect("https only");
        assert_eq!(store.set_web(https_only), Ok(true));

        let (store, _) = Store::open(&mut fake);
        assert_eq!(store.web(), https_only);
    }

    #[test]
    fn the_timezone_and_sntp_server_survive_a_reset_and_only_a_change_writes() {
        let mut fake = Fake::blank();
        let timezone = UtcOffset::from_minutes(-300).expect("valid offset");
        let server = SntpServer::PRESETS[2];
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(store.timezone(), UtcOffset::default());
            assert_eq!(store.sntp_server(), SntpServer::default());
            assert_eq!(store.set_timezone(timezone), Ok(true));
            assert_eq!(store.set_timezone(timezone), Ok(false), "no second write");
            assert_eq!(store.set_sntp_server(server), Ok(true));
            assert_eq!(store.set_sntp_server(server), Ok(false), "no second write");
        }

        let (mut store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.timezone(), timezone);
        assert_eq!(store.sntp_server(), server);
        let other = SntpServer::from_text("192.0.2.10").expect("ipv4 literal");
        assert_eq!(store.set_sntp_server(other), Ok(true));
        let (store, _) = Store::open(&mut fake);
        assert_eq!(store.sntp_server(), other);
    }

    #[test]
    fn the_pcf_config_survives_a_reset_and_only_a_change_writes() {
        let mut fake = Fake::blank();
        let mut config = PcfConfig::DEFAULT;
        assert!(config.apply_preset(0x48, crate::shared::model::PcfPreset::Yl40));
        assert!(config.set_channel(0x4F, 2, crate::shared::model::PcfChannelKind::RawAdc));
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(store.pcf_config(), PcfConfig::DEFAULT);
            assert_eq!(store.set_pcf_config(config), Ok(true));
            assert_eq!(store.set_pcf_config(config), Ok(false), "no second write");
        }

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.pcf_config(), config);
    }

    #[test]
    fn the_log_config_survives_a_reset_and_only_a_change_writes() {
        let mut fake = Fake::blank();
        let config = LogConfig {
            enabled: false,
            flush_interval_secs: 30,
            segment_bytes: 128 * 1024,
            total_bytes: 1024 * 1024,
            retention_days: 7,
        };
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(store.log_config(), LogConfig::DEFAULT);
            assert_eq!(store.set_log_config(config), Ok(true));
            assert_eq!(store.set_log_config(config), Ok(false), "no second write");
        }

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.log_config(), config);
    }

    #[test]
    fn a_version_one_record_loads_its_saved_networks_with_default_log_settings() {
        let mut fake = Fake::blank();
        let network = Fake::network("neighbour", "hunter2");
        let timezone = UtcOffset::from_minutes(120).expect("valid offset");
        let mut networks = SavedNetworks::empty();
        networks.remember(&network);
        let mut current = [0u8; RECORD_BYTES];
        encode(
            &networks,
            None,
            None,
            CertNames::EMPTY,
            WebConfig::DEFAULT,
            timezone,
            SntpServer::default(),
            PcfConfig::DEFAULT,
            LogConfig::DEFAULT,
            1,
            &mut current,
        );
        let body = networks.len() * ENTRY_BYTES;
        let mut legacy = [0u8; RECORD_BYTES];
        legacy[..LEGACY_HEADER_BYTES].copy_from_slice(&current[..LEGACY_HEADER_BYTES]);
        legacy[4] = VERSION_V1;
        legacy[LEGACY_HEADER_BYTES..LEGACY_HEADER_BYTES + body]
            .copy_from_slice(&current[HEADER_BYTES..HEADER_BYTES + body]);
        let end = LEGACY_HEADER_BYTES + body;
        let checksum = crc32(&legacy[..end]).to_le_bytes();
        legacy[end..end + CRC_BYTES].copy_from_slice(&checksum);
        fake.bytes[..end + CRC_BYTES].copy_from_slice(&legacy[..end + CRC_BYTES]);

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.networks().get(0), Some(network));
        assert_eq!(store.timezone(), timezone);
        assert_eq!(store.log_config(), LogConfig::DEFAULT);
    }

    #[test]
    fn a_record_with_an_unknown_pcf_code_is_read_as_nothing() {
        let mut fake = Fake::blank();
        let mut record = [0u8; RECORD_BYTES];
        let written = encode(
            &SavedNetworks::empty(),
            None,
            None,
            CertNames::EMPTY,
            WebConfig::DEFAULT,
            UtcOffset::default(),
            SntpServer::default(),
            PcfConfig::DEFAULT,
            LogConfig::DEFAULT,
            1,
            &mut record,
        );
        record[PCF_AT + 5] = 9;
        let checksum = crc32(&record[..HEADER_BYTES]).to_le_bytes();
        record[HEADER_BYTES..HEADER_BYTES + CRC_BYTES].copy_from_slice(&checksum);
        fake.bytes[..written].copy_from_slice(&record[..written]);

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Blank);
        assert_eq!(store.pcf_config(), PcfConfig::DEFAULT);
    }

    #[test]
    fn a_record_with_a_malformed_sntp_server_is_read_as_nothing() {
        let mut fake = Fake::blank();
        let network = Fake::network("neighbour", "hunter2");
        let mut networks = SavedNetworks::empty();
        networks.remember(&network);
        let mut record = [0u8; RECORD_BYTES];
        let written = encode(
            &networks,
            None,
            None,
            CertNames::EMPTY,
            WebConfig::DEFAULT,
            UtcOffset::default(),
            SntpServer::default(),
            PcfConfig::DEFAULT,
            LogConfig::DEFAULT,
            1,
            &mut record,
        );
        record[SNTP_AT] = 4;
        record[SNTP_AT + 1..SNTP_AT + 5].copy_from_slice(b"a..b");
        let end = HEADER_BYTES + networks.len() * ENTRY_BYTES;
        let checksum = crc32(&record[..end]).to_le_bytes();
        record[end..end + CRC_BYTES].copy_from_slice(&checksum);
        fake.bytes[..written].copy_from_slice(&record[..written]);

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Blank);
        assert_eq!(store.sntp_server(), SntpServer::default());
    }

    #[test]
    fn a_web_configuration_with_no_listener_is_refused() {
        assert!(WebConfig::resolve(false, false, false).is_none());
        assert!(WebConfig::resolve(false, false, true).is_none());
        let forced = WebConfig::resolve(true, false, true).expect("HTTP only");
        assert!(!forced.redirect);
        assert_eq!(WebConfig::from_bits(forced.bits()), Some(forced));
        assert_eq!(WebConfig::from_bits(0b100), None);
    }

    #[test]
    fn the_ca_and_the_extra_names_survive_a_reset() {
        let mut fake = Fake::blank();
        let ca = [0x5a; CA_KEY_BYTES];
        let mut names = CertNames::empty();
        names
            .set_from_text("console.test, desk.example")
            .expect("two DNS names");
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(store.ca(), None);
            assert_eq!(store.set_ca(Some(ca)), Ok(true));
            assert_eq!(store.set_names(names), Ok(true));
            assert_eq!(store.set_names(names), Ok(false), "no second write");
        }

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.ca(), Some(&ca));
        assert_eq!(store.names(), &names);
        assert_eq!(store.names().get(0), Some(&b"console.test"[..]));
    }

    #[test]
    fn a_name_that_is_not_a_dns_label_is_refused() {
        let mut names = CertNames::empty();
        assert!(names.set_from_text("ok.local").is_ok());
        assert!(names.set_from_text("../bad").is_err());
        assert!(
            names.set_from_text("has space").is_ok(),
            "two names, both plain"
        );
        assert!(names.set_from_text("a.b.c.d.e.f").is_ok());
        assert!(names.set_from_text("bad_underscore").is_err());
        assert!(names.set_from_text("1.2.3.4").is_ok());
        assert!(
            names
                .set_from_text(&"a".repeat(CERT_NAME_BYTES + 1))
                .is_err()
        );
        assert!(names.set_from_text("one,two,three,four,five").is_err());
    }

    #[test]
    fn a_kept_key_survives_a_reset_and_only_a_change_writes() {
        let mut fake = Fake::blank();
        let first = DeviceKey::literal(b"ABCD2345");
        let second = DeviceKey::literal(b"WXYZ2345");
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(store.key(), None);
            assert_eq!(store.set_key(Some(first)), Ok(true));
            assert_eq!(store.set_key(Some(first)), Ok(false), "no second write");
        }

        let (mut store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.key(), Some(first));
        assert_eq!(store.set_key(Some(second)), Ok(true));
        assert_eq!(store.set_key(None), Ok(true));

        let (store, _) = Store::open(&mut fake);
        assert_eq!(
            store.key(),
            None,
            "clearing is a write, not a forgotten field"
        );
    }

    #[test]
    fn the_list_keeps_its_order_and_replaces_a_name_in_place() {
        let mut fake = Fake::blank();
        let (mut store, _) = Store::open(&mut fake);
        for index in 0..MAX_SAVED_NETWORKS {
            assert_eq!(
                store.remember(&Fake::network(&format!("net{index}"), "p")),
                Ok(false)
            );
        }
        assert_eq!(store.remember(&Fake::network("net3", "changed")), Ok(true));

        let (store, _) = Store::open(&mut fake);
        assert_eq!(store.networks().len(), MAX_SAVED_NETWORKS);
        assert_eq!(
            store.networks().get(0),
            Some(Fake::network("net3", "changed"))
        );
        assert_eq!(
            store.networks().get(MAX_SAVED_NETWORKS - 1),
            Some(Fake::network("net0", "p"))
        );
    }

    #[test]
    fn the_newest_of_two_valid_records_is_the_one_that_loads() {
        let mut fake = Fake::blank();
        let (mut store, _) = Store::open(&mut fake);
        for name in ["one", "two", "three"] {
            store.remember(&Fake::network(name, "p")).expect("writable");
        }
        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.networks().get(0), Some(Fake::network("three", "p")));
        assert_eq!(store.networks().get(1), Some(Fake::network("two", "p")));
    }

    #[test]
    fn a_save_that_lost_power_keeps_the_list_from_before_it() {
        let mut fake = Fake::blank();
        {
            let (mut store, _) = Store::open(&mut fake);
            store
                .remember(&Fake::network("one", "p"))
                .expect("writable");
            store
                .remember(&Fake::network("two", "p"))
                .expect("writable");
        }

        fake.torn = true;
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(
                store.remember(&Fake::network("three", "p")),
                Err(RegionError::Refused)
            );
        }
        fake.torn = false;

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.networks().get(0), Some(Fake::network("two", "p")));
        assert_eq!(store.networks().get(1), Some(Fake::network("one", "p")));
        assert_eq!(store.networks().get(2), None);
    }

    #[test]
    fn a_record_whose_tail_never_landed_is_not_a_record() {
        let mut fake = Fake::blank();
        let (mut store, _) = Store::open(&mut fake);
        store
            .remember(&Fake::network("halfwritten", "p"))
            .expect("writable");

        let written = HEADER_BYTES + ENTRY_BYTES + CRC_BYTES;
        fake.bytes[written - CRC_BYTES..written].fill(0xFF);

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Blank);
        assert!(store.networks().is_empty());
    }

    #[test]
    fn a_part_that_will_not_answer_is_an_empty_store_that_says_which() {
        let mut fake = Fake::blank();
        fake.dead = true;
        let (mut store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Unreadable(RegionError::Refused));
        assert!(store.networks().is_empty());
        assert_eq!(
            store.remember(&Fake::network("nowhere", "p")),
            Err(RegionError::Refused)
        );
    }

    #[test]
    fn a_forgotten_network_is_gone_after_a_reset_and_the_rest_keeps_its_order() {
        let mut fake = Fake::blank();
        let (mut store, _) = Store::open(&mut fake);
        for name in ["one", "two", "three"] {
            store.remember(&Fake::network(name, "p")).expect("writable");
        }
        assert_eq!(store.forget(&Ssid::from_octets(b"two")), Ok(true));

        let (store, opened) = Store::open(&mut fake);
        assert_eq!(opened, Opened::Loaded);
        assert_eq!(store.networks().len(), 2);
        assert_eq!(store.networks().get(0), Some(Fake::network("three", "p")));
        assert_eq!(store.networks().get(1), Some(Fake::network("one", "p")));
        assert_eq!(store.networks().get(2), None);
    }

    #[test]
    fn forgetting_a_name_this_device_does_not_hold_writes_nothing() {
        let mut fake = Fake::blank();
        {
            let (mut store, _) = Store::open(&mut fake);
            store
                .remember(&Fake::network("one", "p"))
                .expect("writable");
        }
        let after_the_save = fake.bytes;
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(store.forget(&Ssid::from_octets(b"other")), Ok(false));
            assert_eq!(
                store.networks().len(),
                1,
                "a name it does not hold is not a forget"
            );
        }
        assert_eq!(
            fake.bytes, after_the_save,
            "and it is not a write either: nothing was erased to say so"
        );
    }

    #[test]
    fn a_forget_that_lost_power_keeps_the_name_it_was_erasing() {
        let mut fake = Fake::blank();
        {
            let (mut store, _) = Store::open(&mut fake);
            for name in ["one", "two"] {
                store.remember(&Fake::network(name, "p")).expect("writable");
            }
        }
        fake.torn = true;
        {
            let (mut store, _) = Store::open(&mut fake);
            assert_eq!(
                store.forget(&Ssid::from_octets(b"two")),
                Err(RegionError::Refused)
            );
        }
        fake.torn = false;

        let (store, _) = Store::open(&mut fake);
        assert_eq!(store.networks().len(), 2);
        assert_eq!(store.networks().get(0), Some(Fake::network("two", "p")));
    }

    #[test]
    fn the_keys_are_the_names_and_not_what_joins_them() {
        let mut networks = SavedNetworks::empty();
        networks.remember(&Fake::network("one", "secret"));
        networks.remember(&Fake::network("two", "other"));

        assert!(networks.holds(&Ssid::from_octets(b"one")));
        assert!(networks.holds(&Ssid::from_octets(b"two")));
        assert!(!networks.holds(&Ssid::from_octets(b"three")));
        assert!(!SavedNetworks::empty().holds(&Ssid::from_octets(b"one")));
    }

    #[test]
    fn the_widest_name_and_the_longest_passphrase_round_trip() {
        let credentials = Fake::network(&"s".repeat(SSID_BYTES), &"p".repeat(PASSWORD_BYTES - 1));
        let mut fake = Fake::blank();
        let (mut store, _) = Store::open(&mut fake);
        store.remember(&credentials).expect("writable");
        let (store, _) = Store::open(&mut fake);
        assert_eq!(store.networks().get(0), Some(credentials));
    }

    #[test]
    fn a_network_with_no_passphrase_round_trips() {
        let credentials = Fake::network("cafe", "");
        let mut fake = Fake::blank();
        let (mut store, _) = Store::open(&mut fake);
        store.remember(&credentials).expect("writable");
        let (store, _) = Store::open(&mut fake);
        assert_eq!(store.networks().get(0), Some(credentials));
    }
}
