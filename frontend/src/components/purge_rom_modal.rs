//! Purge ROM files dialog: pick which categories to delete.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{get_raw_settings, purge_roms, report_error};
use crate::state::{AppState, ROM_DIRECTORY_KEY};
use crate::ui::{Modal, control_checked};

#[component]
pub fn PurgeRomModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.purge_rom_modal_open;

    let missing = RwSignal::new(false);
    let orphan = RwSignal::new(false);
    let trash = RwSignal::new(false);
    let foreign = RwSignal::new(false);
    let purging = RwSignal::new(false);
    let rom_directory = RwSignal::new(String::new());

    let none_selected = move || !missing.get() && !orphan.get() && !trash.get() && !foreign.get();

    // The setting has no value until the server first needs the directory.
    let searched = move || match rom_directory.get() {
        directory if directory.is_empty() => "the ROM directory".into_any(),
        directory => view! { <code class="purge-root">{directory}</code> }.into_any(),
    };

    // Only the latest opening's request may name the directory.
    let opening = StoredValue::new(0u64);
    // Every opening starts with nothing selected, however the last one ended.
    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        for choice in [missing, orphan, trash, foreign] {
            choice.set(false);
        }
        rom_directory.set(String::new());
        opening.update_value(|n| *n = n.wrapping_add(1));
        let current = opening.get_value();
        spawn_local(async move {
            let settings = get_raw_settings(None).await;
            if opening.get_value() != current {
                return;
            }
            match settings {
                Ok(settings) => rom_directory.set(
                    settings
                        .into_iter()
                        .find(|setting| setting.key == ROM_DIRECTORY_KEY)
                        .and_then(|setting| setting.value)
                        .unwrap_or_default(),
                ),
                Err(e) => report_error(state.notifier, "Loading the ROM directory", &e),
            }
        });
    });

    let do_purge = move || {
        let missing_value = missing.get_untracked();
        let orphan_value = orphan.get_untracked();
        let trash_value = trash.get_untracked();
        let foreign_value = foreign.get_untracked();
        purging.set(true);
        spawn_local(async move {
            let outcome = purge_roms(
                state,
                missing_value,
                orphan_value,
                trash_value,
                foreign_value,
            )
            .await;
            purging.set(false);
            if outcome.is_ok() {
                open.set(false);
            }
            // On failure the helper already reported the error, and the
            // selections are left as they are so the attempt can be retried.
        });
    };

    view! {
        <Modal open=open title=Signal::derive(|| "Purge ROM files".to_string()) size="sm">
            <div class="wa-stack wa-gap-m">
                <div class="wa-stack wa-gap-s">
                    <div class="purge-group-heading">Clean up the database</div>
                    <wa-checkbox
                        prop:checked=move || missing.get()
                        on:change=move |ev| missing.set(control_checked(&ev))
                    >
                        "Forget files that are gone from disk"
                    </wa-checkbox>
                </div>
                <div class="wa-stack wa-gap-s purge-danger">
                    <div class="purge-group-heading">Permanently delete from disk</div>
                    <wa-checkbox
                        prop:checked=move || orphan.get()
                        on:change=move |ev| orphan.set(control_checked(&ev))
                    >
                        Files no game uses, including files outside Trash
                    </wa-checkbox>
                    <wa-checkbox
                        prop:checked=move || trash.get()
                        on:change=move |ev| trash.set(control_checked(&ev))
                    >
                        Files in the Trash folders
                    </wa-checkbox>
                    <wa-checkbox
                        prop:checked=move || foreign.get()
                        on:change=move |ev| foreign.set(control_checked(&ev))
                    >
                        "Every file oxyROMon doesn't track"
                        <span slot="hint">
                            "Searches all of "
                            {searched}
                            ", and deletes saves, manuals and any other non-ROM file it finds there."
                        </span>
                    </wa-checkbox>
                </div>
                <small class="wa-color-text-quiet">
                    "Any choice also deletes the Wii U update partitions no game uses any more. "
                    "Deleted files can't be restored."
                </small>
            </div>

            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                Cancel
            </wa-button>
            <wa-button
                slot="footer"
                variant="danger"
                appearance="filled"
                prop:disabled=move || none_selected() || purging.get()
                prop:loading=move || purging.get()
                on:click=move |_| do_purge()
            >
                Purge permanently
            </wa-button>
        </Modal>
    }
}
