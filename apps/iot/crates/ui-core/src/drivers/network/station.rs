use alloc::vec::Vec;

use super::access::{AccessPoint, Ssid};
use super::credentials::{Credentials, JoinRequest, LinkHint};
use super::link::{Ipv4, LinkStatus, NetworkError, SetupHost};

use crate::drivers::credentials::CertNames;
use crate::shared::model::{LogConfig, PcfConfig, UtcOffset};
use crate::web::WebConfig;
use crate::web::key::DeviceKey;

/// A Wi-Fi station a board wired.
pub trait Station {
    type Device: Send;

    fn scan(&mut self) -> impl Future<Output = Result<Vec<AccessPoint>, NetworkError>>;

    fn begin_connect(&mut self, credentials: &Credentials) -> Result<(), NetworkError>;

    fn begin_connect_hinted(
        &mut self,
        credentials: &Credentials,
        hint: LinkHint,
    ) -> Result<(), NetworkError> {
        let _ = hint;
        self.begin_connect(credentials)
    }

    fn await_connected(&mut self) -> impl Future<Output = Result<(), NetworkError>>;

    fn disconnect(&mut self) -> impl Future<Output = Result<(), NetworkError>>;

    fn status(&self) -> LinkStatus;

    /// Whether the driver still holds the station. `status` is the last report the worker drew;
    /// this is the radio's own word, so a drop the driver takes on its own shows up before the
    /// address watchdog has counted its windows.
    fn is_connected(&self) -> bool;

    fn note_address(&mut self, address: Option<Ipv4>);

    fn take_device(&mut self) -> Option<Self::Device>;

    fn begin_setup(&mut self, ssid: &Ssid, secured: bool) -> Result<Self::Device, NetworkError>;

    /// Changes the access point's security without taking it down, so the interface the stack holds
    /// stays valid. The panel's toggle does not use it: `[实测]` the phone then read as connected while
    /// no request reached the stack (`@/records/iot/wifi.md`).
    fn retune_setup(&mut self, ssid: &Ssid, secured: bool) -> Result<(), NetworkError>;

    fn end_setup(&mut self) -> Result<(), NetworkError>;
}

/// What the network task must do, taken from the panel one request at a time.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NetworkCommand {
    Join(JoinRequest),
    Leave,
    LeaveSetup {
        from: SetupHost,
    },
    SwitchHost {
        from: SetupHost,
    },
    SetupOpen {
        from: SetupHost,
        open: bool,
    },
    ScanNow,
    Forget(Ssid),
    /// The setup page chose the key; the worker keeps it in the credential record.
    SetKey(DeviceKey),
    /// The setup page chose which station listeners run.
    SetWeb(WebConfig),
    /// The page replaced the extra DNS names the leaf certificate carries.
    SetCertNames(CertNames),
    /// The page asked for a new CA; the old anchor stops matching immediately.
    RegenerateCa,
    /// The clock page chose a fixed local display offset; the worker persists it.
    SetTimezone(UtcOffset),
    /// The clock page chose an SNTP server; the worker persists it.
    SetSntpServer(crate::shared::model::SntpServer),
    /// The PCF8591 channel meanings changed; the worker persists them.
    SetPcfConfig(PcfConfig),
    /// System log settings changed; the worker persists them.
    SetLogConfig(LogConfig),
    /// A manual SNTP sync was requested; the shared trigger reaches the SNTP worker directly.
    SyncSntp,
    /// The splash is over, and this is whether the hold asked for setup mode. A boot decision
    /// the page made; the worker takes it as a command rather than watching the page.
    SplashOver {
        setup: bool,
    },
}

impl NetworkCommand {
    /// Setup requests only mean something inside a setup session; everywhere else they are
    /// stale and the worker drops them.
    pub const fn is_setup(&self) -> bool {
        matches!(
            self,
            Self::LeaveSetup { .. } | Self::SwitchHost { .. } | Self::SetupOpen { .. }
        )
    }
}
