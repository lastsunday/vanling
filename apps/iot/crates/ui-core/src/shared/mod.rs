//! Cross-page truth and vocabulary, one bucket per change reason: `model` records, `route`
//! destinations, `intent` messages, `i18n` words, `ui` widgets, `page` layout, `surface`
//! painting, `snapshot` views. A page's own state stays in the page; this is the graph's leaf.

pub mod i18n;
pub mod intent;
pub mod model;
#[cfg(feature = "projection")]
pub mod page;
#[cfg(feature = "projection")]
pub mod pages;
pub mod route;
pub mod service;
pub mod snapshot;
#[cfg(feature = "projection")]
pub mod surface;
pub mod ui;
