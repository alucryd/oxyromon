//! Import ROM dialog: upload files, or hand the server a URL to fetch.

use gloo_net::http::Request;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use web_sys::{File, FormData};

use crate::api::report_error;
use crate::state::AppState;
use crate::ui::locale;
use crate::ui::{FileTarget, Modal, control_value};

/// Where the server accepts a ROM to import, by upload or by URL.
pub const ROMS_ENDPOINT: &str = "/roms";

/// The value of the option that searches every system.
const ALL_SYSTEMS: &str = "all";

#[derive(Clone, PartialEq, Eq, Hash)]
enum Upload {
    Waiting,
    Sending,
    Failed(String),
}

/// A file to upload. It leaves the queue once the server has it.
#[derive(Clone, PartialEq)]
struct Queued {
    id: usize,
    file: File,
    upload: Upload,
}

/// What each file is matched against, and how.
#[derive(Clone)]
struct Scope {
    system: Option<String>,
    unattended: String,
}

/// Hand the server a file or a link. The import itself reports over SSE: this
/// only fails when there is no job to follow.
async fn send(file: Option<&File>, link: &str, scope: &Scope) -> Result<(), String> {
    let form = FormData::new().unwrap();
    // The server reads the fields in any order.
    match file {
        Some(file) => form.append_with_blob_and_filename("file", file, &file.name()),
        None => form.append_with_str("url", link),
    }
    .and_then(|()| match &scope.system {
        Some(system) => form.append_with_str("system", system),
        None => Ok(()),
    })
    .and_then(|()| form.append_with_str("unattended", &scope.unattended))
    .map_err(|e| format!("{e:?}"))?;
    let request = Request::post(ROMS_ENDPOINT)
        .body(form)
        .map_err(|e| e.to_string())?;
    let response = request.send().await.map_err(|e| e.to_string())?;
    match response.ok() {
        true => Ok(()),
        false => Err(format!("the server returned {}", response.status())),
    }
}

