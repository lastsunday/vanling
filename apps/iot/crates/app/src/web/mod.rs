//! The device's own web: the routes the SPA uses, and the vocabulary the serve loops need to
//! answer them.

pub mod route;
#[cfg(any(feature = "wifi", test))]
pub(crate) mod ws;
