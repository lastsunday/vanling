//! The URL the HTTP page starts from: `IOT_HTTP_URL`, kept plain because the client speaks no
//! TLS this generation. Its page owns the value, so the boot record does not carry it.

/// The URL a test starts from, or `None` when the build is malformed or unnamed.
pub fn http_url() -> Option<&'static str> {
    let url = http_url_from_env(option_env!("IOT_HTTP_URL"));
    if option_env!("IOT_HTTP_URL").is_some() && url.is_none() {
        log::warn!("[IOT] IOT_HTTP_URL is not a plain http:// URL; requests report a bad URL");
    }
    url
}

const fn http_url_from_env(url: Option<&str>) -> Option<&str> {
    match url {
        Some(url) => plain_http(url),
        None => None,
    }
}

const fn plain_http(url: &str) -> Option<&str> {
    let url = url.trim_ascii();
    let bytes = url.as_bytes();
    let scheme = b"http://";
    if bytes.len() <= scheme.len() {
        return None;
    }
    let mut index = 0;
    while index < scheme.len() {
        if !bytes[index].eq_ignore_ascii_case(&scheme[index]) {
            return None;
        }
        index += 1;
    }
    Some(url)
}

#[cfg(test)]
mod tests {
    use super::{http_url_from_env, plain_http};

    #[test]
    fn an_unnamed_build_starts_with_an_empty_field() {
        assert_eq!(http_url_from_env(None), None);
    }

    #[test]
    fn only_a_plain_http_url_survives() {
        assert_eq!(
            http_url_from_env(Some(" http://example.test/x ")),
            Some("http://example.test/x"),
            "stray whitespace is not part of the URL"
        );
        assert_eq!(
            http_url_from_env(Some("HTTP://example.test/")),
            Some("HTTP://example.test/"),
            "the scheme is matched without case"
        );
        for name in ["https://example.test/", "example.test/", "http://", "  "] {
            assert_eq!(http_url_from_env(Some(name)), None, "{name:?}");
        }
    }

    #[test]
    fn a_scheme_alone_is_not_a_url() {
        assert_eq!(plain_http("http://"), None);
        assert_eq!(plain_http("http://a"), Some("http://a"));
    }
}
