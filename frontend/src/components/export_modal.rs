//! Export dialog: the command that writes a copy elsewhere, which the web UI
//! does not run itself.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{fetch_export_command, fetch_export_formats};
use crate::state::AppState;
use crate::ui::{Modal, control_value};

#[component]
pub fn ExportModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.export_modal_open;
    let target = state.export_modal_target;

    let formats = RwSignal::new(Ok::<_, String>(Vec::<String>::new()));
    let format = RwSignal::new("ORIGINAL".to_string());
    let directory = RwSignal::new(String::new());
    let shell = RwSignal::new("POSIX".to_string());
    let command = RwSignal::new(Option::<Result<String, String>>::None);

    let formats_generation = StoredValue::new(0u64);
    Effect::new(move |_| {
        let Some((system_id, _)) = target.get().filter(|_| open.get()) else {
            return;
        };
        format.set("ORIGINAL".to_string());
        formats.set(Ok(Vec::new()));
        formats_generation.update_value(|generation| *generation += 1);
        let current = formats_generation.get_value();
        spawn_local(async move {
            let found = fetch_export_formats(system_id).await;
            if formats_generation.get_value() == current {
                formats.set(found);
            }
        });
    });
    // The command as it stands: quoting is the server's, which tests it.
    let generation = StoredValue::new(0u64);
    Effect::new(move |_| {
        let Some((system_id, game)) = target.get().filter(|_| open.get()) else {
            return;
        };
        let directory = match directory.get() {
            directory if directory.is_empty() => "/path/to/destination".to_owned(),
            directory => directory,
        };
        let (format, shell) = (format.get(), shell.get());
        generation.update_value(|generation| *generation += 1);
        let current = generation.get_value();
        command.set(None);
        spawn_local(async move {
            let game_id = game.map(|(id, _)| id);
            let found = fetch_export_command(system_id, game_id, format, directory, shell).await;
            if generation.get_value() == current {
                command.set(Some(found));
            }
        });
    });

    let scope = move || {
        target.get().map(|(system_id, game)| {
            let system = state.system_name(system_id);
            match game {
                Some((_, game)) => format!("{game} · {system}"),
                None => format!("Every complete game of {system}"),
            }
        })
    };

    view! {
        <Modal open=open title=Signal::derive(|| "Export a copy".to_string())>
            <div class="wa-stack wa-gap-m">
                <strong>{scope}</strong>
                <p>
                    "An export writes copies to another folder and leaves your library as it is. The web UI can't run it yet: paste this command in a terminal on the computer oxyROMon runs on, with the same data directory."
                </p>
                <wa-select
                    label="Format"
                    prop:value=move || format.get()
                    on:change=move |ev| format.set(control_value(&ev))
                >
                    {move || formats
                        .get()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|format| view! { <wa-option value=format.clone()>{format.clone()}</wa-option> })
                        .collect_view()}
                </wa-select>
                {move || formats.get().err().map(|error| view! {
                    <p role="alert">{format!("The formats could not be listed: {error}")}</p>
                })}
                <wa-input
                    label="Destination folder"
                    hint="It must exist on that computer."
                    placeholder="/path/to/destination"
                    prop:value=move || directory.get()
                    on:input=move |ev| directory.set(control_value(&ev))
                ></wa-input>
                <wa-select
                    label="Terminal"
                    prop:value=move || shell.get()
                    on:change=move |ev| shell.set(control_value(&ev))
                >
                    <wa-option value="POSIX">"Linux, macOS"</wa-option>
                    <wa-option value="POWER_SHELL">"Windows PowerShell"</wa-option>
                </wa-select>
                {move || match command.get() {
                    // holds its place, for the dialog not to jump at each key
                    None => view! { <div class="command"><code>"…"</code></div> }.into_any(),
                    Some(Ok(command)) => view! {
                        <div class="command">
                            <code>{command.clone()}</code>
                            <wa-copy-button value=command copy-label="Copy the command"></wa-copy-button>
                        </div>
                    }.into_any(),
                    Some(Err(error)) => view! { <p role="alert">{error}</p> }.into_any(),
                }}
                <small>
                    "To fetch one file just as it is stored, open it in Files on disk and choose Download stored file."
                </small>
            </div>
            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                Close
            </wa-button>
        </Modal>
    }
}
