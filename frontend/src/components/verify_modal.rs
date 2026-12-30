//! Verify dialog: what a check reads, and what it moves or repairs, before it
//! starts.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{check_roms, fetch_actual_size};
use crate::state::AppState;
use crate::ui::{Modal, control_checked};

#[component]
pub fn VerifyModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.verify_modal_open;
    let system_id = state.verify_modal_system_id;
    let report_only = RwSignal::new(false);
    let starting = RwSignal::new(false);
    // Unknown until the server has weighed the files, or when it can't.
    let system_size = RwSignal::new(Option::<i64>::None);

    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        report_only.set(false);
        system_size.set(None);
        if let Some(id) = system_id.get_untracked() {
            spawn_local(async move {
                if let Ok(size) = fetch_actual_size(id).await
                    && system_id.get_untracked() == Some(id)
                {
                    system_size.set(Some(size));
                }
            });
        }
    });

    let scope = move || match system_id.get() {
        Some(id) => state.systems.with(|systems| {
            let system = systems.iter().find(|system| system.id == id);
            system.map(|system| system.name.clone()).unwrap_or_default()
        }),
        None => format!("All {} systems", state.systems.with(Vec::len)),
    };
    let size = move || match system_id.get() {
        Some(_) => system_size.get(),
        None => (!state.loading_library.get())
            .then(|| state.library.with(|library| library.total_actual_size)),
    };
    let start = move |_| {
        starting.set(true);
        spawn_local(async move {
            let started = check_roms(
                state,
                system_id.get_untracked(),
                report_only.get_untracked(),
            );
            let started = started.await;
            starting.set(false);
            // on failure the helper has said so, and the dialog stays
            if started.is_ok() {
                open.set(false);
            }
        });
    };

    view! {
        <Modal open=open title=Signal::derive(|| "Verify files".to_string())>
            <div class="wa-stack wa-gap-m">
                <div>
                    <strong>{scope}</strong>
                    {move || size().map(|size| view! { " · about " <wa-format-bytes prop:value=size as f64></wa-format-bytes> " to read" })}
                </div>
                <p>
                    "Every file is read whole and compared with its DAT, which can take hours on a large library. You can keep browsing meanwhile."
                </p>
                <Show
                    when=move || report_only.get()
                    fallback=|| view! {
                        <ul>
                            <li>"A corrupt file moves to its system's Trash folder. It stays on disk until you empty Trash."</li>
                            <li>"An ORE store is repaired in place from its parity."</li>
                            <li>"A missing or unreadable file is skipped, and listed as not verified."</li>
                        </ul>
                    }
                >
                    <p>"Nothing is moved, repaired or recorded. Corrupt, missing and unreadable files are only listed."</p>
                </Show>
                <wa-checkbox
                    prop:checked=move || report_only.get()
                    on:change=move |ev| report_only.set(control_checked(&ev))
                >
                    "Report only"
                </wa-checkbox>
            </div>
            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                Cancel
            </wa-button>
            <wa-button
                slot="footer"
                variant="brand"
                appearance="filled"
                prop:disabled=move || starting.get()
                prop:loading=move || starting.get()
                on:click=start
            >
                {move || if report_only.get() { "Verify, change nothing" } else { "Verify files" }}
            </wa-button>
        </Modal>
    }
}
