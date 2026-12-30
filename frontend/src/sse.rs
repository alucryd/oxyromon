//! Server-Sent Events client and notification helpers (ports `src/events.js`).

use serde_json::Value;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{EventSource, MessageEvent};

use leptos::prelude::*;

use crate::model::{FileReport, ImportReport, NotificationKind};
use crate::notify::{ToastAction, push_notification, push_result};
use crate::state::{AppState, ImportAction};

/// Endpoint used by the Import DAT modal to POST multipart uploads.
pub const DATS_ENDPOINT: &str = "/dats";

fn message_field(data: &Value) -> String {
    data["message"].as_str().unwrap_or_default().to_string()
}

fn listen<T: serde::de::DeserializeOwned>(
    source: &EventSource,
    name: &'static str,
    handle: impl Fn(T) + 'static,
) {
    let handler = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        if let Some(data) = event.data().as_string()
            && let Ok(value) = serde_json::from_str(&data)
        {
            handle(value);
        }
    });
    source
        .add_event_listener_with_callback(name, handler.as_ref().unchecked_ref())
        .ok();
    handler.forget();
}

// A job may span many files. Only the server knows when it leaves the queue
// or finishes. Never estimate the active count from notification history.
fn on_jobs(source: &EventSource, state: AppState) {
    listen(source, "active_jobs", move |jobs| {
        state.active_jobs.set(jobs)
    });
    listen(source, "job_finished", move |data: Value| {
        let kind = match data["status"].as_str() {
            // done, with files that need a look
            Some("completed") if data["warning"] == true => NotificationKind::Warning,
            Some("completed") => NotificationKind::Success,
            Some("skipped") => NotificationKind::Warning,
            _ => NotificationKind::Error,
        };
        let id = data["id"].as_u64().unwrap_or_default();
        let import: Option<ImportReport> = serde_json::from_value(data["import"].clone()).ok();
        let action = import
            .as_ref()
            .and_then(ImportAction::of)
            .map(|action| -> ToastAction { (action.label(), Box::new(move || action.run(state))) });
        let report: Option<FileReport> = serde_json::from_value(data["report"].clone()).ok();
        push_result(
            state.notifier,
            format!("#{id} · {}", message_field(&data)),
            kind,
            import,
            report,
            action,
        );
    });
}

/// Per-file messages and start events still belong in the bell. A result
/// marked job_result is already reported by job_finished.
fn on_event(source: &EventSource, name: &'static str, state: AppState, kind: NotificationKind) {
    listen(source, name, move |data: Value| {
        if data["job_result"] != true {
            push_notification(state.notifier, message_field(&data), kind);
        }
    });
}

fn on_complete(source: &EventSource, name: &'static str, state: AppState) {
    listen(source, name, move |data: Value| {
        let skipped = data["skipped"] == true;
        if data["job_result"] != true {
            let kind = if skipped {
                NotificationKind::Warning
            } else {
                NotificationKind::Success
            };
            push_notification(state.notifier, message_field(&data), kind);
        }
        if !skipped {
            // A purged system cannot stay selected.
            if data["system_id"].as_i64() == Some(state.system_id.get_untracked()) {
                state.system_id.set(-1);
            }
            state.refresh();
        }
    });
}

/// Register the listener for `changed`, which the server sends once the
/// database has changed, whoever changed it: this server, the CLI, or MCP over
/// stdio. It refreshes what is on screen without a notification, since the
/// change may be no action of this page's.
fn on_changed(source: &EventSource, state: AppState) {
    let handler = Closure::<dyn FnMut(MessageEvent)>::new(move |_: MessageEvent| state.refresh());
    source
        .add_event_listener_with_callback("changed", handler.as_ref().unchecked_ref())
        .ok();
    handler.forget();
}

/// Register listeners that clear an action's busy flag once the server reports
/// it finished, whichever way.
fn on_finished(source: &EventSource, prefix: &str, clear: impl Fn() + Clone + 'static) {
    for outcome in ["complete", "error"] {
        let clear = clear.clone();
        let handler = Closure::<dyn FnMut(MessageEvent)>::new(move |_: MessageEvent| clear());
        source
            .add_event_listener_with_callback(
                &format!("{prefix}_{outcome}"),
                handler.as_ref().unchecked_ref(),
            )
            .ok();
        handler.forget();
    }
}

