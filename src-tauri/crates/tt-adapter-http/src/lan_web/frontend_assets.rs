//! Canonical routing for embedded frontend assets; never resolve a user filesystem path.
pub fn frontend_asset_path(request_path: &str) -> Option<String> {
    let path = request_path.split('?').next()?;
    if path == "/full" {
        return Some("index.html".into());
    }
    if !path.starts_with('/') || path.starts_with("//") || path.len() > 2048 {
        return None;
    }
    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            fn hex(b: u8) -> Option<u8> {
                match b {
                    b'0'..=b'9' => Some(b - b'0'),
                    b'a'..=b'f' => Some(b - b'a' + 10),
                    b'A'..=b'F' => Some(b - b'A' + 10),
                    _ => None,
                }
            }
            let d = hex(bytes.next()?)? * 16 + hex(bytes.next()?)?;
            if matches!(d, b'/' | b'\\' | b'%' | b':' | 0) {
                return None;
            }
            decoded.push(d);
        } else {
            decoded.push(b);
        }
    }
    let path = String::from_utf8(decoded).ok()?;
    let path = path.strip_prefix('/')?;
    if path.split('/').any(|s| {
        s.is_empty()
            || s == "."
            || s == ".."
            || s.starts_with('.')
            || s.chars()
                .any(|c| c.is_control() || matches!(c, '\\' | ':' | '?'))
    }) {
        return None;
    }
    if matches!(
        path,
        "browser-worker.js"
            | "init.js"
            | "script.js"
            | "lib.js"
            | "tauri-main.js"
            | "tauri-bridge.js"
            | "style.css"
            | "manifest.json"
            | "favicon.ico"
            | "compat-version.js"
            | "editor-search-panel.js"
            | "lib-bundle-core.js"
            | "lib-bundle-optional.js"
            | "lib-bundle-editor.js"
            | "st.ico"
            | "st-launcher.ico"
            | "robots.txt"
    ) {
        return Some(path.to_owned());
    }
    if path == "css/user.css" || path.starts_with("scripts/extensions/third-party/") {
        return None;
    }
    if ![
        "css/",
        "webfonts/",
        "img/",
        "lib/",
        "scripts/",
        "dist/",
        "locales/",
        "tauri/",
        "sounds/",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix))
    {
        return None;
    }
    let ext = path.rsplit_once('.')?.1;
    if !matches!(
        ext,
        "js" | "mjs"
            | "css"
            | "html"
            | "json"
            | "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "gif"
            | "svg"
            | "ico"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "wasm"
            | "mp3"
            | "wav"
    ) {
        return None;
    }
    Some(path.to_owned())
}