#[component]
pub fn ImportRomModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.import_rom_modal_open;
    let system_id = state.import_rom_system_id;

    let importing = RwSignal::new(false);
    let queue = RwSignal::new(Vec::<Queued>::new());
    let next_id = StoredValue::new(0);
    let url = RwSignal::new(String::new());
    let unattended = RwSignal::new("first".to_string());
    let input_ref = NodeRef::<html::Input>::new();

    // Files and a URL are alternatives, so picking one drops the other rather
    // than leaving the dialog in a state where it is unclear which will be used.
    let choose = Callback::new(move |files: Vec<File>| {
        if files.is_empty() {
            return;
        }
        url.set(String::new());
        queue.update(|queue| {
            for file in files {
                let id = next_id.get_value();
                next_id.set_value(id + 1);
                let upload = Upload::Waiting;
                queue.push(Queued { id, file, upload });
            }
        });
        // so that a file taken off the queue can be picked again
        if let Some(input) = input_ref.get_untracked() {
            input.set_value("");
        }
    });
    let set_upload = move |id: usize, upload: Upload| {
        queue.update(|queue| {
            if let Some(queued) = queue.iter_mut().find(|queued| queued.id == id) {
                queued.upload = upload;
            }
        });
    };
    let remove = move |id: usize| queue.update(|queue| queue.retain(|queued| queued.id != id));

    // The files of `ids`, one after the other, or the link when there are none.
    let do_import = move |ids: Vec<usize>| {
        let link = url.get_untracked().trim().to_string();
        if importing.get_untracked() || (ids.is_empty() && link.is_empty()) {
            return;
        }
        let system = system_id.get_untracked().map(|id| {
            state.systems.with_untracked(|systems| {
                let system = systems.iter().find(|system| system.id == id);
                system.map(|system| system.name.clone())
            })
        });
        // one deleted since must not widen the search to them all: it stays picked,
        // so that no retry does either
        if system == Some(None) {
            let error = "The system to match against was deleted. Choose another one";
            report_error(state.notifier, "Importing the ROM file", error);
            return;
        }
        let system = system.flatten();
        let unattended = unattended.get_untracked();
        let scope = Scope { system, unattended };
        importing.set(true);
        spawn_local(async move {
            if ids.is_empty() {
                match send(None, &link, &scope).await {
                    Ok(()) => url.set(String::new()),
                    Err(e) => report_error(state.notifier, "Importing the ROM file", &e),
                }
            }
            for id in ids {
                // it may have been taken off the queue since
                let Some(file) = queue.with_untracked(|queue| {
                    let queued = queue.iter().find(|queued| queued.id == id);
                    queued.map(|queued| queued.file.clone())
                }) else {
                    continue;
                };
                set_upload(id, Upload::Sending);
                match send(Some(&file), "", &scope).await {
                    Ok(()) => remove(id),
                    Err(e) => {
                        // the dialog says so itself, unless it was closed
                        if !open.get_untracked() {
                            let action = format!("Uploading {}", file.name());
                            report_error(state.notifier, &action, &e);
                        }
                        set_upload(id, Upload::Failed(e));
                    }
                }
            }
            importing.set(false);
            // What is left can be sent again, as it is.
            if queue.with_untracked(Vec::is_empty) && url.with_untracked(String::is_empty) {
                open.set(false);
            }
        });
    };
    let queued_ids =
        move || queue.with_untracked(|queue| queue.iter().map(|queued| queued.id).collect());

    let ready = move || !queue.with(Vec::is_empty) || !url.get().trim().is_empty();
    let summary = move || {
        queue.with(|queue| {
            let failed = queue
                .iter()
                .filter(|queued| matches!(queued.upload, Upload::Failed(_)))
                .count();
            let files = match queue.len() {
                1 => "1 file to upload".to_owned(),
                count => format!("{count} files to upload"),
            };
            match failed {
                0 => files,
                failed => format!("{files}, {failed} failed"),
            }
        })
    };
    let import_dat = move || {
        open.set(false);
        state.import_dat_modal_open.set(true);
    };
    let system_value = move || {
        system_id
            .get()
            .map_or_else(|| ALL_SYSTEMS.to_owned(), |id| id.to_string())
    };
    let is_custom = Memo::new(move |_| {
        let id = system_id.get();
        state.systems.with(|systems| {
            systems
                .iter()
                .any(|system| Some(system.id) == id && system.custom)
        })
    });
    let system_hint = move || match system_id.get() {
        Some(_) if is_custom.get() => {
            "This is a custom system: files it does not know are added as new games."
        }
        Some(_) => "Only files whose size and hash are in this system's DAT are added.",
        None => {
            "Every DAT is searched. A headered NES, Famicom Disk System, Atari 7800 or Atari Lynx dump only matches once you pick its system."
        }
    };

    view! {
        <Modal open=open title=Signal::derive(|| "Import ROMs".to_string()) size="sm">
            <Show when=move || !state.systems.with(Vec::is_empty)
                fallback=move || view! {
                    <div class="wa-stack wa-gap-m">
                        <p>"There are no systems to match against yet. Import a DAT first: it lists the games and file hashes oxyROMon looks for."</p>
                        <wa-button
                            variant="brand"
                            on:click=move |_| import_dat()
                        >
                            Import a DAT
                        </wa-button>
                    </div>
                }
            >
            <div class="wa-stack wa-gap-m">
                <wa-select
                    label="Match against"
                    hint=system_hint
                    prop:value=system_value
                    on:change=move |ev| system_id.set(control_value(&ev).parse().ok())
                >
                    <wa-option value=ALL_SYSTEMS>Search all systems</wa-option>
                    <For each=move || state.systems.get() key=|system| system.id let:system>
                        <wa-option value=system.id.to_string()>{system.name.clone()}</wa-option>
                    </For>
                </wa-select>
                <wa-button size="small" appearance="plain" on:click=move |_| import_dat()>
                    "System not listed? Import its DAT"
                </wa-button>

                <FileTarget icon="upload" multiple=true choose=choose input_ref=input_ref>
                    <span>Click or drop files here</span>
                </FileTarget>

                <Show when=move || !queue.with(Vec::is_empty)>
                    <div class="wa-stack wa-gap-2xs">
                        <small role="status">{summary}</small>
                        <ul class="upload-queue wa-stack wa-gap-2xs">
                            <For each=move || queue.get() key=|queued| (queued.id, queued.upload.clone()) let:queued>
                                <QueuedFile
                                    queued=queued
                                    busy=importing
                                    retry=Callback::new(move |id| do_import(vec![id]))
                                    remove=Callback::new(remove)
                                />
                            </For>
                        </ul>
                    </div>
                </Show>

                <small class="wa-color-text-quiet">
                    "A disc game needs its sheet and every track: add the CUE or GDI and all its BINs, together or later. An archive holding one whole game stays packed, any other is extracted. Files are then converted if their system has a preferred format."
                </small>

                <wa-divider></wa-divider>

                <wa-input
                    type="url"
                    label="From a URL"
                    placeholder="https://example.com/game.zip"
                    hint="The server downloads the file itself."
                    prop:value=move || url.get()
                    prop:disabled=move || importing.get()
                    on:input=move |ev| {
                        let value = control_value(&ev);
                        if !value.is_empty() {
                            queue.set(Vec::new());
                        }
                        url.set(value);
                    }
                ></wa-input>

                <wa-select
                    label="If a file matches several games"
                    hint="The same bytes can be in several games or systems."
                    prop:value=move || unattended.get()
                    on:change=move |ev| {
                        let chosen = control_value(&ev);
                        unattended.set(chosen);
                    }
                >
                    <wa-option value="first">Pick the closest name</wa-option>
                    <wa-option value="skip">Skip ambiguous files</wa-option>
                </wa-select>
            </div>
            </Show>

            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                Cancel
            </wa-button>
            <wa-button
                slot="footer"
                variant="brand"
                appearance="filled"
                prop:disabled=move || !ready() || importing.get() || state.systems.with(Vec::is_empty)
                prop:loading=move || importing.get()
                on:click=move |_| do_import(queued_ids())
            >
                Import
            </wa-button>
        </Modal>
    }
}

