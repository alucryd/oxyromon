//! Convert dialog: from which formats to which, and what that replaces.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{convert_roms, fetch_conversion_plan};
use crate::model::{ConversionPlan, ConversionTarget};
use crate::state::AppState;
use crate::ui::locale;
use crate::ui::{Modal, control_value};

fn games(count: i64) -> String {
    format!("{count} game{}", if count == 1 { "" } else { "s" })
}

#[component]
pub fn ConvertRomModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.convert_rom_modal_open;
    let system_id = state.convert_rom_system_id;

    // Nothing while the server counts, then the plan or why there is none.
    let plan = RwSignal::new(Option::<Result<ConversionPlan, String>>::None);
    let format = RwSignal::new(String::new());
    let converting = RwSignal::new(false);

    let load = move || {
        plan.set(None);
        format.set(String::new());
        let id = system_id.get_untracked();
        spawn_local(async move {
            let found = fetch_conversion_plan(id).await;
            // the dialog may have been opened for another system since
            if system_id.get_untracked() == id {
                plan.set(Some(found));
            }
        });
    };
    Effect::new(move |_| {
        if open.get() {
            untrack(load);
        }
    });

    let target = Memo::new(move |_| {
        plan.with(|plan| {
            let plan = plan.as_ref()?.as_ref().ok()?;
            let is_chosen = |target: &&ConversionTarget| format.with(|f| *f == target.format);
            plan.targets.iter().find(is_chosen).cloned()
        })
    });
    let convertible = move || target.with(|t| t.as_ref().map_or(0, |t| t.convertible));

    let do_convert = move || {
        converting.set(true);
        spawn_local(async move {
            let id = system_id.get_untracked();
            let outcome = convert_roms(state, id, format.get_untracked()).await;
            converting.set(false);
            // On failure the helper already reported the error, and the
            // selection is left as it is so the attempt can be retried.
            if outcome.is_ok() {
                open.set(false);
            }
        });
    };

    let form = move |plan: ConversionPlan| {
        let current = plan
            .current
            .iter()
            .map(|count| format!("{} ({})", count.format, games(count.games)))
            .collect::<Vec<_>>()
            .join(", ");
        let options = plan
            .targets
            .iter()
            .map(|target| {
                let name = target.format.clone();
                let value = name.clone();
                view! {
                    <wa-option value=value prop:disabled=target.convertible == 0>
                        {name}
                    </wa-option>
                }
            })
            .collect_view();
        let ConversionPlan {
            directory,
            incomplete,
            largest,
            ..
        } = plan;
        let details = move || {
            let target = target.get()?;
            let ConversionTarget {
                already,
                unsupported,
                ..
            } = target;
            Some(view! {
                <dl class="sort-totals">
                    <div><dt>"Up to"</dt><dd>{games(target.convertible)} " to convert"</dd></div>
                    <div><dt>"Already " {target.format}</dt><dd>{games(already)}</dd></div>
                    <div><dt>"Skipped: not supported"</dt><dd>{games(unsupported)}</dd></div>
                    <div><dt>"Skipped: incomplete"</dt><dd>{games(incomplete)}</dd></div>
                </dl>
            })
        };
        view! {
            <div>
                <strong>{move || state.system_name(system_id.get())}</strong>
                <div>"Now: " {if current.is_empty() { "no complete game".to_owned() } else { current }}</div>
            </div>
            <wa-select
                label="Convert to"
                placeholder="Choose a format"
                prop:value=move || format.get()
                on:change=move |ev| format.set(control_value(&ev))
            >
                {options}
            </wa-select>
            {details}
            <ul>
                <li>"This changes your library: each converted file replaces its originals, which are deleted, in " <code>{directory}</code> "."</li>
                <li>"A converted file is checked first. If it does not match, it is deleted and the originals stay."</li>
                <li>"Games convert one at a time, so keep room for the largest, " <wa-format-bytes lang=locale() prop:value=largest as f64></wa-format-bytes> " now, in the library and in the temporary directory. It takes more once extracted."</li>
            </ul>
        }
    };

    view! {
        <Modal open=open title=Signal::derive(|| "Convert library files".to_string())>
            <div class="wa-stack wa-gap-m">
                {move || match plan.get() {
                    None => view! {
                        <div class="empty-state"><wa-spinner></wa-spinner> "Looking at the files…"</div>
                    }.into_any(),
                    Some(Err(error)) => view! {
                        <div class="empty-state" role="alert">
                            {format!("Could not look at the files: {error}")}
                            <wa-button size="small" on:click=move |_| load()>Retry</wa-button>
                        </div>
                    }.into_any(),
                    Some(Ok(plan)) => form(plan).into_any(),
                }}
                <small>
                    "Need files for a console or an emulator, with your library left alone? "
                    <wa-button
                        size="small"
                        appearance="outlined"
                        on:click=move |_| {
                            open.set(false);
                            state.open_export(system_id.get_untracked(), None);
                        }
                    >
                        "Export a copy…"
                    </wa-button>
                </small>
            </div>

            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                Cancel
            </wa-button>
            <wa-button
                slot="footer"
                variant="brand"
                appearance="filled"
                prop:disabled=move || converting.get() || convertible() == 0
                prop:loading=move || converting.get()
                on:click=move |_| do_convert()
            >
                {move || match convertible() {
                    0 => "Convert library files".to_owned(),
                    count => format!("Convert up to {} to {}", games(count), format.get()),
                }}
            </wa-button>
        </Modal>
    }
}
