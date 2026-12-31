//! The games of the system that a sort ignores, which the games list leaves out:
//! the way to check that the sorting preferences don't discard too many.

use leptos::{html, prelude::*};

use crate::page::Retry;
use crate::state::AppState;
use crate::ui::{GridKeys, Modal, ScrollWindow, Spacer};

#[component]
pub fn IgnoredModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let title = Signal::derive(move || {
        let name = state.name_filter.get();
        match name.is_empty() {
            true => "Ignored games".to_owned(),
            false => format!("Ignored games with “{name}” in their name"),
        }
    });
    view! {
        <Modal open=state.ignored_modal_open title=title size="md">
            <Games />
        </Modal>
    }
}

#[component]
fn Games() -> impl IntoView {
    let state = expect_context::<AppState>();
    let window = ScrollWindow::new();
    let viewport = NodeRef::<html::Div>::new();
    let keys = GridKeys::new();
    let total = move || state.ignored_games.with(Vec::len);
    let range = Memo::new(move |_| window.range(total()));
    let rows = Memo::new(move |_| {
        let (start, end) = range.get();
        keys.keep_focus(viewport);
        state.ignored_games.with(|indices| {
            state.games.with(|games| {
                let games = indices[start..end].iter().map(|&index| &games[index]);
                games
                    .map(|game| (game.id, game.name.clone()))
                    .collect::<Vec<_>>()
            })
        })
    });
    view! {
        <div class="wa-stack wa-gap-s">
            <p>"The sorting preferences of "{move || state.system_name(state.system_id.get())}" leave these out."</p>
            <Show when=move || state.loading_games.get()>
                <wa-spinner></wa-spinner>
            </Show>
            <Show when=move || !state.loading_games.get() && state.games_failed.get()>
                <Retry label="Could not load all games." />
            </Show>
            <Show when=move || !state.loading_games.get() && !state.games_failed.get() && total() == 0>
                <p>"There are none."</p>
            </Show>
            <div
                node_ref=viewport
                class="ignored-games"
                tabindex="-1"
                on:focusin=move |ev| keys.focused(&ev)
                on:scroll=move |_| {
                    if let Some(element) = viewport.get_untracked() {
                        window.measure(&element);
                    }
                }
            >
                <Spacer rows=Signal::derive(move || range.get().0) />
                <For each=move || rows.get() key=|row| row.clone() let:row>
                    {
                        let (id, name) = row;
                        view! {
                            <button
                                id=format!("ignored-game-{id}")
                                class="plain-button list-row"
                                on:click=move |_| {
                                    state.open_game(id);
                                    state.ignored_modal_open.set(false);
                                }
                            >
                                <span class="row-label" title=name.clone()>{name.clone()}</span>
                            </button>
                        }
                    }
                </For>
                <Spacer rows=Signal::derive(move || total().saturating_sub(range.get().1)) />
            </div>
        </div>
    }
}
