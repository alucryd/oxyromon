//! Application root: provides global state, resets the selection and paging
//! when the user picks something new, opens the SSE connection, and lays out
//! the navbar, page and modals.

use leptos::prelude::*;

use crate::components::about_modal::AboutModal;
use crate::components::convert_rom_modal::ConvertRomModal;
use crate::components::download_dat_modal::DownloadDatModal;
use crate::components::import_dat_modal::ImportDatModal;
use crate::components::import_ird_modal::ImportIrdModal;
use crate::components::import_patch_modal::ImportPatchModal;
use crate::components::import_rom_modal::ImportRomModal;
use crate::components::navbar::Navbar;
use crate::components::purge_rom_modal::PurgeRomModal;
use crate::components::settings_modal::SettingsModal;
use crate::link::follow_links;
use crate::page::Page;
#[allow(unused_imports)]
use crate::sse::connect_sse;
use crate::state::AppState;
use crate::ui::choose_menu_item;

#[component]
pub fn App() -> impl IntoView {
    let state = AppState::new();
    provide_context(state);

    setup_effects(state);
    follow_links(state);

    // The resources start loading on their own; this is for the pushed updates.
    connect_sse(state);

    // Global settings modal (system_id = None).
    let global_settings_id = RwSignal::new(Option::<i64>::None);
    let global_settings_title = RwSignal::new("Settings".to_string());

    view! {
        // `wa-cloak` holds the app hidden until every custom element inside it
        // has been upgraded. Without it there is a flash where each `<wa-*>` is
        // still an unknown inline element, and the navbar renders as a run-on
        // line of unstyled text.
        <div class="wa-cloak app-shell" on:keydown=move |ev| choose_menu_item(&ev)>
            <Navbar />
            <Page />

            <AboutModal />
            <DownloadDatModal />
            <ImportDatModal />
            <ImportRomModal />
            <ImportPatchModal />
            <ImportIrdModal />
            <PurgeRomModal />
            <ConvertRomModal />
            <SettingsModal
                open=state.settings_modal_open
                system_id=global_settings_id
                title=global_settings_title
            />
        </div>
    }
}

/// Keep the current selection in sync with the available systems.
///
/// Fetching is declarative (the resources in [`AppState`] re-run when the
/// selection they read changes) and so is everything drawn from it (memos).
/// Scroll position is owned by the list that scrolls. All that is left is the
/// selection the user's own choice invalidates: a game belongs to a system, so
/// picking a different system cannot leave it selected.
fn setup_effects(state: AppState) {
    // The first DAT needs no extra click. Refreshing several systems must
    // never take the user away from a system they chose.
    Effect::new(move |_| {
        // a link selects its own system, or none
        if state.systems_failed.get() || state.link.with_untracked(Option::is_some) {
            return;
        }
        state.systems.with(|systems| {
            let current = state.system_id.get_untracked();
            if !systems.iter().any(|system| system.id == current) {
                let next = match systems.as_slice() {
                    [only] => only.id,
                    _ => -1,
                };
                if current != next {
                    state.system_id.set(next);
                }
            }
        });
    });
    Effect::new(move |_| {
        state.system_id.track();
        let next = state.next_game_id.try_update_untracked(Option::take);
        state.game_id.set(next.flatten().unwrap_or(-1));
    });
}
