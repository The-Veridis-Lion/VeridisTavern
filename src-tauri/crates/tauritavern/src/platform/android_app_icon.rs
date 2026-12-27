use tauri::{AppHandle, Manager};
use tt_domain::errors::DomainError;

struct AndroidAppIcon<R: tauri::Runtime> {
    handle: Result<tauri::plugin::PluginHandle<R>, String>,
}

pub fn plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("app-icon")
        .setup(|app, api| {
            let handle = api
                .register_android_plugin("com.tauritavern.client", "AppIconPlugin")
                .map_err(|error| error.to_string());
            app.manage(AndroidAppIcon { handle });
            Ok(())
        })
        .build()
}

pub async fn resolve(app: &AppHandle, name: Option<String>) -> Result<String, DomainError> {
    #[derive(serde::Deserialize)]
    struct Icon {
        name: String,
    }

    let plugin = app.state::<AndroidAppIcon<tauri::Wry>>();
    let handle = plugin.handle.as_ref().map_err(|error| {
        DomainError::InternalError(format!("Android app icon plugin is unavailable: {error}"))
    })?;
    handle
        .run_mobile_plugin_async::<Icon>("resolveIcon", serde_json::json!({ "name": name }))
        .await
        .map(|icon| icon.name)
        .map_err(|error| DomainError::InternalError(format!("Android launcher icon: {error}")))
}
