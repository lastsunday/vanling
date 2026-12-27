//! One HTTP request and the bounded answer: the vocabulary a caller keeps, independent of the
//! transport that carries it.

use alloc::string::String;
use alloc::vec::Vec;
use core::future::Future;

/// The methods this client speaks; `as_str` is the token a request line carries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
}

impl Method {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
        }
    }
}

/// The longest URL the page types and the worker carries.
pub const URL_BYTES: usize = 64;

/// A plain `http://` URL in a fixed buffer, so the page's field and the worker's command can
/// share one copy without an allocation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Url {
    pub(crate) bytes: [u8; URL_BYTES],
    pub(crate) len: u8,
}

impl Default for Url {
    fn default() -> Self {
        Self::empty()
    }
}

impl Url {
    pub const fn empty() -> Self {
        Self {
            bytes: [0; URL_BYTES],
            len: 0,
        }
    }

    /// A trimmed `http://` URL that fits [`URL_BYTES`].
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim_ascii();
        let bytes = text.as_bytes();
        if bytes.len() > URL_BYTES || !is_plain_http(bytes) {
            return None;
        }
        let mut url = Self::empty();
        url.bytes[..bytes.len()].copy_from_slice(bytes);
        url.len = bytes.len() as u8;
        Some(url)
    }

    /// `http://a.b.c.d/`, the shape a gateway candidate has.
    pub fn from_ipv4(octets: [u8; 4]) -> Self {
        const SCHEME: &[u8] = b"http://";
        let mut url = Self::empty();
        url.bytes[..SCHEME.len()].copy_from_slice(SCHEME);
        let mut n = SCHEME.len();
        for (index, octet) in octets.into_iter().enumerate() {
            if index > 0 {
                url.bytes[n] = b'.';
                n += 1;
            }
            if octet >= 100 {
                url.bytes[n] = b'0' + octet / 100;
                n += 1;
            }
            if octet >= 10 {
                url.bytes[n] = b'0' + (octet / 10) % 10;
                n += 1;
            }
            url.bytes[n] = b'0' + octet % 10;
            n += 1;
        }
        url.bytes[n] = b'/';
        url.len = (n + 1) as u8;
        url
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl core::fmt::Debug for Url {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `http://` and at least one more byte: a scheme alone has no host to connect to.
fn is_plain_http(bytes: &[u8]) -> bool {
    let scheme = b"http://";
    if bytes.len() <= scheme.len() {
        return false;
    }
    scheme
        .iter()
        .zip(bytes)
        .all(|(left, right)| left.eq_ignore_ascii_case(right))
}

/// One request, owned so it can cross a worker's inbox.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }
}

/// A status code with the classes a caller asks about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Status(pub u16);

impl Status {
    pub const fn is_informational(self) -> bool {
        self.0 >= 100 && self.0 < 200
    }

    pub const fn is_successful(self) -> bool {
        self.0 >= 200 && self.0 < 300
    }

    pub const fn is_redirection(self) -> bool {
        self.0 >= 300 && self.0 < 400
    }

    pub const fn is_client_error(self) -> bool {
        self.0 >= 400 && self.0 < 500
    }

    pub const fn is_server_error(self) -> bool {
        self.0 >= 500 && self.0 < 600
    }
}

/// The status, and the body written into the caller's own buffer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Response<'a> {
    pub status: Status,
    pub body: &'a [u8],
}

/// Why a request did not produce a response.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HttpError {
    /// The link has no address yet, so nothing was sent.
    NoLink,
    BadUrl,
    Dns,
    Connect,
    Io,
    /// The answer did not fit the buffer the caller supplied.
    TooSmall,
    Timeout,
    Tls,
    /// The caller stopped the request before it ended.
    Cancelled,
}

/// One transport. The response body borrows the buffer passed in, and the transport must bound
/// its own wait: this layer has no clock.
pub trait Client {
    fn execute<'a>(
        &'a mut self,
        request: &'a Request,
        body: &'a mut [u8],
    ) -> impl Future<Output = Result<Response<'a>, HttpError>> + 'a;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_method_has_its_wire_token() {
        for (method, token) in [
            (Method::Get, "GET"),
            (Method::Post, "POST"),
            (Method::Put, "PUT"),
            (Method::Patch, "PATCH"),
            (Method::Delete, "DELETE"),
            (Method::Head, "HEAD"),
        ] {
            assert_eq!(method.as_str(), token);
        }
    }

    #[test]
    fn a_status_belongs_to_exactly_one_class_at_its_edges() {
        for status in [99, 100, 199, 200, 299, 300, 399, 400, 499, 500, 599, 600] {
            let status = Status(status);
            let classes = [
                status.is_informational(),
                status.is_successful(),
                status.is_redirection(),
                status.is_client_error(),
                status.is_server_error(),
            ];
            assert_eq!(
                classes.iter().filter(|class| **class).count(),
                usize::from((100..600).contains(&status.0)),
                "{status:?}"
            );
        }
    }

    #[test]
    fn a_plain_http_url_survives_trimming_and_case() {
        let url = Url::parse("  HTTP://example.com/x ").expect("a plain URL");
        assert_eq!(url.as_str(), "HTTP://example.com/x");
        assert_eq!(Url::parse(""), None);
        assert_eq!(Url::parse("https://example.com/"), None);
        assert_eq!(Url::parse("http://"), None, "a scheme alone has no host");
        assert_eq!(Url::parse(&"x".repeat(URL_BYTES + 1)), None);
    }

    #[test]
    fn a_gateway_becomes_a_dotted_http_url() {
        assert_eq!(
            Url::from_ipv4([192, 168, 1, 1]).as_str(),
            "http://192.168.1.1/"
        );
        assert_eq!(
            Url::from_ipv4([10, 0, 0, 254]).as_str(),
            "http://10.0.0.254/"
        );
        assert_eq!(
            Url::from_ipv4([255, 255, 255, 255]).as_str(),
            "http://255.255.255.255/"
        );
    }

    #[test]
    fn a_get_carries_no_body_and_a_post_keeps_what_it_was_given() {
        let get = Request::get("http://example.com/");
        assert_eq!(get.method, Method::Get);
        assert!(get.body.is_empty() && get.headers.is_empty());

        let post = Request::new(Method::Post, "http://example.com/")
            .header("Content-Type", "text/plain")
            .body(*b"ping");
        assert_eq!(post.method, Method::Post);
        assert_eq!(post.headers, [("Content-Type".into(), "text/plain".into())]);
        assert_eq!(post.body, b"ping");
    }
}
