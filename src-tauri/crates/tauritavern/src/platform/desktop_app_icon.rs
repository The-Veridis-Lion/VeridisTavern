//! Device preference for the running desktop shell, outside portable data and sync.

use std::path::Path;

use tauri::{AppHandle, Manager};
use tokio::sync::{Mutex, oneshot};
use tt_adapter_storage_core::file_system::{persist_json_file, read_json_file};
use tt_domain::errors::DomainError;

const PRIMARY: &str = "RosePath";

// Reuse the actual alternate artwork. Never resolve a path supplied by JS.
macro_rules! alternate {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!(
                "../../gen/apple/Assets.xcassets/",
                $name,
                ".appiconset/Icon.png"
            )),
        )
    };
}

const ALTERNATES: &[(&str, &[u8])] = &[
    alternate!("ForestPath"),
    alternate!("DuskPath"),
    alternate!("RoseCurtain"),
    alternate!("ForestCurtain"),
    alternate!("DuskCurtain"),
];

#[derive(Default)]
struct DesktopIcon(Mutex<Option<String>>);

fn known(name: &str) -> bool {
    name == PRIMARY || ALTERNATES.iter().any(|&(key, _)| key == name)
}

fn icon_error(error: impl std::fmt::Display) -> DomainError {
    DomainError::InternalError(format!("Application icon: {error}"))
}

async fn saved_name(path: &Path) -> Result<String, DomainError> {
    match read_json_file::<String>(path).await {
        Ok(name) if known(&name) => Ok(name),
        Err(DomainError::NotFound(_)) => Ok(PRIMARY.into()),
        Ok(_) | Err(DomainError::InvalidData(_)) => {
            tracing::warn!("Ignoring an invalid desktop icon preference");
            Ok(PRIMARY.into())
        }
        Err(error) => Err(error),
    }
}

/// Ready follows tray construction and Tauri's own development Dock icon.
pub(crate) fn install(app: &AppHandle) {
    app.manage(DesktopIcon::default());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = resolve(&app, None).await {
            tracing::warn!("Could not restore the desktop icon: {error}");
        }
    });
}

pub async fn resolve(app: &AppHandle, name: Option<String>) -> Result<String, DomainError> {
    if name.as_deref().is_some_and(|name| !known(name)) {
        return Err(DomainError::InvalidData("Unknown app icon".into()));
    }
    let state = app
        .try_state::<DesktopIcon>()
        .ok_or_else(|| icon_error("Shell not ready"))?;
    let mut active = state.0.lock().await;
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(icon_error)?
        .join("app-icon.json");
    if active.is_none() {
        let saved = saved_name(&path).await?;
        if saved != PRIMARY {
            apply(app, &saved).await?;
        }
        *active = Some(saved);
    }
    let current = active.as_deref().expect("icon initialized");
    let Some(next) = name.filter(|value| value != current) else {
        return Ok(current.into());
    };
    let result = async {
        apply(app, &next).await?;
        persist_json_file(&path, &next).await
    }
    .await;
    if let Err(error) = result {
        // A tray or disk error may follow an already updated window.
        if let Err(rollback) = apply(app, current).await {
            tracing::warn!("Could not restore the previous icon: {rollback}");
            *active = None;
        }
        return Err(error);
    }
    *active = Some(next.clone());
    Ok(next)
}

/// The iOS artwork is opaque. Keep the alpha mask of the desktop bundle,
/// including anti-aliased corners, instead of installing a square background.
fn artwork(name: &str) -> Result<image::RgbaImage, DomainError> {
    #[cfg(windows)]
    let template = include_bytes!("../../icons/128x128.png");
    #[cfg(target_os = "macos")]
    let template = include_bytes!("../../icons/icon.png");
    let mut icon = image::load_from_memory(template)
        .map_err(icon_error)?
        .into_rgba8();
    if name == PRIMARY {
        return Ok(icon);
    }
    let (_, bytes) = ALTERNATES
        .iter()
        .find(|(key, _)| *key == name)
        .ok_or_else(|| DomainError::InvalidData("Unknown app icon".into()))?;
    let color = image::load_from_memory(bytes)
        .map_err(icon_error)?
        .resize_exact(
            icon.width(),
            icon.height(),
            image::imageops::FilterType::Triangle,
        )
        .into_rgb8();
    for (pixel, rgb) in icon.pixels_mut().zip(color.pixels()) {
        pixel.0[..3].copy_from_slice(&rgb.0);
    }
    Ok(icon)
}

