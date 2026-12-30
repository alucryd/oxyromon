//! The start of the settings: what to do with the releases of a title, as
//! goals over `REGIONS_ONE` and `REGIONS_ALL`, and what that does to a title of
//! the library. A goal chosen is only previewed until it is applied.

use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::JsValue;

use crate::api::{fetch_sort_preview, report_error, set_sort_regions};
use crate::model::{SortDestination, SortPreview, SortRegions};
use crate::state::AppState;
use crate::ui::{control_tags, control_value};

/// Stands for every region in `REGIONS_ALL`.
const ANY_REGION: &str = "ZZ";

#[derive(Clone, Copy, PartialEq)]
enum Goal {
    KeepAll,
    KeepAlternatives,
    TrashOthers,
    Custom,
}

impl Goal {
    const PRESETS: [Self; 3] = [Self::KeepAll, Self::KeepAlternatives, Self::TrashOthers];

    fn of(one: &[String], all: &[String]) -> Self {
        match (one, all) {
            ([], []) => Self::KeepAll,
            ([_, ..], []) => Self::TrashOthers,
            ([_, ..], [region]) if region == ANY_REGION => Self::KeepAlternatives,
            _ => Self::Custom,
        }
    }

    fn value(self) -> &'static str {
        match self {
            Self::KeepAll => "all",
            Self::KeepAlternatives => "alternatives",
            Self::TrashOthers => "trash",
            Self::Custom => "custom",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::KeepAll => "Keep all releases",
            Self::KeepAlternatives => "Pick one and keep alternatives",
            Self::TrashOthers => "Move unwanted releases to Trash",
            Self::Custom => "Custom rules",
        }
    }

    fn effect(self) -> &'static str {
        match self {
            Self::KeepAll => "Every release stays in the system folder.",
            Self::KeepAlternatives => {
                "The best release of each title (1G1R: one game, one region) goes to the 1G1R folder, the others stay in the system folder."
            }
            Self::TrashOthers => {
                "The best release of each title (1G1R: one game, one region) goes to the 1G1R folder, the others to Trash."
            }
            Self::Custom => "1G1R Regions and All Regions, below, as you set them.",
        }
    }

    /// What it sets the two lists to, picking from `regions`.
    fn regions(self, regions: Vec<String>) -> Option<SortRegions> {
        match self {
            Self::KeepAll => Some((vec![], vec![])),
            Self::KeepAlternatives => Some((regions, vec![ANY_REGION.to_owned()])),
            Self::TrashOthers => Some((regions, vec![])),
            Self::Custom => None,
        }
        .map(|(one, all)| SortRegions { one, all })
    }
}

fn listed(regions: &[String]) -> String {
    match regions {
        [] => "none".to_owned(),
        regions => regions.join(", "),
    }
}

