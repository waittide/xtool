//! Embedded SPA static asset serving with strict HTML no-store cache invalidation.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::State;
use axum::http::header::{
    CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, EXPIRES, PRAGMA, REFERRER_POLICY,
    X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode, Uri};
use axum::response::{Html, IntoResponse, Response};
use rust_embed::RustEmbed;

use crate::AppState;

pub const BUILD_ID: &str = env!("XTOOL_BUILD_ID");

const SPA_HTML_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https: http:; media-src 'self' data: blob:; font-src 'self' data: blob:; connect-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'";

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct EmbeddedWebAssets;

fn normalize_asset_path(uri_path: &str) -> Option<PathBuf> {
    let trimmed = uri_path.trim_start_matches('/');
    let mut clean = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(clean)
}

fn is_vite_hashed_asset(rel_str: &str) -> bool {
    let Some(file_name) = rel_str.strip_prefix("assets/") else {
        return false;
    };
    let stem = file_name
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(file_name);
    let bytes = stem.as_bytes();
    bytes.len() >= 9
        && bytes[bytes.len() - 9] == b'-'
        && bytes[bytes.len() - 8..]
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn asset_response(path_hint: &str, body: impl Into<Body>, immutable: bool) -> Response {
    let mime = mime_guess::from_path(path_hint).first_or_octet_stream();
    let is_html = mime.type_() == "text" && mime.subtype() == "html";
    let mut res = (StatusCode::OK, body.into()).into_response();
    let headers = res.headers_mut();
    if let Ok(ct) = HeaderValue::from_str(mime.as_ref()) {
        headers.insert(CONTENT_TYPE, ct);
    }
    if is_html {
        // Strict no-store guarantees desktop WebView and browser never serve stale index.html after upgrades.
        headers.insert(
            CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate, max-age=0"),
        );
        headers.insert(PRAGMA, HeaderValue::from_static("no-cache"));
        headers.insert(EXPIRES, HeaderValue::from_static("0"));
        headers.insert(
            CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(SPA_HTML_CSP),
        );
    } else if immutable {
        headers.insert(
            CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    } else {
        headers.insert(
            CACHE_CONTROL,
            HeaderValue::from_static("no-cache, must-revalidate"),
        );
    }
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if let Ok(val) = HeaderValue::from_str(BUILD_ID) {
        headers.insert(HeaderName::from_static("x-xtool-build"), val);
    }
    res
}

async fn read_external_file(ext_dir: &Path, rel_path: &Path) -> Option<Vec<u8>> {
    let candidate = ext_dir.join(rel_path);
    let canon_root = tokio::fs::canonicalize(ext_dir).await.ok()?;
    let canon_file = tokio::fs::canonicalize(&candidate).await.ok()?;
    if !canon_file.starts_with(&canon_root) {
        return None;
    }
    tokio::fs::read(&canon_file).await.ok()
}

pub async fn serve_spa(State(state): State<AppState>, method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }

    let raw_path = uri.path();
    if raw_path.starts_with("/api/") || raw_path == "/api" {
        return xtool_core::http::error_json_response(
            StatusCode::NOT_FOUND,
            "not_found",
            "API endpoint not found",
        );
    }

    let Some(rel_path) = normalize_asset_path(raw_path) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let rel_str = rel_path.to_string_lossy().replace('\\', "/");

    if !rel_str.is_empty() {
        if let Some(ref ext_dir) = state.external_web_dir {
            if let Some(bytes) = read_external_file(ext_dir, &rel_path).await {
                return asset_response(&rel_str, bytes, is_vite_hashed_asset(&rel_str));
            }
        }
        if let Some(asset) = EmbeddedWebAssets::get(&rel_str) {
            return asset_response(
                &rel_str,
                asset.data.into_owned(),
                is_vite_hashed_asset(&rel_str),
            );
        }
        if rel_str.contains('.') {
            return StatusCode::NOT_FOUND.into_response();
        }
    }

    // SPA index fallback
    if let Some(ref ext_dir) = state.external_web_dir {
        if let Some(bytes) = read_external_file(ext_dir, Path::new("index.html")).await {
            return asset_response("index.html", bytes, false);
        }
    }
    if let Some(asset) = EmbeddedWebAssets::get("index.html") {
        return asset_response("index.html", asset.data.into_owned(), false);
    }

    let placeholder = Html(format!(
        "<!doctype html><html><head><meta charset='utf-8'><title>XTool</title></head><body><h1>XTool Server ({BUILD_ID})</h1><p>Frontend assets are not built yet. Run <code>pnpm --dir web build</code>.</p></body></html>"
    ));
    let mut res = placeholder.into_response();
    res.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache, must-revalidate"),
    );
    res
}
