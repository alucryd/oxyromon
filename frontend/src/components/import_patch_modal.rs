//! Import a patch dialog: pick the game and ROM to patch, then upload the file.

use std::ops::ControlFlow;

use gloo_net::http::Request;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use web_sys::FormData;

use crate::api::{fetch_roms, report_error, stream_games};
use crate::state::AppState;
use crate::ui::{Dropzone, Modal, control_value};

/// Where the server accepts a patch for import.
const PATCHES_ENDPOINT: &str = "/patches";

enum Choices {
    Loading,
    Failed,
    Ready(Vec<(i64, String)>),
}

#[component]
fn PatchSelect(
    label: &'static str,
    choices: RwSignal<Choices>,
    selection: RwSignal<i64>,
    retry: Trigger,
    error: &'static str,
    empty: &'static str,
) -> impl IntoView {
    move || {
        choices.with(|list| match list {
            Choices::Loading => view! {
                <div class="wa-cluster wa-gap-s">
                    {label} <wa-spinner label="Loading"></wa-spinner>
                </div>
            }
            .into_any(),
            Choices::Failed => view! {
                <div class="wa-cluster wa-gap-s" role="alert">
                    {error}
                    <wa-button size="small" on:click=move |_| retry.notify()>Retry</wa-button>
                </div>
            }
            .into_any(),
            Choices::Ready(items) if items.is_empty() => view! { <span>{empty}</span> }.into_any(),
            Choices::Ready(items) => {
                let options = items
                    .iter()
                    .map(|(id, name)| {
                        view! { <wa-option value=id.to_string()>{name.clone()}</wa-option> }
                    })
                    .collect_view();
                view! {
                    <wa-select
                        label=label
                        prop:value=move || selection.get().to_string()
                        on:change=move |ev| {
                            if let Ok(id) = control_value(&ev).parse::<i64>() {
                                selection.set(id);
                            }
                        }
                    >
                        {options}
                    </wa-select>
                }
                .into_any()
            }
        })
    }
}

#[component]
pub fn ImportPatchModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.import_patch_modal_open;
    let system_id = state.import_patch_system_id;

    let game_id = RwSignal::new(-1);
    let rom_id = RwSignal::new(-1);
    let games = RwSignal::new(Choices::Loading);
    let roms = RwSignal::new(Choices::Loading);
    let retry_games = Trigger::new();
    let retry_roms = Trigger::new();
    let selected = RwSignal::new(Option::<web_sys::File>::None);
    let uploading = RwSignal::new(false);
    let input_ref = NodeRef::<html::Input>::new();

    // Keep the chosen patch across retries, but never across dialog sessions.
    Effect::new(move |_| {
        if open.get() {
            selected.set(None);
            if let Some(input) = input_ref.get_untracked() {
                input.set_value("");
            }
        }
    });

    // A close, retry or change of target invalidates any outstanding request.
    // Only offer the games once the entire stream has succeeded.
    let games_generation = StoredValue::new(0u64);
    Effect::new(move |_| {
        retry_games.track();
        games_generation.update_value(|n| *n = n.wrapping_add(1));
        let generation = games_generation.get_value();
        game_id.set(-1);
        games.set(Choices::Loading);
        let sid = system_id.get();
        if !open.get() || sid < 0 {
            return;
        }
        spawn_local(async move {
            let mut items = Vec::new();
            let success = stream_games(state.notifier, sid, |chunk| {
                if games_generation.get_value() != generation {
                    return ControlFlow::Break(());
                }
                items.extend(chunk.into_iter().map(|game| (game.id, game.name)));
                ControlFlow::Continue(())
            })
            .await;
            if games_generation.get_value() == generation {
                games.set(if success {
                    Choices::Ready(items)
                } else {
                    Choices::Failed
                });
            }
        });
    });

    let roms_generation = StoredValue::new(0u64);
    Effect::new(move |_| {
        retry_roms.track();
        roms_generation.update_value(|n| *n = n.wrapping_add(1));
        let generation = roms_generation.get_value();
        rom_id.set(-1);
        roms.set(Choices::Loading);
        let gid = game_id.get();
        let sid = system_id.get();
        if !open.get() || gid < 0 || sid < 0 {
            return;
        }
        spawn_local(async move {
            let result = fetch_roms(state.notifier, gid, sid).await;
            if roms_generation.get_value() == generation {
                roms.set(match result {
                    Some(rows) => {
                        Choices::Ready(rows.into_iter().map(|rom| (rom.id, rom.name)).collect())
                    }
                    None => Choices::Failed,
                });
            }
        });
    });

    let do_import = move || {
        let Some(file) = selected.get_untracked() else {
            return;
        };
        let rid = rom_id.get_untracked();
        if rid < 0 {
            return;
        }
        uploading.set(true);
        spawn_local(async move {
            let form = FormData::new().unwrap();
            let _ = form.append_with_blob_and_filename("file", &file, &file.name());
            let _ = form.append_with_str("rom", &rid.to_string());
            // The import itself reports progress over SSE; this only covers
            // failures to hand the upload over in the first place.
            let outcome = match Request::post(PATCHES_ENDPOINT).body(form) {
                Ok(request) => match request.send().await {
                    Ok(response) if response.ok() => Ok(()),
                    Ok(response) => Err(format!("the server returned {}", response.status())),
                    Err(e) => Err(e.to_string()),
                },
                Err(e) => Err(e.to_string()),
            };
            uploading.set(false);

            match outcome {
                Ok(()) => {
                    selected.set(None);
                    if let Some(input) = input_ref.get_untracked() {
                        input.set_value("");
                    }
                    open.set(false);
                }
                // Leave the dialog open with the file still selected so the
                // upload can simply be retried.
                Err(e) => report_error(state.notifier, "Importing the patch", &e),
            }
        });
    };

    view! {
        <Modal open=open title=Signal::derive(|| "Import a patch".to_string()) size="sm">
            <div class="wa-stack wa-gap-m">
                <PatchSelect
                    label="Game" choices=games selection=game_id retry=retry_games
                    error="Could not load all games." empty="This system has no games."
                />
                <Show when=move || game_id.get() != -1>
                    <PatchSelect
                        label="ROM" choices=roms selection=rom_id retry=retry_roms
                        error="Could not load ROMs." empty="This game has no ROMs."
                    />
                </Show>

                <Dropzone
                    icon="puzzle-piece"
                    hint="BPS, IPS or xdelta patch, or alloy recipe (TOML or ZIP with its folder)"
                    selected=selected
                    input_ref=input_ref
                />
            </div>

            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                Cancel
            </wa-button>
            <wa-button
                slot="footer"
                variant="brand"
                appearance="filled"
                prop:disabled=move || selected.get().is_none() || rom_id.get() < 1 || uploading.get()
                prop:loading=move || uploading.get()
                on:click=move |_| do_import()
            >
                Import
            </wa-button>
        </Modal>
    }
}