#[component]
pub fn ReleaseGoals(
    system_id: RwSignal<Option<i64>>,
    one_regions: RwSignal<Vec<String>>,
    all_regions: RwSignal<Vec<String>>,
    /// How many times the settings were loaded: the two lists are the system's
    /// from the first on.
    loads: RwSignal<u32>,
    reload: Callback<()>,
    /// Turns `INFER_CLONES` on.
    infer_clones: Callback<()>,
) -> impl IntoView {
    let state = expect_context::<AppState>();

    let current =
        Memo::new(move |_| one_regions.with(|one| all_regions.with(|all| Goal::of(one, all))));
    // The goal chosen but not applied, and the regions it is to pick from.
    let chosen = RwSignal::new(Option::<Goal>::None);
    let draft = RwSignal::new(Vec::<String>::new());
    let picks = move || {
        matches!(
            chosen.get(),
            Some(Goal::KeepAlternatives | Goal::TrashOthers)
        )
    };
    let proposed = Memo::new(move |_| chosen.get()?.regions(draft.get()));

    let choose = move |value: String| {
        let goal = Goal::PRESETS.into_iter().find(|goal| goal.value() == value);
        draft.set(one_regions.get_untracked());
        chosen.set(goal.filter(|goal| *goal != current.get_untracked()));
    };

    let preview = RwSignal::new(Option::<Result<SortPreview, String>>::None);
    // the title first shown stays the example while preferences change
    let example_of = StoredValue::new(Option::<i64>::None);
    let generation = StoredValue::new(0u64);
    Effect::new(move |_| {
        let proposed = proposed.get();
        // any setting may change what the example shows, and reloads them all
        if loads.get() == 0 {
            return;
        }
        generation.update_value(|generation| *generation += 1);
        let request = generation.get_value();
        spawn_local(async move {
            let system_id = system_id.get_untracked();
            let found = fetch_sort_preview(system_id, example_of.get_value(), proposed).await;
            if generation.try_get_value() != Some(request) {
                return;
            }
            if let Ok(SortPreview {
                example: Some(example),
                ..
            }) = &found
                && example_of.get_value().is_none()
            {
                example_of.set_value(example.releases.first().map(|release| release.id));
            }
            preview.set(Some(found));
        });
    });

    let applying = RwSignal::new(false);
    let apply = move || {
        let Some(regions) = proposed.get_untracked() else {
            return;
        };
        applying.set(true);
        let sid = system_id.get_untracked();
        spawn_local(async move {
            let result = set_sort_regions(&regions, sid).await;
            applying.set(false);
            match result {
                Ok(()) if system_id.get_untracked() != sid => {}
                Ok(()) => {
                    one_regions.set(regions.one);
                    all_regions.set(regions.all);
                    chosen.set(None);
                }
                Err(e) => report_error(state.notifier, "Updating settings", &e),
            }
            reload.run(());
        });
    };
    let without_region = move || picks() && draft.with(Vec::is_empty);

    view! {
        <section class="release-goals wa-stack wa-gap-m">
            <Show when=move || { loads.get() > 0 }>
                <wa-radio-group
                    label="What to do with the releases of a title"
                    hint="The languages and the Never keep rules below apply whatever you choose"
                    prop:value=move || chosen.get().unwrap_or_else(|| current.get()).value()
                    on:change=move |ev| choose(control_value(&ev))
                >
                    {move || {
                        let custom = (current.get() == Goal::Custom).then_some(Goal::Custom);
                        Goal::PRESETS
                            .into_iter()
                            .chain(custom)
                            .map(|goal| view! {
                                <wa-radio value=goal.value()>
                                    {goal.label()}
                                    <br />
                                    <small class="wa-color-text-quiet">{goal.effect()}</small>
                                </wa-radio>
                            })
                            .collect_view()
                    }}
                </wa-radio-group>
            </Show>

            <Show when=picks>
                <wa-tag-input
                    label="Preferred regions, best first"
                    hint="Two letters, such as US, EU or JP. Press Enter after each"
                    prop:value=move || {
                        let regions = draft.get().into_iter().map(JsValue::from);
                        JsValue::from(regions.collect::<js_sys::Array>())
                    }
                    on:change=move |ev: web_sys::Event| {
                        if let Some(regions) = control_tags(&ev) {
                            draft.set(regions.iter().map(|region| region.to_uppercase()).collect());
                        }
                    }
                ></wa-tag-input>
            </Show>

            {move || proposed.get().map(|regions| {
                let changes = [
                    ("1G1R Regions", one_regions.get(), regions.one),
                    ("All Regions", all_regions.get(), regions.all),
                ];
                let changes: Vec<String> = changes
                    .into_iter()
                    .filter(|(_, old, new)| old != new)
                    .map(|(list, old, new)| format!("{list} from {} to {}", listed(&old), listed(&new)))
                    .collect();
                let changes = match &changes[..] {
                    [] => "Not applied yet.".to_owned(),
                    changes => format!("Not applied yet. This changes {}.", changes.join(", and ")),
                };
                view! {
                    <wa-callout variant="neutral" size="small">
                        <div class="wa-stack wa-gap-xs">
                            <span>{changes}</span>
                            <div class="wa-cluster wa-gap-xs">
                                <wa-button
                                    size="small"
                                    variant="brand"
                                    prop:disabled=move || without_region() || applying.get()
                                    on:click=move |_| apply()
                                >
                                    "Use these preferences"
                                </wa-button>
                                <wa-button size="small" appearance="plain" on:click=move |_| chosen.set(None)>
                                    "Keep the current ones"
                                </wa-button>
                            </div>
                        </div>
                    </wa-callout>
                }
            })}

            <div class="wa-stack wa-gap-m" aria-live="polite">
                {move || match preview.get() {
                    _ if without_region() => view! { <p>"Add a region to see what this does."</p> }.into_any(),
                    None => ().into_any(),
                    Some(Err(error)) => view! {
                        <p role="alert">{format!("Could not work out an example: {error}")}</p>
                    }.into_any(),
                    Some(Ok(preview)) => {
                        let proposed = proposed.with_untracked(Option::is_some);
                        preview_view(preview, proposed, infer_clones).into_any()
                    }
                }}
            </div>
        </section>
    }
}