/// A file of the queue: its size, or what became of its upload, and what can
/// be done about it.
#[component]
fn QueuedFile(
    queued: Queued,
    busy: RwSignal<bool>,
    retry: Callback<usize>,
    remove: Callback<usize>,
) -> impl IntoView {
    let Queued { id, file, upload } = queued;
    let name = file.name();
    let status = match &upload {
        Upload::Waiting => {
            view! { <wa-format-bytes lang=locale() prop:value=file.size()></wa-format-bytes> }
                .into_any()
        }
        Upload::Sending => "Uploading…".into_any(),
        Upload::Failed(reason) => format!("Upload failed: {reason}").into_any(),
    };
    let failed = matches!(upload, Upload::Failed(_));
    let sending = upload == Upload::Sending;
    view! {
        <li class="wa-split wa-gap-s">
            <div class="wa-stack wa-gap-0">
                <span class="upload-name">{name.clone()}</span>
                <small class=if failed { "upload-failed" } else { "wa-color-text-quiet" }>{status}</small>
            </div>
            <div class="wa-cluster wa-gap-2xs">
                {failed.then(|| view! {
                    <wa-button
                        size="small"
                        aria-label=format!("Retry {name}")
                        prop:disabled=move || busy.get()
                        on:click=move |_| retry.run(id)
                    >
                        Retry
                    </wa-button>
                })}
                {(!sending).then(|| view! {
                    <button
                        class="plain-button icon-button"
                        aria-label=format!("Remove {name}")
                        title="Remove"
                        on:click=move |_| remove.run(id)
                    >
                        <wa-icon name="xmark"></wa-icon>
                    </button>
                })}
            </div>
        </li>
    }
}
