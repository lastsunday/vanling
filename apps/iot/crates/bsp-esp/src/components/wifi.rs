//! The Wi-Fi station: what a scan keeps, how a connection is made to fail, and what "connected"
//! means. A saved hint names one AP and channel and skips the walk. `[实测]` the driver's fast
//! scan connected at −79 dBm while a −73 dBm AP of the same name was in range.

use alloc::{boxed::Box, vec::Vec};
use esp_radio::wifi::{
    AuthenticationMethod, AuthenticationMethodConfig, Config, ControllerConfig, CountryInfo,
    DisconnectReason, Interface, Password, PowerSaveMode, Ssid, WifiController, WifiError,
    ap::AccessPointConfig,
    scan::{AccessPointInfo, ScanConfig, ScanTypeConfig},
    sta::{DisconnectedInfo, ScanMethod, StationConfig},
};
use iot_core::drivers::network::{
    AccessPoint, Credentials, Ipv4, LinkHint, LinkPhase, LinkStatus, MAX_LISTED_APS, NetworkError,
    SetupPass, Ssid as NetSsid, Station, rank_aps,
};
use iot_core::provision::SETUP_PASS_LEN;

pub type EspInterface = Interface;

const SCAN_REQUESTS: usize = MAX_LISTED_APS * 2;

/// Every 802.11 frame lands in one of these before the driver copies it up; a full set is a
/// frame the hardware cannot ACK. Four plus four dynamic leave the rest of the 48 KiB driver
/// heap to TX (`@/records/iot/wifi.md`).
const STATIC_RX_BUFFERS: u8 = 4;
const DYNAMIC_RX_BUFFERS: u16 = 4;
const BLOCK_ACK_WINDOW: u8 = 4;
/// Slots hold pointers rather than buffers, so the depth is cheap; the eight RX buffers are
/// what bound it.
const RX_QUEUE: usize = 8;
/// Each queued frame holds a ~1.5 KB copy in the driver heap. A refused frame waits for the
/// next poll (`WIFI_TX_RETRY`) instead of being dropped (`@/records/iot/wifi.md`).
const DYNAMIC_TX_BUFFERS: u16 = 4;
const TX_QUEUE: usize = 4;

const STRONGEST_RETRIES: u8 = 3;
// Beacons between wake-ups. Mains-powered, so nothing is won by sleeping; `[实测]` the station
// answered for minutes at 1 and not at 10, though the link also went bad at 1
// (`@/records/iot/wifi.md`).
const LISTEN_INTERVAL: u16 = 1;

// 16 dBm in the driver's 0.25 dBm units: 5 dBm lost every reply on this bench, and 20 dBm is
// where `esp-radio`'s own notes report authentication failures. 8.5 dBm measured worse here
// (335–903 ms average RTT against 20–280 ms at 16), so the `esphome` report that a lower
// setting fixed an S3 does not carry over (`iot/wifi.md`).
const TX_POWER: i8 = 64;

// **Do not drop this to the driver's 10–20 ms default**: a sweep then reports one or two APs,
// where 50–120 ms takes ~0.8 s and reports three to six. See `@/records/iot/wifi.md`.
const CHANNEL_DWELL: ScanTypeConfig = ScanTypeConfig::Active {
    min: esp_hal::time::Duration::from_millis(50),
    max: esp_hal::time::Duration::from_millis(120),
};

pub struct EspStation {
    controller: WifiController<'static>,
    device: Option<EspInterface>,
    status: LinkStatus,
    setup_pass: SetupPass,
}

// Digits and letters with no pair a person mixes up — no `0`/`o`, no `1`/`l` — so it can be
// copied off a 320 px row and typed into a phone's keypad.
const SETUP_PASS_ALPHABET: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";

impl EspStation {
    pub fn new(wifi: esp_hal::peripherals::WIFI<'static>) -> Result<Self, NetworkError> {
        let interface = Interface::try_station().ok_or_else(|| {
            log::error!("[WIFI] the station interface is already taken");
            NetworkError::Driver
        })?;
        let controller = WifiController::new(
            wifi,
            ControllerConfig::default()
                .with_country_info(CountryInfo::from(*b"CN"))
                .with_static_rx_buf_num(STATIC_RX_BUFFERS)
                .with_dynamic_rx_buf_num(DYNAMIC_RX_BUFFERS)
                .with_dynamic_tx_buf_num(DYNAMIC_TX_BUFFERS)
                .with_rx_ba_win(BLOCK_ACK_WINDOW)
                .with_rx_queue_size(RX_QUEUE)
                .with_tx_queue_size(TX_QUEUE),
        )
        .map_err(Self::kind_of)?;
        log::info!(
            "[WIFI] driver heap {} B of {} B left after init",
            iot_chip_esp::radio_heap_free(),
            iot_chip_esp::radio_heap_total()
        );

        Ok(Self {
            controller,
            device: Some(interface),
            status: LinkStatus::default(),
            setup_pass: Self::make_setup_pass(),
        })
    }

