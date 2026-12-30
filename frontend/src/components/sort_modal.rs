//! Sort dialog: where each file would go and which rule says so, before
//! anything moves.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{fetch_sort_plan, sort_roms};
use crate::components::purge_rom_modal::count;
use crate::model::{PlannedMove, SharedRelease, SortDestination, SortPlan};
use crate::state::AppState;
use crate::ui::{Modal, control_value};

/// How many releases a destination draws. The filter reaches the others.
const DRAWN: usize = 100;

/// The files of one release that go to one destination for one reason.
#[derive(Clone, PartialEq)]
struct Release {
    system: String,
    name: String,
    why: String,
    restored: bool,
    /// The other releases some of them are of.
    shared_with: Vec<SharedRelease>,
    moves: Vec<PlannedMove>,
}

/// The releases going to `destination` whose name holds `needle`.
fn releases(plan: &SortPlan, destination: SortDestination, needle: &str) -> Vec<Release> {
    let needle = needle.to_lowercase();
    let mut releases: Vec<Release> = vec![];
    for system in &plan.systems {
        // a release's files are not next to each other: they are in the order
        // of their paths
        let mut indices = std::collections::HashMap::new();
        for file in &system.moves {
            let mut names = std::iter::once(&file.release)
                .chain(file.shared_with.iter().map(|shared| &shared.name));
            if file.destination != destination
                || !names.any(|name| name.to_lowercase().contains(&needle))
            {
                continue;
            }
            let index = *indices.entry(&file.release).or_insert(releases.len());
            if index == releases.len() {
                releases.push(Release {
                    system: system.name.clone(),
                    name: file.release.clone(),
                    why: file.why.clone(),
                    restored: file.restored,
                    shared_with: vec![],
                    moves: vec![],
                });
            }
            let release = &mut releases[index];
            for shared in &file.shared_with {
                if !release.shared_with.contains(shared) {
                    release.shared_with.push(shared.clone());
                }
            }
            release.moves.push(file.clone());
        }
    }
    releases
}

