use std::{
    collections::HashMap, fmt::Write as _, io::Write as _, net::IpAddr, sync::Mutex, time::Duration,
};

use bytes::Bytes;
use flate2::{Compression, write::GzEncoder};
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::{
    body::Incoming,
    http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, header},
};
use sha2::{Digest, Sha256};
use tokio::time::timeout;

use super::{Endpoint, WebRequest, WebResponse};

pub(super) const BODY_LIMIT: usize = 512 * 1024;
pub(super) const DOCUMENT_LIMIT: usize = 16 * 1024 * 1024;
const MIN_GZIP_SIZE: usize = 1024;
const GZIP_CACHE_BYTES: usize = 12 * 1024 * 1024;
const GZIP_CACHE_ENTRIES: usize = 256;
const STATIC_MARKER: &str = "x-vt-static";
type Response = hyper::Response<Full<Bytes>>;

/// Keep compressed variants only, and bound their lifetime to the listener.
#[derive(Default)]
pub(super) struct StaticCache(Mutex<GzipVariants>);

#[derive(Default)]
struct GzipVariants {
    entries: HashMap<[u8; 32], Option<Bytes>>,
    size: usize,
}

fn gzip_body(body: &Bytes) -> std::io::Result<Option<Bytes>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(body)?;
    let encoded = encoder.finish()?;
    let encoded = (encoded.len() < body.len()).then(|| Bytes::from(encoded.into_boxed_slice()));
    Ok(encoded)
}

impl StaticCache {
    fn gzip(&self, digest: [u8; 32], body: &Bytes) -> std::io::Result<Option<Bytes>> {
        // Called off the async executor. Serialize first-time compression so
        // concurrent requests for one asset share the encoded bytes.
        let mut cache = self.0.lock().expect("gzip cache lock poisoned");
        if let Some(encoded) = cache.entries.get(&digest) {
            return Ok(encoded.clone());
        }
        let encoded = gzip_body(body)?;
        let size = encoded.as_ref().map_or(0, Bytes::len);
        if cache.entries.len() < GZIP_CACHE_ENTRIES && cache.size + size <= GZIP_CACHE_BYTES {
            cache.size += size;
            cache.entries.insert(digest, encoded.clone());
        }
        Ok(encoded)
    }
}

fn unique<'a>(headers: &'a HeaderMap, name: &'static str) -> Result<Option<&'a str>, StatusCode> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .map(HeaderValue::to_str)
        .transpose()
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    if values.next().is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(value)
}

async fn decode(
    endpoint: &Endpoint,
    peer: IpAddr,
    request: Request<Incoming>,
) -> Result<(WebRequest, HeaderMap), StatusCode> {
    let (parts, body) = request.into_parts();
    let h = &parts.headers;
    if parts.uri.authority().is_some()
        || parts.uri.scheme().is_some()
        || !parts.uri.path().starts_with('/')
        || parts.uri.path().starts_with("//")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if unique(h, "host")? != Some(endpoint.authority.as_str()) {
        return Err(StatusCode::MISDIRECTED_REQUEST);
    }
    let origin = unique(h, "origin")?;
    if origin.is_some_and(|v| v != endpoint.origin)
        || (origin.is_none() && !matches!(parts.method, Method::GET | Method::HEAD))
        || unique(h, "sec-fetch-site")?.is_some_and(|site| !matches!(site, "same-origin" | "none"))
    {
        return Err(StatusCode::FORBIDDEN);
    }
    // HTTP has no Service Worker. A resource initiated by the approved
    // same-origin frontend can still carry the session cookie and a referrer.
    let from_frontend = parts.method == Method::GET
        && unique(h, "referer")?
            .and_then(|url| url.strip_prefix(&endpoint.origin))
            .is_some_and(|path| {
                path == "/full"
                    || path.starts_with("/scripts/")
                    || path.starts_with("/tauri/")
                    || path.starts_with("/css/")
            });
    let ua = unique(h, "user-agent")?.unwrap_or_default();
    let browser_name = if ua.contains("Android") {
        if ua.contains("Firefox/") {
            "Android · Firefox"
        } else {
            "Android · Web"
        }
    } else if ua.contains("iPhone") || ua.contains("iPad") {
        if ua.contains("FxiOS/") {
            "iOS · Firefox"
        } else if ua.contains("CriOS/") {
            "iOS · Chrome"
        } else {
            "iOS · Safari"
        }
    } else {
        "Web"
    };
    let mut request = WebRequest {
        from_frontend,
        top_level_navigation: unique(h, "sec-fetch-mode")? == Some("navigate")
            && unique(h, "sec-fetch-dest")? == Some("document"),
        browser_name,
        peer,
        method: parts.method.to_string(),
        path: parts
            .uri
            .path_and_query()
            .ok_or(StatusCode::BAD_REQUEST)?
            .as_str()
            .to_owned(),
        origin: origin.map(str::to_owned),
        cookie: unique(h, "cookie")?.map(str::to_owned),
        csrf: unique(h, "x-vt-csrf")?.map(str::to_owned),
        tab: unique(h, "x-vt-tab")?.map(str::to_owned),
        range: unique(h, "range")?.map(str::to_owned),
        body: Vec::new(),
    };
    // Only full-session documents may exceed the command envelope limit.
    let limit = if request.method == "POST"
        && request.path == "/capability"
        && request.cookie.is_some()
        && request.csrf.is_some()
        && request.tab.is_some()
    {
        DOCUMENT_LIMIT
    } else {
        BODY_LIMIT
    };
    if unique(h, "content-length")?
        .is_some_and(|length| !matches!(length.parse::<usize>(), Ok(n) if n <= limit))
    {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    request.body = timeout(Duration::from_secs(20), Limited::new(body, limit).collect())
        .await
        .map_err(|_| StatusCode::REQUEST_TIMEOUT)?
        .map_err(|e| {
            if e.is::<LengthLimitError>() {
                StatusCode::PAYLOAD_TOO_LARGE
            } else {
                StatusCode::BAD_REQUEST
            }
        })?
        .to_bytes()
        .to_vec();
    Ok((request, parts.headers))
}

fn gzip_accepted(headers: &HeaderMap) -> bool {
    let mut gzip = None;
    let mut wildcard = false;
    for value in headers.get_all(header::ACCEPT_ENCODING) {
        let Ok(value) = value.to_str() else { continue };
        for encoding in value.split(',') {
            let (name, parameter) = encoding.split_once(';').unwrap_or((encoding, ""));
            let name = name.trim();
            if !name.eq_ignore_ascii_case("gzip") && name != "*" {
                continue;
            }
            let enabled = parameter.trim().is_empty()
                || parameter.split_once('=').is_some_and(|(key, value)| {
                    key.trim().eq_ignore_ascii_case("q")
                        && value
                            .trim()
                            .parse::<f32>()
                            .is_ok_and(|q| 0.0 < q && q <= 1.0)
                });
            if name == "*" {
                wildcard = enabled;
            } else {
                gzip = Some(enabled);
            }
        }
    }
    gzip.unwrap_or(wildcard)
}

fn matches_etag(headers: &HeaderMap, digest: &str) -> bool {
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|tag| tag == "*" || tag.strip_prefix("W/").unwrap_or(tag) == digest)
}

