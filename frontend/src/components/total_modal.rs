//! The games one of the library's totals counts, system by system: the way
//! from a total to the games behind it.

use leptos::prelude::*;

use crate::api::{fetch_game_counts, report_error};
use crate::components::info::InfoPending;
use crate::state::AppState;
use crate::ui::Modal;

#[component]
pub fn TotalModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let open = state.total_modal_open;
    let title = Signal::derive(move || format!("{} games, all systems", state.total.get().label()));
    view! {
        <Modal open=open title=title size="sm">
            <Systems />
        </Modal>
    }
}

#[component]
fn Systems() -> impl IntoView {
    let state = expect_context::<AppState>();
    let total = state.total.get_untracked();
    let counts = LocalResource::new(move || async move {
        fetch_game_counts()
            .await
            .inspect_err(|e| report_error(state.notifier, "Counting the games", e))
            .ok()
    });
    let failed = Signal::derive(move || counts.get().is_some_and(|counts| counts.is_none()));
    // In the order of the systems list.
    let rows = move |counts: Vec<crate::model::SystemGameCounts>| {
        state.systems.with(|systems| {
            let rows = systems.iter().filter_map(|system| {
                let counts = counts.iter().find(|counts| counts.system_id == system.id)?;
                let count = total.of(counts);
                (count > 0).then(|| (system.id, system.name.clone(), count))
            });
            rows.collect::<Vec<_>>()
        })
    };
    view! {
        {move || {
            let Some(counts) = counts.get().flatten() else {
                return view! { <InfoPending failed=failed /> }.into_any();
            };
            let rows = rows(counts);
            if rows.is_empty() {
                return view! { <p>"No system has any."</p> }.into_any();
            }
            view! {
                <p class="wa-color-text-quiet">"Choose a system to list its games."</p>
                <ul class="total-systems">
                    {rows.into_iter().map(|(id, name, count)| view! {
                        <li>
                            <button
                                class="plain-button list-row"
                                on:click=move |_| {
                                    state.show_total(id, total);
                                    state.total_modal_open.set(false);
                                }
                            >
                                <span class="row-label" title=name.clone()>{name.clone()}</span>
                                <span class="row-count">{count}</span>
                            </button>
                        </li>
                    }).collect_view()}
                </ul>
            }.into_any()
        }}
    }
}
