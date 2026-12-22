//! What the integrated chip reports about itself at the last low-rate sample.

use iot_core::diagnostics::ChipDiagnostics;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiagnosticsState {
    pub chip: ChipDiagnostics,
    /// Coordinator busy share over the last full window, in whole percent.
    pub cpu_load: Option<u8>,
}