async fn apply(app: &AppHandle, name: &str) -> Result<(), DomainError> {
    let name = name.to_owned();
    let image = tokio::task::spawn_blocking(move || prepare(&name))
        .await
        .map_err(icon_error)??;
    let (tx, rx) = oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(set_icon(&handle, image));
    })
    .map_err(icon_error)?;
    rx.await.map_err(icon_error)?
}

#[cfg(windows)]
fn prepare(name: &str) -> Result<tauri::image::Image<'static>, DomainError> {
    let image = artwork(name)?;
    let (width, height) = image.dimensions();
    Ok(tauri::image::Image::new_owned(
        image.into_raw(),
        width,
        height,
    ))
}

#[cfg(windows)]
fn set_icon(app: &AppHandle, icon: tauri::image::Image<'static>) -> Result<(), DomainError> {
    use crate::presentation::windows_tray::TRAY_ID;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        ICON_BIG, ICON_SMALL, SendMessageW, WM_GETICON, WM_SETICON,
    };

    let window = app
        .get_webview_window("main")
        .ok_or_else(|| icon_error("Main window unavailable"))?;
    let tray = app
        .tray_by_id(TRAY_ID)
        .ok_or_else(|| icon_error("Tray unavailable"))?;
    let hwnd = window.hwnd().map_err(icon_error)?;
    // Tao owns the small HICON. Clear the large slot before Tao replaces its
    // handle, then mirror the new handle for Alt+Tab and the running taskbar.
    // Both calls are synchronous on the window thread. No borrowed HICON is freed here.
    let large = Some(WPARAM(ICON_BIG as usize));
    unsafe { SendMessageW(hwnd, WM_SETICON, large, None) };
    window.set_icon(icon.clone()).map_err(icon_error)?;
    let small = unsafe { SendMessageW(hwnd, WM_GETICON, Some(WPARAM(ICON_SMALL as usize)), None) };
    if small.0 == 0 {
        return Err(icon_error("Missing native window icon"));
    }
    unsafe { SendMessageW(hwnd, WM_SETICON, large, Some(LPARAM(small.0))) };
    tray.set_icon(Some(icon)).map_err(icon_error)
}

#[cfg(target_os = "macos")]
fn prepare(name: &str) -> Result<Option<Vec<u8>>, DomainError> {
    if name == PRIMARY {
        return Ok(None);
    }
    let mut png = std::io::Cursor::new(Vec::new());
    artwork(name)?
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(icon_error)?;
    Ok(Some(png.into_inner()))
}

#[cfg(target_os = "macos")]
fn set_icon(_app: &AppHandle, png: Option<Vec<u8>>) -> Result<(), DomainError> {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let marker = MainThreadMarker::new().ok_or_else(|| icon_error("Expected main thread"))?;
    let application = NSApplication::sharedApplication(marker);
    let image = match png {
        Some(bytes) => Some(
            NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&bytes))
                .ok_or_else(|| icon_error("Cannot load the Dock image"))?,
        ),
        None => None,
    };
    // AppKit documents nil as the way to restore the original bundle icon.
    unsafe { application.setApplicationIconImage(image.as_deref()) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn desktop_choices_round_trip_and_keep_the_original_shape() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app-icon.json");
        assert_eq!(saved_name(&path).await.unwrap(), PRIMARY);
        let primary = artwork(PRIMARY).unwrap();
        let mut seen = std::collections::HashSet::new();
        seen.insert(primary.as_raw().clone());
        for &(name, _) in ALTERNATES {
            persist_json_file(&path, name).await.unwrap();
            let restored = saved_name(&path).await.unwrap();
            assert_eq!(restored, name);
            let image = artwork(&restored).unwrap();
            assert_eq!(image.dimensions(), primary.dimensions());
            assert!(
                image
                    .pixels()
                    .zip(primary.pixels())
                    .all(|(a, b)| a[3] == b[3])
            );
            assert!(seen.insert(image.into_raw()));
        }
        persist_json_file(&path, "../untrusted.png").await.unwrap();
        assert_eq!(saved_name(&path).await.unwrap(), PRIMARY);
        assert!(artwork("../untrusted.png").is_err());
    }
}