/// Open the SSE connection and wire up all listeners.
///
/// The connection lives for the lifetime of the SPA, so closures are
/// intentionally leaked with `forget()` rather than tracked for teardown.
pub fn connect_sse(state: AppState) {
    let source = match EventSource::new("/events") {
        Ok(source) => source,
        Err(e) => {
            leptos::logging::error!("SSE connect failed: {e:?}");
            return;
        }
    };

    on_event(&source, "purge_started", state, NotificationKind::Info);
    on_complete(&source, "purge_complete", state);
    on_event(&source, "purge_error", state, NotificationKind::Error);
    on_event(&source, "import_dat_started", state, NotificationKind::Info);
    on_complete(&source, "import_dat_complete", state);
    on_event(&source, "import_dat_error", state, NotificationKind::Error);
    on_event(
        &source,
        "import_metadata_started",
        state,
        NotificationKind::Info,
    );
    on_complete(&source, "import_metadata_complete", state);
    on_event(
        &source,
        "import_metadata_error",
        state,
        NotificationKind::Error,
    );
    on_event(&source, "import_rom_started", state, NotificationKind::Info);
    on_complete(&source, "import_rom_complete", state);
    on_event(&source, "import_rom_error", state, NotificationKind::Error);
    on_event(
        &source,
        "download_dats_started",
        state,
        NotificationKind::Info,
    );
    on_complete(&source, "download_dats_complete", state);
    on_event(
        &source,
        "download_dats_error",
        state,
        NotificationKind::Error,
    );
    on_event(&source, "sort_roms_started", state, NotificationKind::Info);
    on_event(&source, "sort_roms_error", state, NotificationKind::Error);

    on_complete(&source, "sort_roms_complete", state);

    on_event(&source, "check_roms_started", state, NotificationKind::Info);
    on_event(&source, "check_roms_error", state, NotificationKind::Error);
    on_complete(&source, "check_roms_complete", state);

    on_event(&source, "purge_roms_started", state, NotificationKind::Info);
    on_event(&source, "purge_roms_error", state, NotificationKind::Error);
    // before `on_finished` clears the flag, for the dialog to say why
    listen(&source, "purge_roms_error", move |data: Value| {
        state.purge_roms_error.set(Some(message_field(&data)));
    });
    on_complete(&source, "purge_roms_complete", state);

    on_event(
        &source,
        "convert_roms_started",
        state,
        NotificationKind::Info,
    );
    on_event(
        &source,
        "convert_roms_error",
        state,
        NotificationKind::Error,
    );
    on_complete(&source, "convert_roms_complete", state);

    on_event(
        &source,
        "compact_roms_started",
        state,
        NotificationKind::Info,
    );
    on_event(
        &source,
        "compact_roms_error",
        state,
        NotificationKind::Error,
    );
    on_complete(&source, "compact_roms_complete", state);

    on_event(
        &source,
        "import_patch_started",
        state,
        NotificationKind::Info,
    );
    on_event(
        &source,
        "import_patch_error",
        state,
        NotificationKind::Error,
    );
    on_complete(&source, "import_patch_complete", state);

    on_event(
        &source,
        "import_irds_started",
        state,
        NotificationKind::Info,
    );
    on_event(&source, "import_irds_error", state, NotificationKind::Error);
    on_complete(&source, "import_irds_complete", state);

    on_event(&source, "purge_irds_started", state, NotificationKind::Info);
    on_event(&source, "purge_irds_error", state, NotificationKind::Error);
    on_complete(&source, "purge_irds_complete", state);

    on_event(
        &source,
        "purge_games_started",
        state,
        NotificationKind::Info,
    );
    on_event(&source, "purge_games_error", state, NotificationKind::Error);
    on_complete(&source, "purge_games_complete", state);

    on_event(
        &source,
        "generate_playlists_started",
        state,
        NotificationKind::Info,
    );
    on_event(
        &source,
        "generate_playlists_error",
        state,
        NotificationKind::Error,
    );
    on_complete(&source, "generate_playlists_complete", state);

    on_changed(&source, state);
    on_jobs(&source, state);

    // An EventSource reconnects on its own but does not replay what it missed,
    // so a finished event sent while it was down never arrives. Each opening,
    // the first included, clears local action flags rather than leaving a
    // menu behind a spinner for good. Each one after the first also fetches
    // what is on screen again, which whatever finished meanwhile may have
    // changed; the first comes with the page's own load, which has just
    // fetched it.
    let mut opened = false;
    let on_open = Closure::<dyn FnMut()>::new(move || {
        state.purging_system_id.set(-1);
        state.sorting_system_id.set(-1);
        state.checking_system_id.set(-1);
        state.purging_irds_system_id.set(-1);
        state.generating_playlists.set(false);
        state.purging_roms.set(false);
        state.purging_game_id.set(-1);
        if opened {
            state.refresh();
        }
        opened = true;
    });
    source.set_onopen(Some(on_open.as_ref().unchecked_ref()));
    on_open.forget();

    on_finished(&source, "purge", move || state.purging_system_id.set(-1));
    on_finished(&source, "sort_roms", move || {
        state.sorting_system_id.set(-1)
    });
    on_finished(&source, "check_roms", move || {
        state.checking_system_id.set(-1)
    });
    on_finished(&source, "purge_irds", move || {
        state.purging_irds_system_id.set(-1)
    });
    on_finished(&source, "generate_playlists", move || {
        state.generating_playlists.set(false)
    });
    on_finished(&source, "purge_roms", move || state.purging_roms.set(false));
    on_finished(&source, "purge_games", move || {
        state.purging_game_id.set(-1)
    });

    // Keep the EventSource alive for the app lifetime.
    std::mem::forget(source);
}
