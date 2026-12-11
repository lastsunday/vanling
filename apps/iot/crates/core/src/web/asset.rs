//! The SPA's bytes: one table per file, and the one place that decides which copy a client
//! gets.

use super::http::{Cache, Response, Status};

/// One file the page loads, in the encodings this build carries.
pub struct Asset {
    /// The path the page asks for, without a query string.
    pub path: &'static str,
    pub content_type: &'static str,
    /// The bytes as written, or `None` when this build carries only the compressed copy.
    pub raw: Option<&'static [u8]>,
    pub gzip: Option<&'static [u8]>,
}

impl Asset {
    pub const fn new(
        path: &'static str,
        content_type: &'static str,
        raw: Option<&'static [u8]>,
        gzip: Option<&'static [u8]>,
    ) -> Self {
        Self {
            path,
            content_type,
            raw,
            gzip,
        }
    }
}

/// The entry document plus every file it names.
pub struct Bundle {
    pub index: Asset,
    pub files: &'static [Asset],
}

impl Bundle {
    /// The file a request path names, with `/index.html` folded into `/`.
    pub fn file(&self, path: &str) -> Option<&Asset> {
        let path = if path == "/index.html" { "/" } else { path };
        if path == "/" {
            return Some(&self.index);
        }
        self.files.iter().find(|asset| asset.path == path)
    }
}

/// The answer for `asset`, in the encoding the client takes, or the refusal it earns.
pub fn respond(asset: &Asset, gzip_ok: bool) -> Response<'static> {
    let (body, encoding) = match (asset.gzip, asset.raw) {
        (Some(gzip), Some(_)) if gzip_ok => (gzip, Some("gzip")),
        (Some(gzip), None) if gzip_ok => (gzip, Some("gzip")),
        (Some(_), None) => return not_acceptable(),
        (Some(_), Some(raw)) => (raw, None),
        (None, Some(raw)) => (raw, None),
        (None, None) => return not_found(),
    };
    let mut response = Response::asset_bytes(asset.content_type, body);
    response.content_encoding = encoding;
    response.vary_encoding = asset.gzip.is_some();
    // Vite puts a content hash in every name under `/assets/`, so a cached copy can never
    // outlive the firmware that produced it. The entry document keeps `no-store`.
    if asset.path.starts_with("/assets/") {
        response.cache = Cache::Immutable;
    }
    response
}

pub fn not_found() -> Response<'static> {
    Response::plain(Status::NotFound, "not found")
}

pub fn not_acceptable() -> Response<'static> {
    Response::plain(
        Status::NotAcceptable,
        "this build carries only gzip; send Accept-Encoding: gzip",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &[u8] = b"plain";
    const GZIP: &[u8] = b"zip";
    const FILES: [Asset; 1] = [Asset::new(
        "/assets/app.js",
        "text/javascript",
        Some(RAW),
        Some(GZIP),
    )];
    const BUNDLE: Bundle = Bundle {
        index: Asset::new("/", "text/html", Some(RAW), Some(GZIP)),
        files: &FILES,
    };

    #[test]
    fn the_entry_is_the_root_and_index_html_is_the_same_file() {
        assert_eq!(BUNDLE.file("/").map(|asset| asset.path), Some("/"));
        assert_eq!(
            BUNDLE.file("/index.html").map(|asset| asset.path),
            Some("/")
        );
        assert!(BUNDLE.file("/nope").is_none());
    }

    #[test]
    fn gzip_is_preferred_when_offered_and_raw_otherwise() {
        let zip = respond(&FILES[0], true);
        assert_eq!(zip.content_encoding, Some("gzip"));
        assert_eq!(zip.content_length, GZIP.len());
        assert!(zip.vary_encoding);

        let plain = respond(&FILES[0], false);
        assert_eq!(plain.content_encoding, None);
        assert_eq!(plain.content_length, RAW.len());
    }

    #[test]
    fn a_hashed_bundle_is_kept_and_the_entry_is_not() {
        assert_eq!(respond(&FILES[0], true).cache, Cache::Immutable);
        assert_eq!(respond(&BUNDLE.index, true).cache, Cache::NoStore);
    }

    #[test]
    fn a_gzip_only_build_refuses_a_client_that_takes_only_raw() {
        const ONLY: [Asset; 1] = [Asset::new(
            "/assets/app.js",
            "text/javascript",
            None,
            Some(GZIP),
        )];
        assert_eq!(respond(&ONLY[0], true).content_encoding, Some("gzip"));
        assert_eq!(respond(&ONLY[0], false).status, Status::NotAcceptable);
    }
}
