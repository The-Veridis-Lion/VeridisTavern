//! Tauri host shell composition root.
//!
//! Keep this module at the framework edge: plugin registration, setup sequencing,
//! invoke handler wiring, and shutdown hooks. Application services are still built
//! in `app::composition`; frontend-visible behavior is still owned by presentation
//! commands and web resource adapters.

mod environment;
mod observability;
mod plugins;
mod resources;
mod runtime_paths;
mod setup;
mod shutdown;
mod thread_pool;
mod window;

use std::sync::Arc;

use tauri::Manager;
use tt_adapter_storage_core::commit_stage::PageGeneration;

use crate::infrastructure::agent_extension_tools::AgentExtensionTools;
use crate::presentation::commands::agent_live_projection::AgentRunLiveProjectionResource;
use crate::presentation::commands::byte_reader_commands::ByteResource;
use crate::presentation::commands::helpers::close_page_resources;
use crate::presentation::commands::registry::invoke_handler;
use crate::presentation::web_resources::tauri_resource_adapter::read_host_resource_paths_as_empty_assets;

pub(crate) use environment::host_environment;
pub(crate) use setup::apply_startup_profile;
pub(crate) use shutdown::exit_for_safe_mode;
#[cfg(target_os = "windows")]
pub(crate) use shutdown::request_frontend_shutdown;

pub(crate) fn run() {
    thread_pool::configure();

    let mut context = tauri::generate_context!();
    read_host_resource_paths_as_empty_assets(&mut context);

    // Builder order is part of the host contract: install native capabilities,
    // run setup to publish managed state and create the window, then expose the
    // fixed command registry.
    let builder = plugins::install(tauri::Builder::default());
    #[cfg(target_os = "ios")]
    let builder = builder.on_web_content_process_terminate(|webview| {
        tracing::warn!(
            host_pid = std::process::id(),
            "WKWebView content process terminated"
        );
        // Tauri installs its default reload only when no custom hook is present.
        match webview.reload() {
            Ok(()) => tracing::info!(
                host_pid = std::process::id(),
                "WKWebView recovery reload requested"
            ),
            Err(_) => tracing::warn!(
                host_pid = std::process::id(),
                "Could not request WKWebView reload after content process termination"
            ),
        }
    });

    builder
        .setup(setup::setup)
        .invoke_handler(invoke_handler())
        .on_page_load(|webview, payload| {
            #[cfg(target_os = "ios")]
            if webview.label() == "main" {
                tracing::info!(
                    host_pid = std::process::id(),
                    phase = ?payload.event(),
                    "Main WKWebView page load"
                );
            }

            if payload.event() == tauri::webview::PageLoadEvent::Started {
                if webview.label() == "main" {
                    #[cfg(desktop)]
                    webview
                        .state::<Arc<crate::presentation::commands::lan_web_commands::LanWeb>>()
                        .reset_page();
                    #[cfg(windows)]
                    crate::presentation::windows_tray::show_web_status(webview.app_handle(), false);
                    webview.state::<Arc<PageGeneration>>().advance();
                    webview
                        .state::<Arc<AgentExtensionTools>>()
                        .clear_page(webview.label());
                }
                close_page_resources::<ByteResource>(webview);
                close_page_resources::<AgentRunLiveProjectionResource>(webview);
            }
        })
        .build(context)
        .expect("error while building tauri application")
        .run(shutdown::handle_run_event);
}