    fn make_setup_pass() -> SetupPass {
        let rng = esp_hal::rng::Rng::new();
        let mut text = [0u8; SETUP_PASS_LEN];
        for slot in &mut text {
            *slot = SETUP_PASS_ALPHABET[rng.random() as usize % SETUP_PASS_ALPHABET.len()];
        }
        SetupPass::from_array(text)
    }

    fn kind_of(error: WifiError) -> NetworkError {
        let kind = match error {
            WifiError::OutOfMemory => NetworkError::NoMemory,
            WifiError::InvalidArguments
            | WifiError::InvalidSsid
            | WifiError::InvalidPassword
            | WifiError::Unsupported => NetworkError::InvalidArguments,
            // The error set is `non_exhaustive`; everything unnamed stays `Driver`.
            _ => NetworkError::Driver,
        };
        log::error!("[WIFI] driver refused: {error:?} ({kind:?})");
        kind
    }

    fn kind_of_disconnect(disconnected: &DisconnectedInfo) -> NetworkError {
        log::error!(
            "[WIFI] left {:?}: {:?} at {} dBm",
            disconnected.ssid.as_str(),
            disconnected.reason,
            disconnected.rssi
        );
        // Only the reasons a user at the panel can act on become kinds of their own; a wrong
        // guess puts a confident word on a failure nobody diagnosed.
        match disconnected.reason {
            DisconnectReason::NoAccessPointFound | DisconnectReason::BeaconTimeout => {
                NetworkError::NotFound
            }
            DisconnectReason::AuthenticationFailed
            | DisconnectReason::FourWayHandshakeTimeout
            | DisconnectReason::HandshakeTimeout => NetworkError::Credentials,
            _ => NetworkError::Driver,
        }
    }

    fn row(record: &AccessPointInfo) -> AccessPoint {
        AccessPoint {
            ssid: NetSsid::from_octets(record.ssid.as_str().as_bytes()),
            bssid: record.bssid,
            channel: record.channel,
            rssi: record.signal_strength,
            secured: record
                .auth_method
                .is_some_and(|method| method != AuthenticationMethod::None),
        }
    }

    fn config_for(credentials: &Credentials, hint: LinkHint) -> Result<Config, NetworkError> {
        let ssid = Ssid::try_from(credentials.ssid.as_bytes()).map_err(Self::kind_of)?;
        let auth = if credentials.password.is_empty() {
            AuthenticationMethodConfig::Open
        } else {
            AuthenticationMethodConfig::Wpa2Personal(
                Password::try_from(credentials.password.as_bytes()).map_err(Self::kind_of)?,
            )
        };
        let known = hint.is_known();
        let mut station = StationConfig::default()
            .with_ssid(ssid)
            .with_authentication(auth)
            .with_scan_method(if known {
                ScanMethod::Fast
            } else {
                ScanMethod::AllChannels
            })
            .with_failure_retry_cnt(STRONGEST_RETRIES)
            .with_listen_interval(LISTEN_INTERVAL);
        if known {
            station = station.with_bssid(hint.bssid).with_channel(hint.channel);
        }
        Ok(Config::Station(station))
    }

    fn access_point_config(&self, ssid: &NetSsid, secured: bool) -> Result<Config, NetworkError> {
        let name = Ssid::try_from(ssid.as_bytes()).map_err(Self::kind_of)?;
        let mut access_point = AccessPointConfig::default().with_ssid(name);
        if secured {
            let password = Password::try_from(self.setup_pass.as_bytes()).map_err(Self::kind_of)?;
            access_point = access_point
                .with_authentication(AuthenticationMethodConfig::Wpa2Personal(password));
        }
        Ok(Config::AccessPointStation(
            StationConfig::default(),
            access_point,
        ))
    }

    /// The driver starts every mode at 5 dBm, which loses replies on this bench, so both hosts
    /// set this after their config lands.
    fn tune_link(&mut self) {
        if let Err(error) = self.controller.set_power_saving(PowerSaveMode::None) {
            log::warn!("[WIFI] the driver would not turn power saving off: {error:?}");
        }
        match self.controller.set_max_tx_power(TX_POWER) {
            Ok(()) => log::info!("[WIFI] transmit power set"),
            Err(error) => log::warn!("[WIFI] the driver would not set transmit power: {error:?}"),
        }
    }
}

impl Station for EspStation {
    type Device = EspInterface;

    async fn scan(&mut self) -> Result<Vec<AccessPoint>, NetworkError> {
        // A connected station has a phase worth keeping: the round is not what the link is.
        let phase = self.status.phase;
        self.status.phase = LinkPhase::Scanning;
        let config = ScanConfig::default()
            .with_max(SCAN_REQUESTS)
            .with_scan_type(CHANNEL_DWELL);
        let found = self.controller.scan_async(&config).await;
        self.status.phase = phase;
        let found = found.map_err(Self::kind_of)?;

        let rows = found.iter().map(Self::row).collect::<Vec<_>>();
        let ranked = rank_aps(&rows, MAX_LISTED_APS);
        for row in &ranked {
            log::debug!(
                "[WIFI] {:>4} dBm {} bars  channel {}  {}",
                row.rssi,
                row.bars(),
                row.channel,
                row.ssid.as_display_text().unwrap_or("<not drawable>")
            );
        }
        Ok(ranked)
    }

