use super::access::{AccessPoint, SetupPass};

/// An IPv4 address, kept as octets so nothing here needs a formatting crate.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Ipv4 {
    octets: [u8; 4],
}

impl Ipv4 {
    pub const fn from_octets(octets: [u8; 4]) -> Self {
        Self { octets }
    }

    pub const fn octets(&self) -> [u8; 4] {
        self.octets
    }
}

/// Where the link is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LinkPhase {
    #[default]
    Off,
    Scanning,
    Connecting,
    Connected,
    Failed(NetworkError),
}

/// What went wrong, coarsely: the driver logs its own error code with the call that
/// produced it, and this is the kind the state layer and the panel act on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetworkError {
    Busy,
    InvalidArguments,
    NoMemory,
    NotFound,
    Credentials,
    Driver,
}

/// Where setup mode is offered: the board's own panel, or the access point a phone connects
/// to and configures the device through.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SetupHost {
    #[default]
    Panel,
    AccessPoint,
}

/// What the page is about when that is not simply the link. Setup mode and the offline list each
/// carry facts that only mean something inside it, kept together so "setup on no host" or
/// "browsing with a link up" cannot be written down.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum NetworkMode {
    /// The page is about the link: [`LinkStatus::phase`] says what it is doing.
    #[default]
    Link,
    /// Nothing is saved and nothing is running: the offline list, still offering `SCAN | AP`.
    Browsing,
    /// Setup mode, served by `host`, with a way back when the device keeps a network to
    /// return to.
    Setup { host: SetupHost, cancellable: bool },
}

impl NetworkMode {
    /// Whether setup mode is what the page is about: the access point is up when the host is
    /// [`SetupHost::AccessPoint`].
    pub const fn is_setup(&self) -> bool {
        matches!(self, Self::Setup { .. })
    }

    /// Whether the page is the offline list.
    pub const fn is_browsing(&self) -> bool {
        matches!(self, Self::Browsing)
    }

    /// Which host is offering setup, if one is.
    pub const fn host(&self) -> Option<SetupHost> {
        match self {
            Self::Setup { host, .. } => Some(*host),
            Self::Link | Self::Browsing => None,
        }
    }

    /// Whether setup mode has somewhere to go back to.
    pub const fn is_cancellable(&self) -> bool {
        matches!(
            self,
            Self::Setup {
                cancellable: true,
                ..
            }
        )
    }
}

/// The link as the rest of the device reads it: one snapshot, copied rather than shared so
/// the panel can hold it without borrowing the driver.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct LinkStatus {
    pub phase: LinkPhase,
    /// The access point this station is on, once there is one.
    pub ap: Option<AccessPoint>,
    /// The address DHCP handed out, which is what makes the phase `Connected`.
    pub address: Option<Ipv4>,
    /// Whether the page is about the link, the offline list, or setup mode.
    pub mode: NetworkMode,
    /// Whether this device keeps at least one network.
    pub saved: bool,
    /// The passphrase the setup access point is up with, when it has one.
    pub setup_password: Option<SetupPass>,
}

impl LinkStatus {
    /// Whether there is a link to take down: an attempt in flight or one that worked.
    pub fn is_leavable(&self) -> bool {
        matches!(self.phase, LinkPhase::Connecting | LinkPhase::Connected)
    }

    /// Whether the phone's setup box is the page's screen: the access point is up and the
    /// phone is the host it serves.
    pub fn shows_setup_box(&self) -> bool {
        self.mode.host() == Some(SetupHost::AccessPoint)
    }

    /// This status as one page mode reports it: the panel's list is browsing, setup names its
    /// host, and everything else is the link itself.
    pub fn with_mode(self, mode: NetworkMode) -> Self {
        Self { mode, ..self }
    }

    /// This status with the stack's current address folded in — the definition in
    /// [`LinkPhase`] as a value: an address makes it `Connected`, losing the address goes
    /// back to `Connecting`, and a failure is left alone.
    pub fn with_address(mut self, address: Option<Ipv4>) -> Self {
        self.phase = match (self.phase, address) {
            (LinkPhase::Failed(kind), _) => LinkPhase::Failed(kind),
            (_, Some(_)) => LinkPhase::Connected,
            (LinkPhase::Connected, None) => LinkPhase::Connecting,
            (phase, None) => phase,
        };
        self.address = address;
        self
    }
}