/// `edit_preferences` opens the settings of a system, or the global ones.
#[component]
pub fn SortModal(edit_preferences: Callback<Option<i64>>) -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.sort_modal_open;
    let system_id = state.sort_modal_system_id;

    // Nothing while the server decides, then the plan or why there is none.
    let plan = RwSignal::new(Option::<Result<SortPlan, String>>::None);
    let search = RwSignal::new(String::new());
    let applying = RwSignal::new(false);
    let generation = StoredValue::new(0u64);

    let review = move || {
        plan.set(None);
        search.set(String::new());
        generation.update_value(|generation| *generation += 1);
        let current = generation.get_value();
        spawn_local(async move {
            let found = fetch_sort_plan(system_id.get_untracked()).await;
            // the dialog may have been opened for another system since
            if generation.get_value() == current {
                plan.set(Some(found));
            }
        });
    };
    Effect::new(move |_| {
        if open.get() {
            untrack(review);
        }
    });

    let ready = Memo::new(move |_| plan.with(|plan| plan.clone().and_then(Result::ok)));
    // Files going to 1G1R, system folders and Trash, those leaving the Trash,
    // and those that stay.
    let totals = Memo::new(move |_| {
        ready.with(|plan| {
            let systems = plan.iter().flat_map(|plan| &plan.systems);
            let moves = systems.clone().flat_map(|system| &system.moves);
            let to = |destination| {
                moves
                    .clone()
                    .filter(|file| file.destination == destination)
                    .count()
            };
            let unchanged: i64 = systems.map(|system| system.unchanged).sum();
            (
                to(SortDestination::OneRegion),
                to(SortDestination::System),
                to(SortDestination::Trash),
                moves.clone().filter(|file| file.restored).count(),
                unchanged as usize,
            )
        })
    });
    let moving = move || {
        let (one_region, system, trash, ..) = totals.get();
        one_region + system + trash
    };
    let copying = move || {
        ready.with(|plan| {
            let systems = plan.iter().flat_map(|plan| &plan.systems);
            systems
                .flat_map(|system| &system.moves)
                .filter(|file| file.copy)
                .count()
        })
    };
    let scope = move || {
        ready.with(|plan| {
            let systems = plan.as_ref().map_or(&[][..], |plan| &plan.systems);
            match (system_id.get(), systems) {
                (Some(_), [system]) => system.name.clone(),
                (None, systems) => format!("All {} systems", systems.len()),
                _ => String::new(),
            }
        })
    };
    let to_trash = move || totals.get().2 > 0;
    // what applying changes besides files
    let changed_games = move || {
        ready.with(|plan| {
            let systems = plan.iter().flat_map(|plan| &plan.systems);
            systems.map(|system| system.changed_games).sum::<usize>()
        })
    };
    let clone_stubs = move || {
        ready.with(|plan| {
            let mut systems = plan.iter().flat_map(|plan| &plan.systems);
            systems.any(|system| system.clone_stubs)
        })
    };
    let nothing = move || moving() == 0 && changed_games() == 0 && !clone_stubs();

    let apply = move || {
        let Some(fingerprint) =
            ready.with_untracked(|plan| Some(plan.as_ref()?.fingerprint.clone()))
        else {
            return;
        };
        applying.set(true);
        spawn_local(async move {
            let outcome = sort_roms(state, system_id.get_untracked(), fingerprint).await;
            applying.set(false);
            // on failure the helper has said so, and the review stays
            if outcome.is_ok() {
                open.set(false);
            }
        });
    };

    view! {
        <Modal open=open title=Signal::derive(|| "Review sort".to_string())>
            {move || match plan.get() {
                None => view! {
                    <div class="empty-state"><wa-spinner></wa-spinner> "Working out where files go…"</div>
                }.into_any(),
                Some(Err(error)) => view! {
                    <div class="empty-state" role="alert">
                        {format!("Could not review the sort: {error}")}
                        <wa-button size="small" on:click=move |_| review()>Retry</wa-button>
                    </div>
                }.into_any(),
                Some(Ok(_)) => view! {
                    <div class="wa-stack wa-gap-m">
                        <strong>{scope}</strong>
                        <dl class="sort-totals">
                            {[
                                ("1G1R", 0), ("System folder", 1), ("Trash", 2), ("Restored from Trash", 3), ("Unchanged", 4),
                            ].map(|(label, index)| {
                                let value = move || {
                                    let (one_region, system, trash, restored, unchanged) = totals.get();
                                    [one_region, system, trash, restored, unchanged][index]
                                };
                                view! { <div><dt>{label}</dt><dd>{value}</dd></div> }
                            }).collect_view()}
                        </dl>
                        <Show when=to_trash>
                            <p>
                                "Files in Trash stay on disk until you empty it with Purge ROM files. To bring one back before that, change the preference that sent it there and sort again."
                            </p>
                        </Show>
                        <Show when=move || { changed_games() > 0 }>
                            <p>
                                {move || format!(
                                    "Applying changes whether {} kept, wanted or ignored.",
                                    match changed_games() {
                                        1 => "1 game is".to_owned(),
                                        games => format!("{} are", count(games, "game")),
                                    },
                                )}
                            </p>
                        </Show>
                        <Show when=clone_stubs>
                            <p>
                                "The empty ZIPs that list the clones of merged arcade sets are written or removed to match."
                            </p>
                        </Show>
                        <Show
                            when=move || { moving() > 0 }
                            fallback=|| view! { <p>"Every file is where your preferences put it. Nothing to move."</p> }
                        >
                            <wa-input
                                type="search"
                                label="Find a title"
                                with-clear=""
                                prop:value=move || search.get()
                                on:input=move |ev| search.set(control_value(&ev))
                            ></wa-input>
                            <div class="purge-list wa-stack wa-gap-m" tabindex="0" role="region" aria-label="Files to move">
                                {move || {
                                    let groups = ready.with(|plan| search.with(|needle| {
                                        let plan = plan.as_ref()?;
                                        let groups = SortDestination::ALL.map(|to| (to, releases(plan, to, needle)));
                                        Some(groups)
                                    }));
                                    let groups: Vec<_> = groups
                                        .into_iter()
                                        .flatten()
                                        .filter(|(_, releases)| !releases.is_empty())
                                        .collect();
                                    if groups.is_empty() {
                                        return view! { <p>"No title to move holds that text."</p> }.into_any();
                                    }
                                    let several = system_id.get().is_none();
                                    groups
                                        .into_iter()
                                        .map(|(to, releases)| destination_view(to, releases, several))
                                        .collect_view()
                                        .into_any()
                                }}
                            </div>
                            <small class="wa-color-text-quiet">
                                "A file whose new place another file has stays where it is. If your library or preferences change before you apply, nothing moves."
                            </small>
                        </Show>
                    </div>
                }.into_any(),
            }}

            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                Cancel
            </wa-button>
            <wa-button
                slot="footer"
                on:click=move |_| {
                    open.set(false);
                    edit_preferences.run(system_id.get_untracked());
                }
            >
                <wa-icon slot="start" name="sliders"></wa-icon>
                Edit preferences
            </wa-button>
            <wa-button
                slot="footer"
                variant="brand"
                appearance="filled"
                prop:disabled=move || nothing() || applying.get()
                prop:loading=move || applying.get()
                on:click=move |_| apply()
            >
                {move || match (moving(), copying()) {
                    (0, _) => "Apply".to_owned(),
                    (files, 0) => format!("Move {}", count(files, "file")),
                    (files, copies) if files == copies => format!("Copy {}", count(copies, "file")),
                    (files, copies) => format!("Move {}, copy {copies}", count(files - copies, "file")),
                }}
            </wa-button>
        </Modal>
    }
}

/// What goes to one destination, a title at a time.
fn destination_view(
    destination: SortDestination,
    releases: Vec<Release>,
    several_systems: bool,
) -> impl IntoView {
    let files: usize = releases.iter().map(|release| release.moves.len()).sum();
    let hidden = releases.len().saturating_sub(DRAWN);
    let releases = releases
        .into_iter()
        .take(DRAWN)
        .map(|release| {
            let system = several_systems.then_some(release.system);
            let moves = release.moves.into_iter().map(|file| {
                view! { <li><code>{file.from}</code> " → " <code>{file.to}</code>{file.copy.then_some(" (copy)")}</li> }
            });
            view! {
                <details class="sort-release">
                    <summary>
                        {release.name}
                        {release.restored.then_some(" · Restored")}
                        {system.map(|system| view! { <small class="wa-color-text-quiet">{system}</small> })}
                    </summary>
                    <dl>
                        <dt>"Why"</dt>
                        <dd>{release.why}</dd>
                        {(!release.shared_with.is_empty()).then(|| {
                            let shared = release.shared_with.into_iter().map(|shared| {
                                view! { <li>{shared.name} ": " {shared.why}</li> }
                            });
                            view! {
                                <dt>"Shared with"</dt>
                                <dd><ul>{shared.collect_view()}</ul></dd>
                            }
                        })}
                        <dt>"Destination"</dt>
                        <dd><ul>{moves.collect_view()}</ul></dd>
                    </dl>
                </details>
            }
        })
        .collect_view();
    view! {
        <section class="wa-stack wa-gap-2xs">
            <div class="purge-group-heading">{format!("{} · {}", destination.label(), count(files, "file"))}</div>
            {releases}
            {(hidden > 0).then(|| format!("and {hidden} more titles: search to list them"))}
        </section>
    }
}
