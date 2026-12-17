use super::{HeapError, Window};

use crate::chips::esp32s3::{self, PsramWindow};

pub(crate) fn try_window() -> Result<(Window, &'static str), HeapError> {
    match esp32s3::psram_window() {
        PsramWindow::Ready(window) => Ok((window, "PSRAM")),
        PsramWindow::Unusable => {
            log::error!("[HEAP] PSRAM mapped and did not read back");
            Err(HeapError::Unavailable { source: "PSRAM" })
        }
        PsramWindow::Absent => {
            log::error!("[HEAP] this module has no PSRAM to map");
            Err(HeapError::Unavailable { source: "PSRAM" })
        }
    }
}
