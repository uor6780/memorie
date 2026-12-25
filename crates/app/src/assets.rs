//! Serves the embedded interface. The page can load nothing else.

use include_dir::{Dir, include_dir};
use std::borrow::Cow;
use wry::http::{Response, StatusCode, header};

static UI: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../ui");

pub const SCHEME: &str = "memorie";
/// WebView2 has no custom schemes, so wry maps them to a local host name there.
pub const ORIGIN: &str = if cfg!(windows) {
    "http://memorie.app/"
} else {
    "memorie://app/"
};

// The page sets inline styles and draws its icons from data: images.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data:; font-src 'self'; base-uri 'none'; form-action 'none'; \
    frame-ancestors 'none'; object-src 'none'";

pub fn is_own_page(url: &str) -> bool {
    url.starts_with(ORIGIN)
}

pub fn respond(path: &str, user: &str) -> Response<Cow<'static, [u8]>> {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if path == "data.js" {
        let projects = store::registry::list().unwrap_or_default();
        return response(
            StatusCode::OK,
            mime(path),
            Cow::Owned(app::page_data(&projects, user).into_bytes()),
        );
    }
    match UI.get_file(path).filter(|_| !path.starts_with("test/")) {
        Some(file) => response(StatusCode::OK, mime(path), Cow::Borrowed(file.contents())),
        None => response(StatusCode::NOT_FOUND, "text/plain", Cow::Borrowed(b"Not found")),
    }
}

/// For a page that asked for something that could not be made.
pub fn failed() -> Response<Cow<'static, [u8]>> {
    response(StatusCode::INTERNAL_SERVER_ERROR, "text/plain", Cow::Borrowed(b"Failed"))
}

fn response(status: StatusCode, mime: &str, body: Cow<'static, [u8]>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_SECURITY_POLICY, POLICY)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .expect("the headers are fixed")
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_only_the_interface() {
        let page = respond("/", "");
        assert_eq!(page.status(), StatusCode::OK);
        assert_eq!(page.headers()[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert!(page.headers().contains_key(header::CONTENT_SECURITY_POLICY));
        for path in ["/test/data.js", "/../Cargo.toml", "/missing.js"] {
            assert_eq!(respond(path, "").status(), StatusCode::NOT_FOUND, "{path}");
        }
    }

    #[test]
    fn other_pages_are_foreign() {
        assert!(is_own_page(&format!("{ORIGIN}index.html#home")));
        for url in ["https://example.com/", "file:///etc/hosts", "memorie://application/", "about:blank"] {
            assert!(!is_own_page(url), "{url}");
        }
    }
}
