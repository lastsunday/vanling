//! The HTTP slab both hosts share: a request read off a socket, the response vocabulary, the
//! bytes a page is made of, and the small JSON layer the API needs.

/// The port both serve loops listen on: the product's page and safe mode's one.
pub const HTTP_PORT: u16 = 80;

pub mod asset;
pub mod http;
pub mod json;
pub mod key;
pub mod wire;

pub use asset::{Asset, Bundle};
pub use http::{Body, Cache, Method, ParseError, Request, Response, Status};
pub use key::DeviceKey;