fn compressible(content_type: &str) -> bool {
    let mime = content_type.split(';').next().unwrap_or_default().trim();
    mime.starts_with("text/")
        || matches!(
            mime,
            "application/javascript" | "application/json" | "application/wasm" | "image/svg+xml"
        )
}

async fn encode(
    endpoint: &Endpoint,
    method: &str,
    request_headers: &HeaderMap,
    response: WebResponse,
) -> Result<Response, StatusCode> {
    let mut status =
        StatusCode::from_u16(response.status).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut body = Bytes::from(response.body);
    let cacheable = status == StatusCode::OK
        && matches!(method, "GET" | "HEAD")
        && response
            .headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case(STATIC_MARKER) && value == "1");
    // Large card, lorebook and extension responses can use compression without
    // ever entering the static cache or becoming eligible for revalidation.
    let compress = status == StatusCode::OK
        && response
            .headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("x-vt-compress") && value == "1");
    let mut etag = None;
    let mut cache_key = None;
    let mut gzip = false;
    if cacheable {
        // The host has already checked authorization and marked the resource immutable.
        let digest: [u8; 32] = Sha256::digest(&body).into();
        let mut tag = String::with_capacity(66);
        tag.push('"');
        for byte in digest {
            write!(tag, "{byte:02x}").expect("writing to a string cannot fail");
        }
        tag.push('"');
        if matches_etag(request_headers, &tag) {
            status = StatusCode::NOT_MODIFIED;
            body = Bytes::new();
        } else {
            cache_key = Some(digest);
        }
        // Weak comparison lets both encodings revalidate the same file content.
        etag =
            Some(HeaderValue::from_str(&format!("W/{tag}")).expect("hex digest is a valid ETag"));
    }
    if (cache_key.is_some() || compress)
        && body.len() >= MIN_GZIP_SIZE
        && compressible(&response.content_type)
        && gzip_accepted(request_headers)
    {
        let cache = endpoint.static_cache.clone();
        (body, gzip) = tokio::task::spawn_blocking(move || {
            let encoded = match cache_key {
                Some(digest) => cache.gzip(digest, &body),
                None => gzip_body(&body),
            };
            encoded.map(|encoded| match encoded {
                Some(encoded) => (encoded, true),
                None => (body, false),
            })
        })
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let mut result = Response::new(Full::new(body));
    *result.status_mut() = status;
    let headers = result.headers_mut();
    if let Some(etag) = etag {
        headers.insert(header::ETAG, etag);
        headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-cache"),
        );
    }
    if gzip {
        headers.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
        headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&response.content_type)
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    );
    for (name, value) in response.headers {
        let name = HeaderName::try_from(name).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if matches!(
            name.as_str(),
            "set-cookie"
                | "accept-ranges"
                | "content-range"
                | "content-disposition"
                | "content-security-policy"
                | "cross-origin-opener-policy"
                | "retry-after"
                | "allow"
        ) || (name == header::LOCATION && status.is_redirection())
        {
            headers.append(
                name,
                HeaderValue::try_from(value).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
            );
        }
    }
    Ok(result)
}

pub(super) async fn respond<F, Fut>(
    endpoint: &Endpoint,
    peer: IpAddr,
    request: Request<Incoming>,
    handler: &F,
) -> Response
where
    F: Fn(WebRequest) -> Fut,
    Fut: Future<Output = WebResponse>,
{
    let response = async {
        let (request, headers) = decode(endpoint, peer, request).await?;
        if !endpoint.valid() {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let method = request.method.clone();
        let response = timeout(Duration::from_secs(180), handler(request))
            .await
            .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?;
        encode(endpoint, &method, &headers, response).await
    }
    .await;
    let mut response = response.unwrap_or_else(|status| {
        let mut error = Response::new(Full::default());
        *error.status_mut() = status;
        error
    });
    let headers = response.headers_mut();
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    response
}