/// The systems 1G1R can't group the releases of, then the example.
fn preview_view(preview: SortPreview, proposed: bool, infer_clones: Callback<()>) -> impl IntoView {
    let ungrouped = match &preview.ungrouped[..] {
        [] => None,
        [system] => Some(format!("The DAT of {system} doesn't")),
        [first, second] => Some(format!("The DATs of {first} and {second} don't")),
        [first, second, more @ ..] => Some(format!(
            "The DATs of {first}, {second} and {} more don't",
            more.len()
        )),
    };
    let ungrouped = ungrouped.map(|systems| {
        view! {
            <wa-callout variant="warning" size="small">
                <wa-icon slot="icon" name="triangle-exclamation"></wa-icon>
                <div class="wa-stack wa-gap-xs">
                    <span>
                        {format!("{systems} say which releases are of the same title, so 1G1R treats each release as a title of its own and picks them all.")}
                    </span>
                    <div>
                        <wa-button size="small" on:click=move |_| infer_clones.run(())>
                            "Group them by title (Infer Clones)"
                        </wa-button>
                    </div>
                </div>
            </wa-callout>
        }
    });
    let example = match preview.example {
        None => view! {
            <small class="wa-color-text-quiet">
                "No title to show as an example: arcade systems sort by set type, and a system with regions of its own ignores the global ones."
            </small>
        }
        .into_any(),
        Some(example) => {
            let intro = match proposed {
                true => "Where a sort would put it with this choice",
                false => "Where a sort puts it now",
            };
            let rows = example.releases.into_iter().map(|release| {
                let destination = match release.destination {
                    SortDestination::OneRegion => "1G1R folder",
                    SortDestination::System => "System folder",
                    SortDestination::Trash => "Trash",
                };
                view! {
                    <tr>
                        <td>
                            {release.name}
                            {(!release.owned).then(|| view! {
                                <small class="wa-color-text-quiet">" Not in your library"</small>
                            })}
                        </td>
                        <td>{destination}</td>
                        <td>{release.why}</td>
                    </tr>
                }
            });
            view! {
                <div class="sort-example" tabindex="0" role="region" aria-label="Example">
                    <table>
                        <caption>
                            {format!("Example from {}. {intro}:", example.system)}
                        </caption>
                        <thead>
                            <tr><th scope="col">"Release"</th><th scope="col">"Goes to"</th><th scope="col">"Why"</th></tr>
                        </thead>
                        <tbody>{rows.collect_view()}</tbody>
                    </table>
                </div>
            }
            .into_any()
        }
    };
    view! { {ungrouped} {example} }
}
