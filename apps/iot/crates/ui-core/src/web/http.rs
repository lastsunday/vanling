//! The slice of HTTP the device serves: one request read off a socket, one response written
//! back on it.

use super::wire::{Bounded, Sink, push_usize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Get,
    Post,
    Other,
}

/// The idle timeout recycles an abandoned connection; the cap only stops a client that never
/// stops asking from owning a socket.
pub const KEEP_ALIVE_REQUESTS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ParseError {
    Incomplete,
    Malformed,
}

/// Zero-copy: borrowed from the buffer it was read into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Request<'a> {
    pub method: Method,
    /// The path, without the query string and without any absolute-form prefix.
    pub path: &'a str,
    /// The raw query string after `?`, empty when the target carries none.
    pub query: &'a str,
    pub body: &'a [u8],
    /// `Connection: close` from the client, the one header that overrides keep-alive.
    pub close: bool,
    pub(crate) head: &'a str,
}

impl<'a> Request<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, ParseError> {
        let body_start = find_body_start(bytes).ok_or(ParseError::Incomplete)?;
        let head = core::str::from_utf8(&bytes[..body_start])
            .map_err(|_| ParseError::Malformed)?
            .trim_end_matches("\r\n");
        let mut lines = head.split("\r\n");

        let request_line = lines.next().ok_or(ParseError::Malformed)?;
        let (method, target) = parse_request_line(request_line)?;
        let (path, query) = path_of(target)?;

        let content_length = content_length(lines)?.unwrap_or(0);
        let len = body_start
            .checked_add(content_length)
            .ok_or(ParseError::Malformed)?;
        if bytes.len() < len {
            return Err(ParseError::Incomplete);
        }

        Ok(Self {
            method,
            path,
            query,
            body: &bytes[body_start..len],
            close: connection_close(head.split("\r\n")),
            head,
        })
    }

    /// First value of a query parameter, without percent-decoding.
    pub fn query(&self, name: &str) -> Option<&'a str> {
        self.query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (key == name).then_some(value)
        })
    }

    pub fn header(&self, name: &str) -> Option<&'a str> {
        self.head.split("\r\n").skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then_some(value.trim())
        })
    }

    /// False on the client's `close` and on the request that reaches the cap.
    pub fn keep_alive(&self, served: usize) -> bool {
        !self.close && served + 1 < KEEP_ALIVE_REQUESTS
    }

    /// `q=0` is not an offer.
    pub fn accepts_gzip(&self) -> bool {
        self.header("accept-encoding").is_some_and(|value| {
            value.split(',').any(|token| {
                let mut parts = token.trim().split(';');
                parts
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case("gzip"))
                    && !parts.any(|param| param.trim() == "q=0")
            })
        })
    }
}

fn find_body_start(bytes: &[u8]) -> Option<usize> {
    bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|start| start + 4)
}

fn parse_request_line(line: &str) -> Result<(Method, &str), ParseError> {
    let mut parts = line.split(' ');
    let method = match parts.next() {
        Some("GET") => Method::Get,
        Some("POST") => Method::Post,
        Some(_) => Method::Other,
        None => return Err(ParseError::Malformed),
    };
    let target = parts.next().ok_or(ParseError::Malformed)?;
    match parts.next() {
        Some(version) if version.starts_with("HTTP/") => {}
        _ => return Err(ParseError::Malformed),
    }
    Ok((method, target))
}

fn path_of(target: &str) -> Result<(&str, &str), ParseError> {
    let path_and_query = match target.split_once("://") {
        Some((_, after_scheme)) => match after_scheme.find('/') {
            Some(slash) => &after_scheme[slash..],
            None => "/",
        },
        None => target,
    };
    if !path_and_query.starts_with('/') {
        return Err(ParseError::Malformed);
    }
    Ok(match path_and_query.split_once('?') {
        Some((path, query)) => (path, query),
        None => (path_and_query, ""),
    })
}

fn content_length<'a>(lines: impl Iterator<Item = &'a str>) -> Result<Option<usize>, ParseError> {
    for line in lines {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.eq_ignore_ascii_case("content-length") {
            return value
                .trim()
                .parse::<usize>()
                .map(Some)
                .map_err(|_| ParseError::Malformed);
        }
    }
    Ok(None)
}

