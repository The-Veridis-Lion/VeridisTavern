use std::{net::IpAddr, time::Duration};

use bytes::Bytes;
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::{
    body::Incoming,
    http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, header},
};
use tokio::time::timeout;

use super::{Endpoint, WebRequest, WebResponse};

const BODY_LIMIT: usize = 512 * 1024;
type Response = hyper::Response<Full<Bytes>>;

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
) -> Result<WebRequest, StatusCode> {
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
    let mut request = WebRequest {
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
    if unique(h, "content-length")?
        .is_some_and(|length| !matches!(length.parse::<usize>(), Ok(n) if n <= BODY_LIMIT))
    {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    request.body = timeout(
        Duration::from_secs(20),
        Limited::new(body, BODY_LIMIT).collect(),
    )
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
    Ok(request)
}

fn encode(response: WebResponse) -> Result<Response, StatusCode> {
    let status =
        StatusCode::from_u16(response.status).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut result = Response::new(Full::new(response.body.into()));
    *result.status_mut() = status;
    let headers = result.headers_mut();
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
                | "retry-after"
                | "allow"
        ) {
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
        let request = decode(endpoint, peer, request).await?;
        if !endpoint.valid() {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let response = timeout(Duration::from_secs(180), handler(request))
            .await
            .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?;
        encode(response)
    }
    .await;
    let mut response = response.unwrap_or_else(|status| {
        let mut error = Response::new(Full::default());
        *error.status_mut() = status;
        error
    });
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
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
