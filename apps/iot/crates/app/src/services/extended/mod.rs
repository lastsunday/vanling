//! Re-exports the shared page layer for this page; business logic lives in the app.
pub use iot_ui_core::shared::pages::extended::*;
#[cfg(all(test, feature = "localpage"))]
mod tests;