fn connection_close<'a>(lines: impl Iterator<Item = &'a str>) -> bool {
    for line in lines {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.eq_ignore_ascii_case("connection") {
            return value
                .split(',')
                .any(|token| token.trim().eq_ignore_ascii_case("close"));
        }
    }
    false
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Ok,
    Accepted,
    NoContent,
    Redirect,
    MovedPermanently,
    BadRequest,
    Unauthorized,
    Forbidden,
    NotFound,
    NotAcceptable,
    ServiceUnavailable,
}

impl Status {
    fn line(self) -> &'static str {
        match self {
            Self::Ok => "200 OK",
            Self::Accepted => "202 Accepted",
            Self::NoContent => "204 No Content",
            Self::Redirect => "302 Found",
            Self::MovedPermanently => "301 Moved Permanently",
            Self::BadRequest => "400 Bad Request",
            Self::Unauthorized => "401 Unauthorized",
            Self::Forbidden => "403 Forbidden",
            Self::NotFound => "404 Not Found",
            Self::NotAcceptable => "406 Not Acceptable",
            Self::ServiceUnavailable => "503 Service Unavailable",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cache {
    NoStore,
    /// A file whose name carries a content hash: the same name cannot mean different bytes.
    Immutable,
}

impl Cache {
    fn line(self) -> &'static str {
        match self {
            Self::NoStore => "no-store",
            Self::Immutable => "public, max-age=31536000, immutable",
        }
    }
}

#[derive(Debug)]
pub enum Body<'a> {
    Empty,
    Static(&'static [u8]),
    Bytes(&'a [u8]),
}

impl Body<'_> {
    pub(crate) fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Empty => &[],
            Self::Static(bytes) => bytes,
            Self::Bytes(bytes) => bytes,
        }
    }
}

#[derive(Debug)]
pub struct Response<'a> {
    pub status: Status,
    pub location: Option<&'a str>,
    pub content_type: &'static str,
    pub content_length: usize,
    /// `None` keeps the header off, so an unrelated answer cannot pass for a scan snapshot.
    pub generation: Option<u32>,
    pub cache: Cache,
    /// `gzip` when the bytes behind the head are compressed.
    pub content_encoding: Option<&'static str>,
    pub vary_encoding: bool,
    pub body: Body<'a>,
}

impl<'a> Response<'a> {
    pub fn new(status: Status, content_type: &'static str, body: Body<'a>) -> Self {
        Self {
            status,
            location: None,
            content_type,
            content_length: body.as_bytes().len(),
            generation: None,
            cache: Cache::NoStore,
            content_encoding: None,
            vary_encoding: false,
            body,
        }
    }

    pub fn html(body: &'static str) -> Self {
        Self::new(
            Status::Ok,
            "text/html; charset=utf-8",
            Body::Static(body.as_bytes()),
        )
    }

    /// Outside `/assets/` a name carries no content hash, so a cached copy would outlive the
    /// firmware; `asset::respond` relaxes this for the hashed bundles.
    pub fn asset(content_type: &'static str, body: &'static str) -> Self {
        Self::asset_bytes(content_type, body.as_bytes())
    }

    pub fn asset_bytes(content_type: &'static str, body: &'static [u8]) -> Self {
        Self::new(Status::Ok, content_type, Body::Static(body))
    }

    /// A body built at request time; it lives as long as the caller's copy.
    pub fn bytes(content_type: &'static str, body: &'a [u8]) -> Self {
        Self::new(Status::Ok, content_type, Body::Bytes(body))
    }

    pub fn no_content() -> Self {
        Self::new(Status::NoContent, "text/plain; charset=utf-8", Body::Empty)
    }

    /// Taken; the work runs after this answer.
    pub fn accepted() -> Self {
        Self::new(Status::Accepted, "text/plain; charset=utf-8", Body::Empty)
    }

    /// No survey yet: an empty list would read as an empty room.
    pub fn unavailable() -> Self {
        Self::new(
            Status::ServiceUnavailable,
            "text/plain; charset=utf-8",
            Body::Static(b"no survey yet"),
        )
    }

    pub fn plain(status: Status, body: &'static str) -> Self {
        Self::new(
            status,
            "text/plain; charset=utf-8",
            Body::Static(body.as_bytes()),
        )
    }

    pub fn json(body: &'a [u8]) -> Self {
        Self::new(Status::Ok, "application/json", Body::Bytes(body))
    }

