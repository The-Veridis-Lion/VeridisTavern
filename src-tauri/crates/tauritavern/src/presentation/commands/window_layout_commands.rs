use crate::{
    platform::{viewport_capture, window_layout},
    presentation::errors::CommandError,
};
use tauri::AppHandle;
use tt_contracts::window_layout::{DrawerBarItem, WindowBackdropRequest, WindowSnapshot};

#[tauri::command]
pub async fn get_window_snapshot(app: AppHandle) -> Result<Option<WindowSnapshot>, CommandError> {
    window_layout::snapshot(&app).await.map_err(Into::into)
}

#[tauri::command]
pub async fn set_drawer_bar_items(
    app: AppHandle,
    items: Vec<DrawerBarItem>,
) -> Result<(), CommandError> {
    window_layout::set_drawer_bar_items(&app, items)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn capture_content_viewport(
    webview: tauri::Webview,
) -> Result<tauri::ipc::Response, CommandError> {
    viewport_capture::capture_png(&webview)
        .await
        .map(tauri::ipc::Response::new)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn set_window_backdrop(
    app: AppHandle,
    request: WindowBackdropRequest,
) -> Result<(), CommandError> {
    // Publication errors reach the caller; wallpaper failure leaves the accepted native color.
    window_layout::set_backdrop(&app, request)
        .await
        .map_err(Into::into)
}

#[cfg(any(windows, target_os = "macos", target_os = "ios", target_os = "android"))]
#[tauri::command]
pub async fn app_icon(app: AppHandle, name: Option<String>) -> Result<String, CommandError> {
    #[cfg(target_os = "android")]
    use crate::platform::android_app_icon as icons;
    #[cfg(any(windows, target_os = "macos"))]
    use crate::platform::desktop_app_icon as icons;
    #[cfg(target_os = "ios")]
    use crate::platform::ios_app_icon as icons;

    icons::resolve(&app, name).await.map_err(Into::into)
}

#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn ios_app_icon(app: AppHandle, name: Option<String>) -> Result<String, CommandError> {
    app_icon(app, name).await
}
