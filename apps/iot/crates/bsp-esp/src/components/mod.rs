/// The clock row both codecs are programmed from, and the rate the DMA fills its ring at.
pub mod audio_clock;
#[cfg(feature = "backlight")]
pub mod backlight;
#[cfg(feature = "bmp180")]
pub mod bmp180;
#[cfg(feature = "button")]
pub mod button;
/// The saved networks, in the partition this board's table gives them.
#[cfg(feature = "wifi")]
pub mod credentials;
#[cfg(feature = "dht12")]
pub mod dht12;
#[cfg(feature = "ds3231")]
pub mod ds3231;
#[cfg(feature = "es7210")]
pub mod es7210;
#[cfg(feature = "es8311")]
pub mod es8311;
/// The shared flash handle and its data partitions.
#[cfg(feature = "wifi")]
pub mod flash;
#[cfg(feature = "ft6336")]
pub mod ft6336;
#[cfg(feature = "gc2145")]
pub mod gc2145;
#[cfg(test)]
pub mod mock_i2c;
#[cfg(feature = "pca9557")]
pub mod pca9557;
#[cfg(feature = "pcf8591")]
pub mod pcf8591;
#[cfg(feature = "qmi8658")]
pub mod qmi8658;
/// The saved microphone recordings, in the partition this board's table gives them.
#[cfg(feature = "wifi")]
pub mod recordings;
/// Only the two codecs' register sequences need it, and each of those features already
/// pulls in `embedded-hal`, so gating on either keeps the module compiling standalone per
/// feature.
#[cfg(any(feature = "es7210", feature = "es8311"))]
pub mod register_seq;
/// The S3's TF slot: SDMMC 1-bit card over exFAT/FAT32, behind the storage traits.
#[cfg(all(feature = "sdcard", target_os = "none"))]
pub mod sdcard;
/// The filesystem adapter is host-testable without the SDMMC hardware path.
#[cfg(all(feature = "sdcard", test))]
#[path = "sdcard/fs.rs"]
mod sdcard_fs;
#[cfg(feature = "st7789")]
pub mod st7789;
#[cfg(feature = "wifi")]
pub mod wifi;
#[cfg(feature = "ws2812")]
pub mod ws2812;