    /// Head only; the caller writes `length` bytes of rows after it.
    pub fn json_list(length: usize) -> Self {
        Self {
            status: Status::Ok,
            location: None,
            content_type: "application/json",
            content_length: length,
            generation: None,
            cache: Cache::NoStore,
            content_encoding: None,
            vary_encoding: false,
            body: Body::Empty,
        }
    }

    pub fn text(status: Status, body: &'static str) -> Self {
        Self::new(
            status,
            "text/plain; charset=utf-8",
            Body::Static(body.as_bytes()),
        )
    }

    /// iOS raises its captive sheet only for a redirect that carries content.
    pub fn redirect(location: &'static str) -> Self {
        Self {
            location: Some(location),
            ..Self::new(
                Status::Redirect,
                "text/plain; charset=utf-8",
                Body::Static(b"Redirect to the captive portal"),
            )
        }
    }

    pub fn write_head(&self, out: &mut [u8], close: bool) -> Option<usize> {
        let mut sink = Bounded::new(out);
        self.head(&mut sink, close).then(|| sink.written())
    }

    pub fn body(&self) -> &[u8] {
        self.body.as_bytes()
    }

    fn head(&self, sink: &mut impl Sink, close: bool) -> bool {
        sink.write(b"HTTP/1.1 ")
            && sink.write(self.status.line().as_bytes())
            && sink.write(b"\r\nContent-Type: ")
            && sink.write(self.content_type.as_bytes())
            && sink.write(b"\r\nContent-Length: ")
            && push_usize(sink, self.content_length)
            && self.location.is_none_or(|location| {
                sink.write(b"\r\nLocation: ") && sink.write(location.as_bytes())
            })
            && self.generation.is_none_or(|generation| {
                sink.write(b"\r\nX-Scan-Generation: ") && push_usize(sink, generation as usize)
            })
            && self.content_encoding.is_none_or(|encoding| {
                sink.write(b"\r\nContent-Encoding: ") && sink.write(encoding.as_bytes())
            })
            && (!self.vary_encoding || sink.write(b"\r\nVary: Accept-Encoding"))
            && (self.status != Status::ServiceUnavailable || sink.write(b"\r\nRetry-After: 1"))
            && sink.write(b"\r\nCache-Control: ")
            && sink.write(self.cache.line().as_bytes())
            && sink.write(if close {
                b"\r\nConnection: close\r\n\r\n"
            } else {
                b"\r\nConnection: keep-alive\r\n\r\n"
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provision::{BASE_URL, PIECE_BYTES};
    use alloc::vec::Vec;

    fn composed(response: &Response<'_>) -> Vec<u8> {
        let mut head = [0u8; PIECE_BYTES];
        let len = response
            .write_head(&mut head, false)
            .expect("a head that fits");
        let mut out = head[..len].to_vec();
        out.extend_from_slice(response.body());
        out
    }

    #[test]
    fn a_query_is_dropped_from_the_path() {
        let bytes = b"GET /scan?all=1 HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n";
        let request = Request::parse(bytes).expect("a whole request");
        assert_eq!(request.method, Method::Get);
        assert_eq!(request.path, "/scan");
        assert_eq!(request.body, b"");
    }

    #[test]
    fn the_query_string_survives_beside_the_path() {
        let request =
            Request::parse(b"GET /scan?mode=1&zoom=2 HTTP/1.1\r\n\r\n").expect("a request");
        assert_eq!(request.path, "/scan");
        assert_eq!(request.query, "mode=1&zoom=2");
        assert_eq!(request.query("mode"), Some("1"));
        assert_eq!(request.query("zoom"), Some("2"));
        assert_eq!(request.query("missing"), None);
    }

    #[test]
    fn a_truncated_request_asks_for_more_rather_than_failing() {
        assert_eq!(
            Request::parse(b"GET / HTTP/1.0\r\nHost: x\r\n"),
            Err(ParseError::Incomplete)
        );
    }

    #[test]
    fn a_body_is_read_exactly_as_long_as_it_says() {
        let bytes = b"POST /submit HTTP/1.1\r\nContent-Length: 10\r\n\r\nssid=home&";
        let request = Request::parse(bytes).expect("headers and body");
        assert_eq!(request.method, Method::Post);
        assert_eq!(request.body, b"ssid=home&");
    }

    #[test]
    fn a_body_that_has_not_all_arrived_asks_for_more() {
        let bytes = b"POST /submit HTTP/1.1\r\nContent-Length: 40\r\n\r\nssid=home";
        assert_eq!(Request::parse(bytes), Err(ParseError::Incomplete));
    }

    #[test]
    fn the_absolute_form_a_captive_probe_uses_routes_like_the_origin_form() {
        let bytes = b"GET http://connectivity.example/generate_204 HTTP/1.1\r\n\r\n";
        let request = Request::parse(bytes).expect("absolute form");
        assert_eq!(request.path, "/generate_204");
    }

    #[test]
    fn a_connection_is_kept_only_under_the_request_cap() {
        let open = Request::parse(b"GET / HTTP/1.1\r\n\r\n").expect("a request");
        assert!(open.keep_alive(0));
        assert!(open.keep_alive(KEEP_ALIVE_REQUESTS - 2));
        assert!(!open.keep_alive(KEEP_ALIVE_REQUESTS - 1));

        let closing =
            Request::parse(b"GET / HTTP/1.1\r\nConnection: close\r\n\r\n").expect("a request");
        assert!(!closing.keep_alive(0));
    }

    #[test]
    fn a_line_that_is_not_a_request_line_is_malformed() {
        assert_eq!(
            Request::parse(b"nonsense\r\n\r\n"),
            Err(ParseError::Malformed)
        );
        assert_eq!(
            Request::parse(b"GET / NONSENSE\r\n\r\n"),
            Err(ParseError::Malformed)
        );
    }

    #[test]
    fn a_header_that_names_a_length_that_is_not_a_number_is_malformed() {
        let bytes = b"POST /submit HTTP/1.1\r\nContent-Length: lots\r\n\r\n";
        assert_eq!(Request::parse(bytes), Err(ParseError::Malformed));
    }

    #[test]
    fn the_header_name_is_matched_whatever_case_it_arrived_in() {
        let bytes = b"POST /submit HTTP/1.0\r\ncontent-length: 5\r\n\r\nhello";
        let request = Request::parse(bytes).expect("lowercase header");
        assert_eq!(request.body, b"hello");
    }

    #[test]
    fn an_encoded_response_carries_the_length_a_client_has_to_trust() {
        let response = Response::html("<html>hi</html>");
        let written = composed(&response);
        let text = core::str::from_utf8(&written).expect("ascii");
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text}");
        assert!(text.contains("Content-Length: 15\r\n"), "{text}");
        assert!(text.ends_with("\r\n\r\n<html>hi</html>"), "{text}");
    }

    #[test]
    fn a_redirect_carries_the_location_and_a_body() {
        let response = Response::redirect(BASE_URL);
        let written = composed(&response);
        let text = core::str::from_utf8(&written).expect("ascii");
        assert!(text.starts_with("HTTP/1.1 302 Found\r\n"), "{text}");
        assert!(
            text.contains("\r\nLocation: http://192.168.4.1/\r\n"),
            "{text}"
        );
        assert!(text.contains("\r\nContent-Length: 30\r\n"), "{text}");
        assert!(
            text.ends_with("\r\n\r\nRedirect to the captive portal"),
            "{text}"
        );
    }

    #[test]
    fn a_head_says_how_long_the_answer_may_be_kept() {
        let fresh = composed(&Response::html("<html></html>"));
        let fresh = core::str::from_utf8(&fresh).expect("ascii");
        assert!(fresh.contains("Cache-Control: no-store\r\n"), "{fresh}");

        let icon = composed(&Response::asset("image/svg+xml", "<svg/>"));
        let icon = core::str::from_utf8(&icon).expect("ascii");
        assert!(icon.contains("Cache-Control: no-store\r\n"), "{icon}");

        let mut kept = Response::asset("text/javascript", "let a = 1;");
        kept.cache = Cache::Immutable;
        let kept = composed(&kept);
        let kept = core::str::from_utf8(&kept).expect("ascii");
        assert!(
            kept.contains("Cache-Control: public, max-age=31536000, immutable\r\n"),
            "{kept}"
        );
    }

    #[test]
    fn a_head_with_nothing_behind_it_says_so_and_keeps_the_connection() {
        let response = Response::no_content();
        let written = composed(&response);
        let text = core::str::from_utf8(&written).expect("ascii");
        assert!(text.starts_with("HTTP/1.1 204 No Content\r\n"), "{text}");
        assert!(text.contains("\r\nContent-Length: 0\r\n"), "{text}");
        assert!(text.ends_with("Connection: keep-alive\r\n\r\n"), "{text}");
    }

    #[test]
    fn the_head_says_whether_the_connection_outlives_the_answer() {
        let mut keep = [0u8; PIECE_BYTES];
        let len = Response::no_content()
            .write_head(&mut keep, false)
            .expect("a head that fits");
        let keep = core::str::from_utf8(&keep[..len]).expect("ascii");
        assert!(keep.ends_with("Connection: keep-alive\r\n\r\n"), "{keep}");

        let mut close = [0u8; PIECE_BYTES];
        let len = Response::no_content()
            .write_head(&mut close, true)
            .expect("a head that fits");
        let close = core::str::from_utf8(&close[..len]).expect("ascii");
        assert!(close.ends_with("Connection: close\r\n\r\n"), "{close}");
    }

    #[test]
    fn a_request_names_whether_it_wants_the_connection_back() {
        let open = b"GET / HTTP/1.1\r\nHost: 192.168.4.1\r\n\r\n";
        assert!(!Request::parse(open).expect("a whole request").close);

        let staying = b"GET / HTTP/1.1\r\nConnection: keep-alive\r\n\r\n";
        assert!(!Request::parse(staying).expect("a whole request").close);

        let leaving = b"GET / HTTP/1.1\r\nConnection: close\r\n\r\n";
        assert!(Request::parse(leaving).expect("a whole request").close);

        let both = b"GET / HTTP/1.1\r\nconnection: Keep-Alive, CLOSE\r\n\r\n";
        assert!(Request::parse(both).expect("a whole request").close);
    }

    #[test]
    fn every_head_the_device_writes_fits_the_buffer_it_writes_one_into() {
        let heads = [
            Response::html("<html></html>"),
            Response::text(Status::Ok, "no"),
            Response::text(Status::BadRequest, "no"),
            Response::redirect(BASE_URL),
            Response::no_content(),
            Response::accepted(),
            Response::unavailable(),
            Response::asset("image/svg+xml", "<svg/>"),
            Response::json_list(usize::MAX),
        ];
        for response in heads {
            let mut out = [0u8; PIECE_BYTES];
            assert!(
                response.write_head(&mut out, false).is_some(),
                "{response:?} does not fit {PIECE_BYTES} B"
            );
        }
    }

    #[test]
    fn a_scan_answer_names_the_round_it_carries() {
        let mut response = Response::json_list(2);
        response.generation = Some(9);
        let written = composed(&response);
        let text = core::str::from_utf8(&written).expect("ascii");
        assert!(text.contains("\r\nX-Scan-Generation: 9\r\n"), "{text}");

        let written = composed(&Response::json_list(2));
        let text = core::str::from_utf8(&written).expect("ascii");
        assert!(
            !text.contains("X-Scan-Generation"),
            "an answer with no round must not name one: {text}"
        );
    }

    #[test]
    fn a_survey_that_has_not_finished_asks_to_be_asked_again() {
        let written = composed(&Response::unavailable());
        let text = core::str::from_utf8(&written).expect("ascii");
        assert!(
            text.starts_with("HTTP/1.1 503 Service Unavailable\r\n"),
            "{text}"
        );
        assert!(text.contains("\r\nRetry-After: 1\r\n"), "{text}");
        assert!(
            !text.contains("X-Scan-Generation"),
            "nothing has been scanned, so there is no round to name: {text}"
        );
    }

    #[test]
    fn a_rescan_is_answered_before_the_round_it_asked_for() {
        let written = composed(&Response::accepted());
        let text = core::str::from_utf8(&written).expect("ascii");
        assert!(text.starts_with("HTTP/1.1 202 Accepted\r\n"), "{text}");
        assert!(text.contains("\r\nContent-Length: 0\r\n"), "{text}");
    }

    #[test]
    fn a_head_that_does_not_fit_is_refused_rather_than_truncated() {
        let mut out = [0u8; 8];
        assert_eq!(
            Response::redirect(BASE_URL).write_head(&mut out, false),
            None
        );
    }
}
