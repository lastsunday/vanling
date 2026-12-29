//! Per-part socket and buffer sizes for the page server, redirector and WebSocket lanes.
//! Every number that differs by part lives here so consumers never name a chip feature.

pub(super) const PAGE_RX_BYTES: usize = 1_460;
/// The setup entry is one 3.5 KB document with its script inlined, so one segment is enough.
pub(super) const PAGE_TX_BYTES: usize = 1_460;

/// Chrome opens six connections per host, and the phone's captive probe lands here too;
/// smoltcp has no accept backlog, so a SYN without a free listener is an RST. Thirteen is what
/// esp-idf's captive portal example runs. Three is what the C6's 184 KiB heap carries.
#[cfg(feature = "esp32s3")]
pub(super) const PAGE_SOCKETS: usize = 13;
#[cfg(not(feature = "esp32s3"))]
pub(super) const PAGE_SOCKETS: usize = 3;

/// Sixteen sockets are the S3's burst allowance: every buffer comes from the 6 MiB PSRAM heap.
/// The C6 carries four: a mixed HTTP/HTTPS pool needs at least two listeners per protocol so a
/// browser's control lane and remote view fit; three left one protocol with a single listener.
#[cfg(feature = "esp32s3")]
pub(super) const STA_PAGE_SOCKETS: usize = 16;
#[cfg(not(feature = "esp32s3"))]
pub(super) const STA_PAGE_SOCKETS: usize = 4;
const _: () = assert!(STA_PAGE_SOCKETS >= 4);

/// A TLS record may be up to one fragment, so the socket buffer has to hold a whole one; the
/// S3's 6 MiB PSRAM heap carries the larger side, the C6's 184 KiB DRAM only a 4 KiB record.
#[cfg(all(feature = "tls", feature = "esp32s3"))]
pub(super) const STA_RX_BYTES: usize = 12 * 1_024;
#[cfg(all(feature = "tls", not(feature = "esp32s3")))]
pub(super) const STA_RX_BYTES: usize = 4 * 1_024;
const _: () = assert!(STA_RX_BYTES >= PAGE_RX_BYTES);
#[cfg(not(feature = "tls"))]
pub(super) const STA_RX_BYTES: usize = 1_460;

/// Both the delayed-ACK stall and the record count scale with this: four 4 KiB buffers gave
/// 35-46 KB/s, and a TLS record does not fit one 4 KiB buffer at all.
#[cfg(all(feature = "tls", feature = "esp32s3"))]
pub(super) const STA_TX_BYTES: usize = 24 * 1_024;
#[cfg(all(feature = "tls", not(feature = "esp32s3")))]
pub(super) const STA_TX_BYTES: usize = 6 * 1_024;
#[cfg(not(feature = "tls"))]
pub(super) const STA_TX_BYTES: usize = 4 * 1_460;

/// One control frame: a masked 32 KiB file batch plus the frame header on the S3. The C6
/// has no speaker and only 184 KiB of DRAM, so it keeps a 2 KiB buffer for small JSON verbs.
#[cfg(feature = "esp32s3")]
pub(super) const CONTROL_RX_BYTES: usize = 33 * 1_024;
#[cfg(not(feature = "esp32s3"))]
pub(super) const CONTROL_RX_BYTES: usize = 2 * 1_024;
/// One video message: the headroom, the lane byte, the geometry and a whole browser JPEG.
/// The C6 has no camera and only 184 KiB of DRAM, so it keeps the control-sized buffers there.
#[cfg(feature = "esp32s3")]
use crate::web::ws::FRAME_HEADROOM;
#[cfg(feature = "esp32s3")]
use iot_core::drivers::media::{CAMERA_MAX_BYTES, REMOTE_JPEG_MAX};

#[cfg(feature = "esp32s3")]
pub(super) const VIDEO_RX_BYTES: usize = FRAME_HEADROOM + 5 + REMOTE_JPEG_MAX + 64;
#[cfg(feature = "esp32s3")]
const _: () = assert!(VIDEO_RX_BYTES >= FRAME_HEADROOM + 5 + REMOTE_JPEG_MAX);
#[cfg(not(feature = "esp32s3"))]
pub(super) const VIDEO_RX_BYTES: usize = CONTROL_RX_BYTES;
#[cfg(feature = "esp32s3")]
pub(super) const VIDEO_FRAME_BYTES: usize = 5 + CAMERA_MAX_BYTES;
#[cfg(not(feature = "esp32s3"))]
pub(super) const VIDEO_FRAME_BYTES: usize = 5;

/// One outgoing TLS fragment. Browsers coalesce several WebSocket messages into a single
/// record, so the inbound buffer holds a whole record; both are heap-backed, not `.bss`.
/// The C6 only serves small scene and control messages and has 184 KiB of DRAM: its outbound
/// fragments are 2 KiB and its inbound and plaintext record buffers 2 KiB + 256 B.
#[cfg(all(feature = "tls", feature = "esp32s3"))]
pub(super) const TLS_MAX_FRAGMENT: usize = 16 * 1024;
#[cfg(all(feature = "tls", not(feature = "esp32s3")))]
pub(super) const TLS_MAX_FRAGMENT: usize = 2 * 1024;
/// A browser TLS record stays under this buffer; a larger WS frame (the 32 KiB file batch)
/// spans several records and accumulates in the lane's receive buffer. rustls 0.23 has no
/// RFC 8449 `record_size_limit` and `max_fragment_size` bounds only what this side sends.
#[cfg(all(feature = "tls", feature = "esp32s3"))]
pub(super) const TLS_IN_BYTES: usize = 16 * 1024 + 256;
#[cfg(all(feature = "tls", not(feature = "esp32s3")))]
pub(super) const TLS_IN_BYTES: usize = 2 * 1024 + 256;
/// Decrypted but unread application data; `drain` fills it a whole record at a time.
#[cfg(all(feature = "tls", feature = "esp32s3"))]
pub(super) const TLS_PLAIN_BYTES: usize = 16 * 1024 + 256;
#[cfg(all(feature = "tls", not(feature = "esp32s3")))]
pub(super) const TLS_PLAIN_BYTES: usize = 2 * 1024 + 256;
#[cfg(feature = "tls")]
const _: () = assert!(TLS_IN_BYTES >= TLS_PLAIN_BYTES && TLS_PLAIN_BYTES >= TLS_MAX_FRAGMENT);
