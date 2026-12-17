//! The HTTP slab both hosts share: a request read off a socket, the response vocabulary, the
//! bytes a page is made of, and the small JSON layer the API needs.

/// The port both serve loops listen on: the product's page and safe mode's one.
pub const HTTP_PORT: u16 = 80;
/// The station's page: TLS only, one port for the bundle and the WebSocket.
pub const HTTPS_PORT: u16 = 443;

pub mod asset;
pub mod cert;
pub mod http;
pub mod json;
pub mod key;
pub mod mdns;
pub mod session;
pub mod wire;

pub use asset::{Asset, Bundle};
pub use http::{Body, Cache, Method, ParseError, Request, Response, Status};
pub use key::DeviceKey;
