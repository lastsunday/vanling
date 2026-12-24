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

/// Station listeners and whether port 80 only redirects to HTTPS.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WebConfig {
    pub http: bool,
    pub https: bool,
    pub redirect: bool,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl WebConfig {
    pub const DEFAULT: Self = Self {
        http: true,
        https: true,
        redirect: true,
    };
    pub const HTTP_ONLY: Self = Self {
        http: true,
        https: false,
        redirect: false,
    };

    /// Turns TLS off into HTTP-only rather than rejecting the change; redirect needs both.
    pub const fn with_https(self, https: bool) -> Self {
        let http = if https { self.http } else { true };
        Self {
            http,
            https,
            redirect: self.redirect && http && https,
        }
    }

    /// Redirect is only kept while both listeners are on.
    pub const fn with_redirect(self, redirect: bool) -> Self {
        Self {
            redirect: redirect && self.http && self.https,
            ..self
        }
    }

    const HTTP_BIT: u8 = 1 << 0;
    const HTTPS_BIT: u8 = 1 << 1;
    const REDIRECT_BIT: u8 = 1 << 2;

    /// Rejects both listeners off; redirect needs both listeners.
    pub const fn resolve(http: bool, https: bool, redirect: bool) -> Option<Self> {
        if !http && !https {
            return None;
        }
        Some(Self {
            http,
            https,
            redirect: redirect && http && https,
        })
    }

    pub const fn bits(self) -> u8 {
        let http = if self.http { Self::HTTP_BIT } else { 0 };
        let https = if self.https { Self::HTTPS_BIT } else { 0 };
        let redirect = if self.redirect { Self::REDIRECT_BIT } else { 0 };
        http | https | redirect
    }

    pub const fn from_bits(bits: u8) -> Option<Self> {
        let known = Self::HTTP_BIT | Self::HTTPS_BIT | Self::REDIRECT_BIT;
        if bits & !known != 0 {
            return None;
        }
        let http = bits & Self::HTTP_BIT != 0;
        let https = bits & Self::HTTPS_BIT != 0;
        let redirect = bits & Self::REDIRECT_BIT != 0;
        match Self::resolve(http, https, redirect) {
            Some(config) if config.bits() == bits => Some(config),
            _ => None,
        }
    }
}
