//! The records more than one page reads: what the workers write and the render loop observes,
//! plus the aggregates that compose them. Nothing here paints, drives a pin or opens a file, so
//! every record compiles for a host test with no board attached.

mod audio;

mod certificate;

mod clipboard;

mod command;

mod device;

mod diagnostics;

mod display;

mod effects;

mod files;

mod health;

mod http;

mod light;

mod log_config;

mod media;

mod motion;

mod network;

#[cfg(feature = "page-model")]
mod network_view;

mod pcf8591;

mod playback;

mod recording;

mod scroll;

mod server;

mod sntp;

mod status;

mod time;

mod touch;

pub use self::audio::{AudioState, AudioView};

pub use crate::drivers::audio::AudioPhase;

pub use self::certificate::{CertInfo, CertificateState, fingerprint_text};

pub use self::clipboard::Clipboard;

pub use self::command::{Command, FileCommand, MediaCommand, SystemCommand};

pub use self::device::{DeviceFacts, DeviceState};

pub use self::display::{DisplayOutputs, DisplayPolicy, DisplayState};

pub use self::diagnostics::DiagnosticsState;

pub use self::effects::Effects;

pub use self::files::{
    FILE_NAME_BYTES, FILE_PATH_BYTES, FILE_ROWS, FileError, FilePath, recording_id_at,
};

pub use self::health::Health;

pub use self::http::{
    Answer, Dispatch, FetchReport, GATEWAY_ROW, HTTP_CANDIDATES, HTTP_LANES, HttpCommand,
    HttpState, Report, Tally,
};
#[cfg(feature = "page-model")]
pub(crate) use self::http::{Bits as HttpBits, Phase as HttpPhase};

pub use self::status::{
    ButtonMark, FADE_STEP_MS, InputMark, LINGER_MS, LinkMark, RemoteMark, StatusBand, TouchMark,
};
pub use self::time::{
    MAX_YEAR, MIN_YEAR, MonthDay, OffsetLabel, TimeOfDay, UtcOffset, WallClock, days_in_month,
    first_weekday,
};

pub use self::light::{
    Backlight, Breath, COLOR_GROUPS, EFFECTS, GlassBreath, Glow, GlowPattern, GlowScope, LampLine,
    LightState, Notice, NoticeKind, PALETTE, PEAK_FLOOR, next_effect, trough,
};

pub use self::media::{
    LocalMediaError, LocalMediaKind, LocalMediaPhase, LocalMediaState, media_kind_for_name,
    media_kind_for_path,
};

pub use self::log_config::{
    LOG_CONFIG_BYTES, LOG_FLUSH_SECS_DEFAULT, LOG_FLUSH_SECS_MAX, LOG_FLUSH_SECS_MIN,
    LOG_RETENTION_DAYS_DEFAULT, LOG_RETENTION_DAYS_MAX, LOG_RETENTION_DAYS_MIN,
    LOG_SEGMENT_BYTES_DEFAULT, LOG_SEGMENT_BYTES_MAX, LOG_SEGMENT_BYTES_MIN,
    LOG_TOTAL_BYTES_DEFAULT, LOG_TOTAL_BYTES_MAX, LOG_TOTAL_BYTES_MIN, LogConfig,
};

pub use self::motion::MotionState;

pub use self::network::NetworkState;

#[cfg(feature = "page-model")]
pub(crate) use self::network_view::entry::{Pending as EntryPending, Shift as EntryShift};
#[cfg(feature = "page-model")]
pub use self::network_view::{Entry, LIST_ROWS, NetworkView, SetupWait};

pub use crate::drivers::network::NetworkCommand;

pub use self::pcf8591::{
    ALL_RAW_CHANNELS, PCF_ADDRESSES, PCF_CHANNELS, PCF_CONFIG_BYTES, PcfChannelKind, PcfConfig,
    PcfPreset, YL40_CHANNELS, ldr_percent, ntc_c_x10, percent,
};

pub use self::playback::{DEFAULT_VOLUME, PlaybackCommand, PlaybackState, PlaybackView};

pub use self::recording::{MAX_RECORDINGS, RecordingCommand, RecordingState, RecordingSummary};

pub use self::scroll::ScrollBarMode;

pub use self::server::{SERVER_PAUSE_SECS, ServerState};
pub use self::sntp::{SNTP_SERVER_BYTES, SntpServer, SntpSync};

pub use crate::drivers::playback::PlaybackPhase;

pub use self::touch::{LivePoint, TouchState, TouchView};

pub use crate::drivers::board::Backed;
mod sensors;
pub use self::sensors::{
    CivilTime, ClockWrite, ENV_SLOTS, MAX_SENSOR_ENTRIES, SENSOR_ABSENT, SENSOR_BMP180,
    SENSOR_DHT12, SENSOR_DS3231, SENSOR_FAULT, SENSOR_INVALID, SENSOR_PCF8591, SENSOR_READY,
    SensorEntry, SensorSnapshot,
};

pub use crate::drivers::surface::{MAX_LIGHTS, SurfaceRole};
