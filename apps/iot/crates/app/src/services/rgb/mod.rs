// The RGB service and its shared page declaration.
#[cfg(feature = "page-model")]
pub use iot_ui_core::shared::pages::rgb::page::RgbPage;
#[cfg(all(test, feature = "localpage"))]
mod tests;