    fn begin_connect(&mut self, credentials: &Credentials) -> Result<(), NetworkError> {
        self.begin_connect_hinted(credentials, LinkHint::NONE)
    }

    fn begin_connect_hinted(
        &mut self,
        credentials: &Credentials,
        hint: LinkHint,
    ) -> Result<(), NetworkError> {
        let refusal = match Self::config_for(credentials, hint) {
            Ok(config) => self.controller.set_config(&config).err().map(Self::kind_of),
            Err(kind) => Some(kind),
        };
        if let Some(kind) = refusal {
            self.status.phase = LinkPhase::Failed(kind);
            return Err(kind);
        }

        self.status = self.status.with_address(None);
        self.status.ap = None;
        self.status.phase = LinkPhase::Connecting;
        log::info!(
            "[WIFI] {} B of the radio's heap free before the attempt",
            iot_chip_esp::radio_heap_free()
        );
        Ok(())
    }

    async fn await_connected(&mut self) -> Result<(), NetworkError> {
        let outcome = match self.controller.connect_async().await {
            Ok(connected) => {
                let rssi = match self.controller.ap_info() {
                    Ok(info) => info.signal_strength,
                    Err(error) => {
                        log::warn!("[WIFI] the link level could not be read: {error:?}");
                        0
                    }
                };
                self.status.ap = Some(AccessPoint {
                    ssid: NetSsid::from_octets(connected.ssid.as_str().as_bytes()),
                    bssid: connected.bssid,
                    channel: connected.channel,
                    rssi,
                    secured: connected.authmode != AuthenticationMethod::None,
                });
                log::info!(
                    "[WIFI] associated with {} on channel {} at {rssi} dBm, bssid {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                    connected.ssid.as_str(),
                    connected.channel,
                    connected.bssid[0],
                    connected.bssid[1],
                    connected.bssid[2],
                    connected.bssid[3],
                    connected.bssid[4],
                    connected.bssid[5]
                );
                self.tune_link();
                Ok(())
            }
            Err(esp_radio::wifi::ConnectionError::Failed(disconnected)) => {
                let kind = Self::kind_of_disconnect(&disconnected);
                self.status.phase = LinkPhase::Failed(kind);
                Err(kind)
            }
            Err(esp_radio::wifi::ConnectionError::WifiError(error)) => {
                let kind = Self::kind_of(error);
                self.status.phase = LinkPhase::Failed(kind);
                Err(kind)
            }
            Err(other) => {
                log::error!("[WIFI] association gave up: {other:?}");
                self.status.phase = LinkPhase::Failed(NetworkError::Driver);
                Err(NetworkError::Driver)
            }
        };
        log::info!(
            "[WIFI] {} B of the radio's heap left after the attempt ({})",
            iot_chip_esp::radio_heap_free(),
            match outcome {
                Ok(()) => "associated",
                Err(_) => "failed",
            }
        );
        outcome
    }

    async fn disconnect(&mut self) -> Result<(), NetworkError> {
        self.controller
            .disconnect_async()
            .await
            .map_err(Self::kind_of)?;
        self.status = LinkStatus::default();
        Ok(())
    }

    fn status(&self) -> LinkStatus {
        self.status
    }

    fn is_connected(&self) -> bool {
        self.controller.is_connected()
    }

    fn note_address(&mut self, address: Option<Ipv4>) {
        self.status = self.status.with_address(address);
    }

    fn take_device(&mut self) -> Option<Self::Device> {
        self.device.take()
    }

    fn begin_setup(&mut self, ssid: &NetSsid, secured: bool) -> Result<Self::Device, NetworkError> {
        let interface = Interface::try_access_point().ok_or_else(|| {
            log::error!("[WIFI] the access-point interface is already taken");
            NetworkError::Driver
        })?;
        let config = self.access_point_config(ssid, secured)?;
        self.controller.set_config(&config).map_err(Self::kind_of)?;
        self.tune_link();
        self.status = LinkStatus::default();
        self.status.setup_password = secured.then_some(self.setup_pass);
        Ok(interface)
    }

    fn retune_setup(&mut self, ssid: &NetSsid, secured: bool) -> Result<(), NetworkError> {
        let config = self.access_point_config(ssid, secured)?;
        self.controller.set_config(&config).map_err(Self::kind_of)?;
        self.status.setup_password = secured.then_some(self.setup_pass);
        Ok(())
    }

    fn end_setup(&mut self) -> Result<(), NetworkError> {
        self.controller
            .set_config(&Config::Station(StationConfig::default()))
            .map_err(Self::kind_of)?;
        self.status = LinkStatus::default();
        Ok(())
    }
}

pub fn start(radio: esp_hal::peripherals::WIFI<'static>) -> Option<Box<EspStation>> {
    match EspStation::new(radio) {
        Ok(station) => Some(Box::new(station)),
        Err(error) => {
            log::error!("[WIFI] the radio would not start: {error:?}");
            None
        }
    }
}
