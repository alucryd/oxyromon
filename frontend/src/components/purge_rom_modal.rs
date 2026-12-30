//! Purge ROM files dialog: pick which categories to clean up, then review
//! every file and record that would go before confirming.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{fetch_purge_plan, get_raw_settings, purge_roms, report_error};
use crate::model::{PurgeCandidate, PurgePlan, PurgeReason, PurgeSelection};
use crate::state::{AppState, ROM_DIRECTORY_KEY};
use crate::ui::locale;
use crate::ui::{Modal, control_checked, control_value};

/// How many files a group draws. The filter reaches the others.
const DRAWN: usize = 200;

/// "1 file", "14 files"
pub(crate) fn count(number: usize, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

/// The candidates of one reason in one ROM directory.
#[derive(Clone, PartialEq)]
struct Group {
    reason: PurgeReason,
    root: String,
    files: Vec<PurgeCandidate>,
    count: usize,
    size: i64,
}

/// The candidates whose path holds `needle`, by reason, then ROM directory.
fn groups(plan: &PurgePlan, needle: &str) -> Vec<Group> {
    let needle = needle.to_lowercase();
    let mut groups: Vec<Group> = vec![];
    for file in &plan.candidates {
        if !needle.is_empty() && !file.path.to_lowercase().contains(&needle) {
            continue;
        }
        let found = groups
            .iter()
            .position(|group| group.reason == file.reason && group.root == file.root);
        let index = found.unwrap_or_else(|| {
            groups.push(Group {
                reason: file.reason,
                root: file.root.clone(),
                files: vec![],
                count: 0,
                size: 0,
            });
            groups.len() - 1
        });
        let group = &mut groups[index];
        group.count += 1;
        group.size = group.size.saturating_add(file.size);
        if group.files.len() < DRAWN {
            group.files.push(file.clone());
        }
    }
    groups
}

#[component]
pub fn PurgeRomModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.purge_rom_modal_open;

    let selection = RwSignal::new(PurgeSelection::default());
    let plan = RwSignal::new(Option::<PurgePlan>::None);
    let search = RwSignal::new(String::new());
    let foreign_checked = RwSignal::new(false);
    let busy = RwSignal::new(false);
    // Whether the purge confirmed here is under way: until the server says it
    // ended, not only that it queued it.
    let purging = RwSignal::new(false);
    let error = RwSignal::new(Option::<String>::None);
    let rom_directory = RwSignal::new(String::new());

    // The setting has no value until the server first needs the directory.
    let searched = move || match rom_directory.get() {
        directory if directory.is_empty() => "the ROM directory".into_any(),
        directory => view! { <code class="purge-root">{directory}</code> }.into_any(),
    };

    // What an earlier opening asked for must not land in this one.
    let opening = StoredValue::new(0u64);
    // Every opening starts with nothing selected, however the last one ended.
    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        selection.set(PurgeSelection::default());
        plan.set(None);
        busy.set(false);
        purging.set(false);
        error.set(None);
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

    Effect::new(move |_| {
        if state.purging_roms.get() || !purging.get_untracked() {
            return;
        }
        purging.set(false);
        busy.set(false);
        match state.purge_roms_error.get_untracked() {
            // What was reviewed is out of date, whatever went before the failure.
            Some(e) => {
                plan.set(None);
                error.set(Some(e));
            }
            None => open.set(false),
        }
    });

    // The files that go, the records that do, and whether some are untracked.
    let totals = Memo::new(move |_| {
        plan.with(|plan| {
            let candidates = plan.iter().flat_map(|plan| &plan.candidates);
            let of = |reason| {
                candidates
                    .clone()
                    .filter(|file| file.reason == reason)
                    .count()
            };
            let records = of(PurgeReason::Missing);
            (
                candidates.clone().count() - records,
                records,
                of(PurgeReason::Foreign),
            )
        })
    });
    let has_foreign = move || totals.with(|(_, _, foreign)| *foreign > 0);
    let variant = move || match totals.get() {
        (0, ..) => "brand",
        _ => "danger",
    };
    let shown = Memo::new(move |_| {
        plan.with(|plan| {
            plan.as_ref()
                .map(|plan| search.with(|needle| groups(plan, needle)))
                .unwrap_or_default()
        })
    });

    let review = move || {
        busy.set(true);
        error.set(None);
        let current = opening.get_value();
        spawn_local(async move {
            let found = fetch_purge_plan(selection.get_untracked()).await;
            if opening.get_value() != current {
                return;
            }
            busy.set(false);
            match found {
                Ok(found) => {
                    search.set(String::new());
                    foreign_checked.set(false);
                    plan.set(Some(found));
                }
                Err(e) => report_error(state.notifier, "Listing the files to purge", &e),
            }
        });
    };
    let purge = move || {
        let Some(fingerprint) = plan.with_untracked(|plan| {
            let plan = plan.as_ref()?;
            Some(plan.fingerprint.clone())
        }) else {
            return;
        };
        busy.set(true);
        purging.set(true);
        spawn_local(async move {
            // The effect above takes the outcome, a request that fails included.
            purge_roms(state, selection.get_untracked(), fingerprint)
                .await
                .ok();
        });
    };

    let choice = move |label: &'static str,
                       get: fn(&PurgeSelection) -> bool,
                       set: fn(&mut PurgeSelection, bool)| {
        view! {
            <wa-checkbox
                prop:checked=move || selection.with(get)
                prop:disabled=move || busy.get()
                on:change=move |ev| selection.update(|selection| set(selection, control_checked(&ev)))
            >
                {label}
            </wa-checkbox>
        }
    };

    view! {
        <Modal open=open title=Signal::derive(move || {
            if plan.with(Option::is_some) { "Review cleanup" } else { "Purge ROM files" }.to_string()
        })>
            <Show when=move || error.with(Option::is_some)>
                <wa-callout variant="danger" role="alert" style="margin-block-end: var(--wa-space-m)">
                    {move || error.get()}
                </wa-callout>
            </Show>
            <Show
                when=move || plan.with(Option::is_some)
                fallback=move || view! {
                    <div class="wa-stack wa-gap-m">
                        <div class="wa-stack wa-gap-s">
                            <div class="purge-group-heading">Clean up the database</div>
                            {choice(
                                "Forget files that are gone from disk",
                                |selection| selection.missing,
                                |selection, checked| selection.missing = checked,
                            )}
                        </div>
                        <div class="wa-stack wa-gap-s purge-danger">
                            <div class="purge-group-heading">Permanently delete tracked files</div>
                            {choice(
                                "Files no game uses, including files outside Trash",
                                |selection| selection.orphan,
                                |selection, checked| selection.orphan = checked,
                            )}
                            {choice(
                                "Files in the Trash folders",
                                |selection| selection.trash,
                                |selection, checked| selection.trash = checked,
                            )}
                        </div>
                        <div class="wa-stack wa-gap-s purge-danger">
                            <div class="purge-group-heading">Permanently delete everything else</div>
                            {choice(
                                "Every file oxyROMon doesn't track",
                                |selection| selection.foreign,
                                |selection, checked| selection.foreign = checked,
                            )}
                            <small>
                                "Searches all of "
                                {searched}
                                ", and finds saves, manuals and any other non-ROM file there."
                            </small>
                        </div>
                        <small class="wa-color-text-quiet">
                            "Any of these also deletes the Wii U update partitions no game uses any more. "
                            "You review the files before anything goes."
                        </small>
                    </div>
                }
            >
                <div class="wa-stack wa-gap-m">
                    <Show
                        when=move || plan.with(|plan| plan.as_ref().is_some_and(|plan| !plan.candidates.is_empty()))
                        fallback=|| view! { <p>"Nothing to clean up. No file or record matches what you chose."</p> }
                    >
                        <wa-input
                            type="search"
                            label="Find a file"
                            with-clear=""
                            prop:value=move || search.get()
                            on:input=move |ev| search.set(control_value(&ev))
                        ></wa-input>
                        <div class="purge-list wa-stack wa-gap-m" tabindex="0" role="region" aria-label="Files and records to purge">
                            {move || {
                                let groups = shown.get();
                                if groups.is_empty() {
                                    return view! { <p>"No path here holds that text."</p> }.into_any();
                                }
                                groups.into_iter().map(group_view).collect_view().into_any()
                            }}
                        </div>
                        <Show when=has_foreign>
                            <wa-checkbox
                                class="purge-danger"
                                prop:checked=move || foreign_checked.get()
                                prop:disabled=move || busy.get()
                                on:change=move |ev| foreign_checked.set(control_checked(&ev))
                            >
                                {move || format!("Also delete {} oxyROMon doesn't track", count(totals.get().2, "file"))}
                            </wa-checkbox>
                        </Show>
                        <small class="wa-color-text-quiet">
                            {move || if purging.get() {
                                "Purging. You can close this: it goes on, and a notification tells how it ended."
                            } else {
                                "Deleted files can't be restored. If any of them changes before you confirm, nothing is purged."
                            }}
                        </small>
                    </Show>
                </div>
            </Show>

            <Show when=move || plan.with(Option::is_some)>
                <wa-button
                    slot="footer"
                    appearance="plain"
                    prop:disabled=move || purging.get()
                    on:click=move |_| plan.set(None)
                >
                    Back
                </wa-button>
            </Show>
            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                {move || if purging.get() { "Close" } else { "Cancel" }}
            </wa-button>
            <Show
                when=move || plan.with(Option::is_some)
                fallback=move || view! {
                    <wa-button
                        slot="footer"
                        variant="brand"
                        appearance="filled"
                        prop:disabled=move || selection.get() == PurgeSelection::default() || busy.get()
                        prop:loading=move || busy.get()
                        on:click=move |_| review()
                    >
                        Review cleanup
                    </wa-button>
                }
            >
                <wa-button
                    slot="footer"
                    variant=variant
                    appearance="filled"
                    prop:disabled=move || {
                        let (files, records, foreign) = totals.get();
                        files + records == 0 || (foreign > 0 && !foreign_checked.get()) || busy.get()
                    }
                    prop:loading=move || busy.get()
                    on:click=move |_| purge()
                >
                    {move || match totals.get() {
                        (files, 0, _) => format!("Permanently delete {}", count(files, "file")),
                        (0, records, _) => format!("Forget {}", count(records, "record")),
                        (files, records, _) => format!(
                            "Permanently delete {}, forget {}",
                            count(files, "file"),
                            count(records, "record"),
                        ),
                    }}
                </wa-button>
            </Show>
        </Modal>
    }
}

fn group_view(group: Group) -> impl IntoView {
    let is_record = group.reason == PurgeReason::Missing;
    let hidden = group.count - group.files.len();
    let files = group
        .files
        .into_iter()
        .map(|file| {
            view! {
                <li>
                    <span>{file.path}</span>
                    <span>
                        {(!is_record).then(|| view! { <wa-format-bytes lang=locale() prop:value=file.size as f64></wa-format-bytes> })}
                    </span>
                </li>
            }
        })
        .collect_view();
    view! {
        <section>
            <div class="purge-group-heading">{group.reason.label()}</div>
            <small>
                <code class="purge-root">{group.root}</code>
                " · "
                {count(group.count, if is_record { "record" } else { "file" })}
                {(!is_record).then(|| view! { " · " <wa-format-bytes lang=locale() prop:value=group.size as f64></wa-format-bytes> })}
            </small>
            <ul>{files}</ul>
            {(hidden > 0).then(|| format!("and {hidden} more: search to list them"))}
        </section>
    }
}
