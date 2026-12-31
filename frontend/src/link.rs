//! The selected system and game, in the page's address and in this browser, so
//! that a reload, a return or a shared link finds them again.
//!
//! By name rather than by id: the database gives a deleted row's id to the next
//! one, so an old link could open an unrelated game. A name is unique, and
//! tells nothing of where the files are.

use leptos::prelude::*;
use web_sys::wasm_bindgen::JsValue;

use crate::model::NotificationKind;
use crate::notify::push_notification;
use crate::state::{AppState, Pane};

/// Where this browser keeps the last selection.
const SELECTION: &str = "selection";

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    system: String,
    game: Option<String>,
}

impl Link {
    /// Read `#/system/game`.
    fn parse(address: &str) -> Option<Self> {
        let decode = |part: &str| {
            let part = js_sys::decode_uri_component(part).ok()?;
            Some(String::from(part)).filter(|part| !part.is_empty())
        };
        let mut parts = address.strip_prefix("#/")?.split('/');
        Some(Self {
            system: decode(parts.next()?)?,
            game: parts.next().and_then(decode),
        })
    }

    fn address(&self) -> String {
        let parts = [Some(&self.system), self.game.as_ref()].into_iter();
        let parts = parts.flatten();
        let parts = parts.map(|part| String::from(js_sys::encode_uri_component(part)));
        format!("#/{}", parts.collect::<Vec<_>>().join("/"))
    }

    fn of_page() -> Option<Self> {
        Self::parse(&window().location().hash().ok()?)
    }

    fn remembered() -> Option<Self> {
        let storage = window().local_storage().ok().flatten()?;
        Self::parse(&storage.get_item(SELECTION).ok().flatten()?)
    }
}

/// Put the selection in the address, without a step in the browser's history,
/// and in this browser.
fn remember(link: Option<Link>) {
    let address = link.map(|link| link.address());
    // an empty one keeps the current address, its selection included
    let page = || window().location().pathname().unwrap_or_default();
    let url = address.clone().unwrap_or_else(page);
    if let Ok(history) = window().history() {
        let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&url));
    }
    if let Ok(Some(storage)) = window().local_storage() {
        let _ = match address {
            Some(address) => storage.set_item(SELECTION, &address),
            None => storage.remove_item(SELECTION),
        };
    }
}

/// Select what the address, or else this browser, says once it is loaded, then
/// keep both up to date. What is gone is said, and nothing takes its place.
pub fn follow_links(state: AppState) {
    state.link.set(Link::of_page().or_else(Link::remembered));
    let changed = window_event_listener(leptos::ev::hashchange, move |_| {
        state.link.set(Link::of_page());
    });
    on_cleanup(move || changed.remove());

    let missing = move |message: String| {
        state.link.set(None);
        push_notification(state.notifier, message, NotificationKind::Warning);
    };

    // The system, then its game once the list has it.
    Effect::new(move |_| {
        let Some(link) = state.link.get() else {
            return;
        };
        // fetched again, the list is the old one until then
        if !state.systems_loaded() || state.loading_systems.get() {
            return;
        }
        let found = state.systems.with(|systems| {
            let system = systems.iter().find(|system| system.name == link.system);
            system.map(|system| system.id)
        });
        let Some(system_id) = found else {
            // which deselects the game too
            state.system_id.set(-1);
            state.opened_pane.set(Pane::Systems);
            missing(format!("{} is not in this library", link.system));
            return;
        };
        state.reveal_system(system_id);
        if state.system_id.get_untracked() != system_id {
            state.system_id.set(system_id);
        }
        if link.game.is_none() {
            state.game_id.set(-1);
            state.opened_pane.set(Pane::Games);
            state.link.set(None);
        }
    });
    Effect::new(move |_| {
        let Some(Link {
            system,
            game: Some(name),
        }) = state.link.get()
        else {
            return;
        };
        let system_id = state.system_id.get();
        if state.games_system_id.get() != system_id || state.system_name(system_id) != system {
            return;
        }
        if state.loading_systems.get() || state.refreshing_games.get() {
            return;
        }
        let found = state.games.with(|games| {
            let game = games.iter().find(|game| game.name == name);
            game.map(|game| game.id)
        });
        if let Some(id) = found {
            state.clear_filters();
            state.revealed_game_id.set(Some(id));
            state.open_game(id);
        } else if !state.loading_games.get() && !state.games_failed.get() {
            state.game_id.set(-1);
            state.opened_pane.set(Pane::Games);
            missing(format!("{name} is not in {system}"));
        }
    });

    // A game a refresh finds gone, as when a DAT drops it.
    Effect::new(move |_| {
        let id = state.game_id.get();
        if id >= 0
            && !state.loading_games.get()
            && !state.refreshing_games.get()
            && !state.games_failed.get()
            && state.games_system_id.get() == state.system_id.get()
            && !state
                .games
                .with(|games| games.iter().any(|game| game.id == id))
        {
            state.game_id.set(-1);
        }
    });

    Effect::new(move |_| {
        if state.link.with(Option::is_some) || !state.systems_loaded() {
            return;
        }
        let system = state.system_name(state.system_id.get());
        let id = state.game_id.get();
        let mut game = None;
        if id >= 0 {
            // once, rather than as each part of the list comes in
            if state.loading_games.get() {
                return;
            }
            game = state.games.with(|games| {
                let game = games.iter().find(|game| game.id == id);
                game.map(|game| game.name.clone())
            });
            if game.is_none() {
                return;
            }
        }
        remember((!system.is_empty()).then_some(Link { system, game }));
    });
}
