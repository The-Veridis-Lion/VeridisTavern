use std::cell::RefCell;

use block2::RcBlock;
use objc2::{MainThreadMarker, msg_send, rc::Retained};
use objc2_foundation::{NSError, NSString};
use objc2_ui_kit::UIApplication;
use tauri::AppHandle;
use tokio::sync::oneshot;
use tt_domain::errors::DomainError;

const PRIMARY: &str = "RosePath";

fn current(app: &UIApplication) -> String {
    // UIKit represents the primary icon with nil.
    let name: Option<Retained<NSString>> = unsafe { msg_send![app, alternateIconName] };
    name.map_or_else(|| PRIMARY.to_owned(), |value| value.to_string())
}

/// No name reads the system preference. A supplied name changes it immediately.
pub async fn resolve(app: &AppHandle, name: Option<String>) -> Result<String, DomainError> {
    if let Some(value) = name.as_deref()
        && !matches!(
            value,
            PRIMARY | "ForestPath" | "DuskPath" | "RoseCurtain" | "ForestCurtain" | "DuskCurtain"
        )
    {
        return Err(DomainError::InvalidData("Unknown app icon".into()));
    }

    let (tx, rx) = oneshot::channel();
    app.run_on_main_thread(move || {
        let marker = MainThreadMarker::new().expect("running on the iOS main thread");
        let application = UIApplication::sharedApplication(marker);
        let supported: bool = unsafe { msg_send![&*application, supportsAlternateIcons] };
        if !supported {
            let _ = tx.send(Err(DomainError::InternalError(
                "Alternate app icons are unavailable".into(),
            )));
            return;
        }
        let active = current(&application);
        let Some(requested) = name.filter(|value| *value != active) else {
            let _ = tx.send(Ok(active));
            return;
        };
        let alternate = (requested != PRIMARY).then(|| NSString::from_str(&requested));
        let sender = RefCell::new(Some(tx));
        // UIKit copies this block and may call it on a background queue.
        let completion = RcBlock::new(move |error: *mut NSError| {
            let result = match unsafe { error.as_ref() } {
                Some(error) => Err(DomainError::InternalError(
                    error.localizedDescription().to_string(),
                )),
                None => Ok(requested.clone()),
            };
            if let Some(tx) = sender.take() {
                let _ = tx.send(result);
            }
        });
        unsafe {
            let _: () = msg_send![
                &*application,
                setAlternateIconName: alternate.as_deref(),
                completionHandler: &*completion
            ];
        }
    })
    .map_err(|error| DomainError::InternalError(error.to_string()))?;
    rx.await
        .map_err(|error| DomainError::InternalError(error.to_string()))?
}
