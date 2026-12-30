//! Main page: systems / games / roms / romfiles tables, statistics, the
//! delete-confirmation modal, the per-system settings modal and the toast.
//! Ports `+page.svelte`.

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::fetch_system_directory;
use crate::api::generate_playlists;
use crate::api::purge_game;
use crate::api::purge_irds;
use crate::api::purge_system;
use crate::components::dat_guide::{DatGuide, Practice};
use crate::components::export_modal::ExportModal;
use crate::components::game_info_modal::GameInfoModal;
use crate::components::info::{InfoRow, completion_word, romfile_format};
use crate::components::rom_info_modal::RomInfoModal;
use crate::components::settings_modal::SettingsModal;
use crate::components::sort_modal::SortModal;
use crate::components::system_info_modal::SystemInfoModal;
use crate::components::verify_modal::VerifyModal;
use crate::model::{Game, LibraryStats, Rom, Romfile, System};
use crate::state::{ALL_COMPLETIONS, AppState, ROW_HEIGHT, Releases, completion_counts};
use crate::ui::{DeleteDialog, control_number, control_value, use_media_query};
use crate::ui::{ScrollWindow, Spacer};

fn row_title(name: &str, description: &str) -> String {
    if description.is_empty() || description == name {
        name.to_owned()
    } else {
        format!("{name} — {description}")
    }
}

fn system_color(system: &System) -> &'static str {
    match system.completion {
        2 => "status-complete",
        1 => "status-incomplete",
        _ => "status-wanted",
    }
}

fn game_color(game: &Game) -> &'static str {
    if game.sorting == 2 {
        return "status-ignored";
    }
    match game.completion {
        2 => "status-complete",
        1 => "status-incomplete",
        _ => "status-wanted",
    }
}

fn rom_color(rom: &Rom) -> &'static str {
    if rom.ignored {
        "status-ignored"
    } else if rom.romfile.is_some() {
        "status-complete"
    } else {
        "status-wanted"
    }
}

/// Classes for one row: fixed height (the virtualized list depends on it),
/// zebra striping keyed off the row's absolute position so the stripes do not
/// shift as rows are recycled, and the selected state on top.
fn row_class(position: usize, selected: bool) -> String {
    let stripe = if position.is_multiple_of(2) {
        "row-even"
    } else {
        "row-odd"
    };
    let selected = if selected { "row-selected" } else { "" };
    format!("list-row {stripe} {selected}")
}

/// A panel's title, with a spinner while it loads and, when given, the
/// controls that act on the whole panel.
#[component]
fn CardHeader(
    title: &'static str,
    loading: RwSignal<bool>,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    view! {
        <div class="panel-header">
            <span>{title}</span>
            <div class="wa-cluster wa-gap-2xs">
                <Show when=move || loading.get()>
                    <wa-spinner></wa-spinner>
                </Show>
                {children.map(|children| children())}
            </div>
        </div>
    }
}

/// What acts on every system, in the Systems panel's header: the same menu as
/// each row's, one level up. A spinner stands in for it while one of its
/// actions runs, until the server reports it finished, as a row's does.
#[component]
fn AllSystemsMenu() -> impl IntoView {
    let state = expect_context::<AppState>();
    // Any sort or check, of one system or all of them (-2): starting another
    // would take over the flag the running one clears when it finishes.
    let busy = move || {
        state.sorting_system_id.get() != -1
            || state.checking_system_id.get() != -1
            || state.generating_playlists.get()
            || state.purging_roms.get()
    };
    view! {
        <Show when=move || !busy() fallback=|| view! { <wa-spinner></wa-spinner> }>
            <wa-dropdown>
                <button
                    slot="trigger"
                    class="plain-button icon-button"
                    aria-label="Actions on all systems"
                    title="Actions on all systems"
                >
                    <wa-icon name="ellipsis-vertical"></wa-icon>
                </button>
                <wa-dropdown-item on:click=move |_| {
                    state.verify_modal_system_id.set(None);
                    state.verify_modal_open.set(true);
                }>
                    <wa-icon slot="icon" name="circle-check"></wa-icon>
                    "Verify files of all systems…"
                </wa-dropdown-item>
                <wa-dropdown-item on:click=move |_| {
                    state.sort_modal_system_id.set(None);
                    state.sort_modal_open.set(true);
                }>
                    <wa-icon slot="icon" name="arrows-up-down"></wa-icon>
                    "Review sort of all systems…"
                </wa-dropdown-item>
                <wa-dropdown-item on:click=move |_| {
                    spawn_local(async move { generate_playlists(state).await });
                }>
                    <wa-icon slot="icon" name="bars"></wa-icon>
                    Generate playlists
                </wa-dropdown-item>
                <wa-divider></wa-divider>
                <wa-dropdown-item
                    variant="danger"
                    on:click=move |_| state.purge_rom_modal_open.set(true)
                >
                    <wa-icon slot="icon" name="trash"></wa-icon>
                    "Purge ROM files…"
                </wa-dropdown-item>
            </wa-dropdown>
        </Show>
    }
}

/// The modals the systems list opens. Grouped into one `Copy` struct so the
/// panes can be laid out two different ways without threading five props
/// through each of them.
#[derive(Clone, Copy)]
struct SystemModals {
    settings_open: RwSignal<bool>,
    settings_id: RwSignal<Option<i64>>,
    settings_title: RwSignal<String>,
    delete_open: RwSignal<bool>,
    delete_target: RwSignal<Option<System>>,
    info_open: RwSignal<bool>,
    info_id: RwSignal<i64>,
    info_title: RwSignal<String>,
}

impl SystemModals {
    fn open_settings(self, id: i64, name: &str) {
        self.settings_id.set(Some(id));
        self.settings_title.set(format!("{name} Settings"));
        self.settings_open.set(true);
    }

    fn new() -> Self {
        Self {
            // Per-system settings modal state (distinct from the global one).
            settings_open: RwSignal::new(false),
            settings_id: RwSignal::new(Option::<i64>::None),
            settings_title: RwSignal::new("Settings".to_string()),
            delete_open: RwSignal::new(false),
            delete_target: RwSignal::new(Option::<System>::None),
            info_open: RwSignal::new(false),
            info_id: RwSignal::new(-1),
            info_title: RwSignal::new("System".to_string()),
        }
    }
}

/// Widths of the two dividers, as a percentage of their container, remembered
/// across visits. The defaults split the panes roughly 3:3.5:3.5 to leave room
/// for long system names beside their counts.
const OUTER_POSITION: (&str, f64) = ("panes-outer", 29.0);
const INNER_POSITION: (&str, f64) = ("panes-inner", 49.0);

fn stored_position((key, default): (&str, f64)) -> f64 {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(key).ok().flatten())
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// Remember where a divider was dropped.
///
/// `wa-reposition` bubbles, so the outer split panel also hears the inner one
/// move; without the target check it would file the inner divider's position
/// under its own key.
fn remember_position(event: &web_sys::Event, key: &str) {
    if event.target() != event.current_target() {
        return;
    }
    let Some(position) = control_number(event, "position") else {
        return;
    };
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.set_item(key, &position.to_string());
    }
}

#[component]
pub fn Page() -> impl IntoView {
    let state = expect_context::<AppState>();
    let modals = SystemModals::new();
    let edit_preferences = Callback::new(move |system_id: Option<i64>| {
        let Some(system_id) = system_id else {
            state.settings_modal_open.set(true);
            return;
        };
        let name = state.systems.with_untracked(|systems| {
            let system = systems.iter().find(|system| system.id == system_id);
            system.map(|system| system.name.clone()).unwrap_or_default()
        });
        modals.settings_id.set(Some(system_id));
        modals.settings_title.set(format!("{name} Settings"));
        modals.settings_open.set(true);
    });

    view! {
        <div class="page">
            <Show when=move || state.systems.with(|systems| !systems.is_empty()) fallback=FirstImport>
                <Panes modals=modals />
                <StatsCard />
            </Show>
        </div>

        // Outside `.page` on purpose. A wa-dialog host is `display: none` while
        // closed and `display: block` once open, so inside that flex column it
        // becomes a flex item the moment it opens and its gap shoves the page
        // behind it. Dialogs draw in the top layer regardless of where they sit.
        <SettingsModal
            open=modals.settings_open
            system_id=modals.settings_id
            title=modals.settings_title
        />

        <SystemInfoModal
            open=modals.info_open
            system_id=modals.info_id
            title=modals.info_title
        />

        <DeleteModal open=modals.delete_open target=modals.delete_target />

        <VerifyModal />

        <ExportModal />

        <SortModal edit_preferences=edit_preferences />

        <PurgeGameModal />

        <GameInfoModal open=state.game_info_open target=state.game_info_target />

        <RomInfoModal open=state.rom_info_open target=state.rom_info_target />

        <Toast />
    }
}

#[component]
fn Retry(label: &'static str) -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <div class="empty-state" role="alert">
            {label}
            <wa-button size="small" on:click=move |_| state.refresh()>Retry</wa-button>
        </div>
    }
}

#[component]
fn FirstImport() -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <div class="welcome empty-state">
            <Show when=move || !state.loading_systems.get() fallback=|| view! { <wa-spinner label="Loading systems"></wa-spinner> }>
                <Show when=move || !state.systems_failed.get() fallback=|| view! { <Retry label="Could not load systems." /> }>
                    <wa-icon name="database"></wa-icon>
                    <h1>Start your library</h1>
                    <p>"A DAT lists the games and known file hashes for one system. Import it first, then add your ROMs to see what matches."</p>
                    <div class="wa-cluster">
                        <wa-button variant="brand" on:click=move |_| state.import_dat_modal_open.set(true)>
                            <wa-icon slot="start" name="upload"></wa-icon>
                            Import a DAT
                        </wa-button>
                        <wa-button on:click=move |_| state.download_dat_modal_open.set(true)>
                            Get DATs from Redump
                        </wa-button>
                    </div>
                    <DatGuide />
                    <Practice />
                </Show>
            </Show>
        </div>
    }
}

#[component]
fn ImportRoms() -> impl IntoView {
    let state = expect_context::<AppState>();
    // beside the files of a system, only its games are meant
    let system_id = move || Some(state.system_id.get_untracked()).filter(|id| *id >= 0);
    view! {
        <wa-button variant="brand" size="small" on:click=move |_| state.open_rom_import(system_id())>
            Import ROMs
        </wa-button>
    }
}

/// A system none of whose games has a file yet: that its list is a catalog, and
/// where the first ROM will go.
#[component]
fn FirstRom() -> impl IntoView {
    let state = expect_context::<AppState>();
    let shown = Memo::new(move |_| {
        !state.loading_games.get()
            // or part of the list would pass for the whole catalog
            && !state.games_failed.get()
            && state
                .games
                .with(|games| !games.is_empty() && games.iter().all(|game| game.completion == 0))
    });
    let catalog = move || match state.games.with(Vec::len) {
        1 => "1 game in the catalog · 0 in your library".to_owned(),
        count => format!("{count} games in the catalog · 0 in your library"),
    };
    // Left out when it cannot be told: the import works all the same.
    let directory = LocalResource::new(move || {
        let system_id = state.system_id.get();
        let shown = shown.get();
        async move {
            match shown {
                true => fetch_system_directory(system_id).await.ok().flatten(),
                false => None,
            }
        }
    });
    view! {
        <Show when=move || shown.get()>
            <div class="selection first-rom">
                <strong>{catalog}</strong>
                <span>"The DAT lists what exists. Import the files you own to see which games you have."</span>
                {move || directory.get().flatten().map(|directory| view! {
                    <span>"They will be stored in " <code>{directory}</code></span>
                })}
                <wa-button
                    variant="brand"
                    size="small"
                    on:click=move |_| state.open_rom_import(Some(state.system_id.get_untracked()))
                >
                    Add your first ROM
                </wa-button>
            </div>
        </Show>
    }
}

/// The three lists.
///
/// Wide enough and they are columns the user can resize; narrower and they
/// stack, because a draggable divider is meaningless once everything is the
/// full width of the window. That is a different tree rather than different
/// rules, which is why it is a `Show` and not a media query in the stylesheet.
#[component]
fn Panes(modals: SystemModals) -> impl IntoView {
    let wide = use_media_query("(min-width: 1100px)");

    view! {
        <Show
            when=move || wide.get()
            fallback=move || {
                view! {
                    <div class="panes">
                        <nav class="pane-links" aria-label="Library panels">
                            <a href="#systems">Systems</a>
                            <a href="#games">Games</a>
                            <a href="#roms">ROMs</a>
                        </nav>
                        <div class="pane">
                            <SystemsCard modals=modals />
                        </div>
                        <div class="pane">
                            <GamesCard modals=modals />
                        </div>
                        <div class="pane">
                            <RomsCard />
                            <RomfilesCard />
                        </div>
                    </div>
                }
            }
        >
            <wa-split-panel
                class="panes-split"
                prop:position=stored_position(OUTER_POSITION)
                on:wa-reposition=move |event: web_sys::Event| {
                    remember_position(&event, OUTER_POSITION.0)
                }
            >
                <div slot="start" class="pane">
                    <SystemsCard modals=modals />
                </div>
                <div slot="end" class="pane-split-end">
                    <wa-split-panel
                        class="panes-split"
                        prop:position=stored_position(INNER_POSITION)
                        on:wa-reposition=move |event: web_sys::Event| {
                            remember_position(&event, INNER_POSITION.0)
                        }
                    >
                        <div slot="start" class="pane">
                            <GamesCard modals=modals />
                        </div>
                        <div slot="end" class="pane">
                            <RomsCard />
                            <RomfilesCard />
                        </div>
                    </wa-split-panel>
                </div>
            </wa-split-panel>
        </Show>
    }
}

#[component]
fn SystemsCard(modals: SystemModals) -> impl IntoView {
    let SystemModals {
        delete_open,
        delete_target,
        info_open,
        info_id,
        info_title,
        ..
    } = modals;
    let state = expect_context::<AppState>();
    let rows = move || {
        let systems: Vec<(usize, System)> = state.systems.get().into_iter().enumerate().collect();
        systems
    };

    view! {
        <div class="panel" id="systems">
            <CardHeader title="Systems" loading=state.loading_systems>
                <AllSystemsMenu />
            </CardHeader>
            <div class="panel-body">
                <For each=rows key=|entry| entry.clone() let:entry>
                    {
                        let (position, system) = entry;
                        let id = system.id;
                        let name = system.name.clone();
                        let color = system_color(&system);
                        let description = row_title(&name, &system.description);
                        let selected = move || state.system_id.get() == id;
                        let system_for_delete = system.clone();
                        let name_for_settings = name.clone();
                        // "482/500": games complete out of the non-trashed games.
                        // Hidden for an empty system rather than shown as "0/0".
                        let count = (system.games_total > 0)
                            .then(|| format!("{}/{}", system.games_complete, system.games_total));
                        view! {
                            <div class=move || row_class(position, selected())>
                                <button
                                    class=format!("plain-button row-label {color}")
                                    title=description
                                    aria-current=move || selected().then_some("true")
                                    on:click=move |_| state.system_id.set(id)
                                >
                                    {name.clone()}
                                </button>
                                {count.map(|c| view! { <span class="row-count">{c}</span> })}
                                <div style="padding-inline-end: var(--wa-space-2xs);">
                                    <Show
                                        // A sort or check of every system (-2)
                                        // is running on this one too.
                                        when=move || {
                                            state.purging_system_id.get() == id
                                                || state.purging_irds_system_id.get() == id
                                                || [id, -2].contains(&state.sorting_system_id.get())
                                                || [id, -2].contains(&state.checking_system_id.get())
                                        }
                                        fallback=move || {
                                            let name_for_settings = name_for_settings.clone();
                                            let name_for_info = name_for_settings.clone();
                                            let system_for_delete = system_for_delete.clone();
                                            // The IRD actions only make sense on PlayStation 3, mirroring
                                            // the name filter the backend's import-irds and purge-irds use.
                                            let is_ps3 =
                                                name_for_settings.to_lowercase().contains("playstation 3");
                                            view! {
                                                // A dropdown rather than a hand-placed panel: it
                                                // draws in the top layer, so the pane's `overflow`
                                                // cannot clip it the way it clipped the old menu.
                                                <wa-dropdown>
                                                    <button
                                                        slot="trigger"
                                                        class="plain-button icon-button"
                                                        aria-label="System actions"
                                                    >
                                                        <wa-icon name="ellipsis-vertical"></wa-icon>
                                                    </button>
                                                    <wa-dropdown-item on:click=move |_| {
                                                        info_id.set(id);
                                                        info_title
                                                            .set(format!("{name_for_info} — System"));
                                                        info_open.set(true);
                                                    }>
                                                        <wa-icon slot="icon" name="circle-info"></wa-icon>
                                                        Info
                                                    </wa-dropdown-item>
                                                    <wa-dropdown-item on:click=move |_| {
                                                        if state.checking_system_id.get() == -1 {
                                                            state.verify_modal_system_id.set(Some(id));
                                                            state.verify_modal_open.set(true);
                                                        }
                                                    }>
                                                        <wa-icon slot="icon" name="circle-check"></wa-icon>
                                                        "Verify files…"
                                                    </wa-dropdown-item>
                                                    <wa-dropdown-item on:click=move |_| {
                                                        if state.sorting_system_id.get() == -1 {
                                                            state.sort_modal_system_id.set(Some(id));
                                                            state.sort_modal_open.set(true);
                                                        }
                                                    }>
                                                        <wa-icon slot="icon" name="arrows-up-down"></wa-icon>
                                                        "Review sort…"
                                                    </wa-dropdown-item>
                                                    <wa-dropdown-item on:click=move |_| {
                                                        state.convert_rom_system_id.set(id);
                                                        state.convert_rom_modal_open.set(true);
                                                    }>
                                                        <wa-icon slot="icon" name="right-left"></wa-icon>
                                                        "Convert library files…"
                                                    </wa-dropdown-item>
                                                    <wa-dropdown-item on:click=move |_| state.open_export(id, None)>
                                                        <wa-icon slot="icon" name="file-export"></wa-icon>
                                                        "Export a copy…"
                                                    </wa-dropdown-item>
                                                    <wa-dropdown-item on:click=move |_| {
                                                        state.import_patch_system_id.set(id);
                                                        state.import_patch_modal_open.set(true);
                                                    }>
                                                        <wa-icon slot="icon" name="puzzle-piece"></wa-icon>
                                                        Import patch
                                                    </wa-dropdown-item>
                                                    {move || if is_ps3 {
                                                        Some(view! {
                                                            <wa-dropdown-item on:click=move |_| {
                                                                state.import_ird_system_id.set(id);
                                                                state.import_ird_modal_open.set(true);
                                                            }>
                                                                <wa-icon slot="icon" name="database"></wa-icon>
                                                                Import IRDs
                                                            </wa-dropdown-item>
                                                            <wa-dropdown-item on:click=move |_| {
                                                                if state.purging_irds_system_id.get() == -1 {
                                                                    spawn_local(async move {
                                                                        purge_irds(state, id).await;
                                                                    });
                                                                }
                                                            }>
                                                                <wa-icon slot="icon" name="trash"></wa-icon>
                                                                Purge IRDs
                                                            </wa-dropdown-item>
                                                        })
                                                    } else {
                                                        None
                                                    }}
                                                    <wa-dropdown-item on:click=move |_| {
                                                        modals.open_settings(id, &name_for_settings);
                                                    }>
                                                        <wa-icon slot="icon" name="sliders"></wa-icon>
                                                        Settings
                                                    </wa-dropdown-item>
                                                    <wa-dropdown-item
                                                        variant="danger"
                                                        on:click=move |_| {
                                                            delete_target.set(Some(system_for_delete.clone()));
                                                            delete_open.set(true);
                                                        }
                                                    >
                                                        <wa-icon slot="icon" name="trash"></wa-icon>
                                                        Delete
                                                    </wa-dropdown-item>
                                                </wa-dropdown>
                                            }
                                        }
                                    >
                                        <wa-spinner></wa-spinner>
                                    </Show>
                                </div>
                            </div>
                        }
                    }
                </For>
            </div>
        </div>
    }
}

/// Focus a games row by its DOM id. Called after a keyboard selection, which
/// has already scrolled the row into the drawn window; the row is looked up
/// live, so a row that is still unmounted (past the overscan) simply does not
/// take focus yet.
fn focus_row(game_id: i64) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    if let Some(element) = document.get_element_by_id(&format!("game-{game_id}"))
        && let Some(row) = wasm_bindgen::JsCast::dyn_ref::<web_sys::HtmlElement>(&element)
    {
        let _ = row.focus();
    }
}

const COMPLETION_VIEWS: [(usize, &str); 3] = [(2, "Complete"), (1, "Incomplete"), (0, "Wanted")];

impl Releases {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All releases",
            Self::Preferred => "Preferred (1G1R)",
            Self::Ignored => "Ignored only",
            Self::NotIgnored => "Hide ignored",
        }
    }
}

fn active_filters(selected: [bool; 3], releases: Releases, name: &str) -> String {
    let mut summary = String::new();
    let mut append = |separator: &str, text: &str| {
        if !summary.is_empty() {
            summary.push_str(separator);
        }
        summary.push_str(text);
    };
    if selected != ALL_COMPLETIONS {
        for (index, label) in COMPLETION_VIEWS {
            if selected[index] {
                append(" or ", label);
            }
        }
    }
    if releases != Releases::All {
        append(" · ", releases.label());
    }
    if !name.is_empty() {
        append(" · ", "Name has “");
        summary.push_str(name);
        summary.push('”');
    }
    summary
}

#[component]
fn GameFilters() -> impl IntoView {
    let state = expect_context::<AppState>();
    let selected = state.completions;
    let counts = Memo::new(move |_| state.games.with(|games| completion_counts(games)));
    let summary = move || {
        state
            .name_filter
            .with(|name| active_filters(selected.get(), state.releases.get(), name))
    };
    view! {
        <div class="game-filters wa-stack wa-gap-xs">
            <div class="active-filters">{summary}</div>
            <div class="completion-views" role="group" aria-label="Completion">
                <button
                    class="plain-button"
                    aria-pressed=move || (selected.get() == ALL_COMPLETIONS).to_string()
                    on:click=move |_| selected.set(ALL_COMPLETIONS)
                >
                    "All "{move || state.games.with(Vec::len)}
                </button>
                {COMPLETION_VIEWS.map(|(index, label)| {
                    let only = std::array::from_fn(|i| i == index);
                    view! {
                        <button
                            class="plain-button"
                            aria-pressed=move || (selected.get() == only).to_string()
                            on:click=move |_| selected.set(only)
                        >
                            {label}" "{move || counts.get()[index]}
                        </button>
                    }
                })}
            </div>
            <div class="wa-cluster wa-gap-xs">
                <wa-input
                    type="search"
                    label="Game name in this system"
                    size="small"
                    prop:value=move || state.name_filter.get()
                    on:input=move |ev| state.name_filter.set(control_value(&ev))
                ></wa-input>
                <label class="wa-stack wa-gap-2xs">
                    Releases
                    <select
                        on:change=move |ev| state.releases.set(match event_target_value(&ev).as_str() {
                            "preferred" => Releases::Preferred,
                            "ignored" => Releases::Ignored,
                            "not-ignored" => Releases::NotIgnored,
                            _ => Releases::All,
                        })
                    >
                        {[("all", Releases::All), ("preferred", Releases::Preferred),
                          ("ignored", Releases::Ignored), ("not-ignored", Releases::NotIgnored)]
                            .map(|(value, release)| view! {
                                <option value=value prop:selected=move || state.releases.get() == release>{release.label()}</option>
                            })}
                    </select>
                </label>
            </div>
            <details>
                <summary>More filters</summary>
                <div class="wa-cluster wa-gap-s" role="group" aria-label="Include completion states">
                    {COMPLETION_VIEWS.map(|(index, label)| view! {
                        <label>
                            <input type="checkbox"
                                prop:checked=move || selected.get()[index]
                                disabled=move || selected.get() == std::array::from_fn(|i| i == index)
                                on:change=move |ev| selected.update(|values| values[index] = event_target_checked(&ev))
                            />
                            " "{label}
                        </label>
                    })}
                </div>
            </details>
        </div>
    }
}

#[component]
fn GamesCard(modals: SystemModals) -> impl IntoView {
    let state = expect_context::<AppState>();
    let window = ScrollWindow::new();
    let viewport = NodeRef::<html::Div>::new();

    let total = move || state.filtered_games.with(Vec::len);
    let no_preferred = move || {
        state.releases.get() == Releases::Preferred
            && state
                .games
                .with(|games| !games.is_empty() && !games.iter().any(|game| game.sorting == 1))
    };
    let range = Memo::new(move |_| window.range(total()));

    // Only the rows inside the window are cloned out of the resource; the rest
    // of the list is represented by the spacers above and below.
    let rows = Memo::new(move |_| {
        let (start, end) = range.get();
        state.filtered_games.with(|indices| {
            state.games.with(|games| {
                indices[start..end]
                    .iter()
                    .enumerate()
                    .map(|(offset, &index)| (start + offset, games[index].clone()))
                    .collect::<Vec<_>>()
            })
        })
    });

    // The option the keyboard is on: the selected game, or the first game when
    // nothing is selected, so the listbox always has exactly one focusable row.
    let active_index = Memo::new(move |_| {
        state.game_id.with(|game_id| {
            state.filtered_games.with(|indices| {
                state.games.with(|games| {
                    let selected = indices.iter().position(|&i| games[i].id == *game_id);
                    selected.or_else(|| (!indices.is_empty()).then_some(0))
                })
            })
        })
    });

    // Measure once the element exists, and again whenever the window resizes,
    // so the visible row count is never stale.
    Effect::new(move |_| {
        if let Some(element) = viewport.get() {
            window.measure(&element);
        }
    });
    window_event_listener(leptos::ev::resize, move |_| {
        if let Some(element) = viewport.get_untracked() {
            window.measure(&element);
        }
    });

    // A different system, or different filters, means a different list: go back
    // to the top rather than leaving the view stranded mid-way down.
    Effect::new(move |_| {
        state.system_id.track();
        state.completions.track();
        state.releases.track();
        state.name_filter.track();
        if let Some(element) = viewport.get_untracked() {
            element.set_scroll_top(0);
        }
        window.reset();
    });
    // After the effect above, which goes back to the top.
    Effect::new(move |_| {
        let Some(id) = state.revealed_game_id.get() else {
            return;
        };
        let row = state.filtered_games.with(|indices| {
            state
                .games
                .with(|games| indices.iter().position(|&index| games[index].id == id))
        });
        if let Some(row) = row
            && let Some(element) = viewport.get_untracked()
        {
            state.revealed_game_id.set(None);
            // the rows above it are drawn by the next frame, and give it its place
            request_animation_frame(move || {
                element.set_scroll_top((row as f64 * ROW_HEIGHT) as i32);
                window.measure(&element);
            });
        }
    });

    view! {
        <div class="panel" id="games">
            <CardHeader title="Games" loading=state.loading_games>
                <Show when=move || state.system_id.get() != -1>
                    <div class="wa-cluster wa-gap-xs">
                        <span class="row-count" role="status">{move || format!("{} of {}", total(), state.games.with(Vec::len))}</span>
                        <wa-button size="small" appearance="plain" on:click=move |_| state.clear_filters()>Reset</wa-button>
                    </div>
                </Show>
            </CardHeader>
            <Show when=move || state.system_id.get() != -1>
                <GameFilters />
            </Show>
            <Show when=move || !state.loading_games.get() && state.games_failed.get()>
                <Retry label="Could not load all games." />
            </Show>
            <FirstRom />
            <Show when=move || !state.loading_games.get() && !state.games_failed.get() && total() == 0>
                <div class="empty-state">
                    {move || if state.system_id.get() < 0 {
                        "Select a system to browse its games."
                    } else if state.games.with(Vec::is_empty) {
                        "This system has no games."
                    } else if no_preferred() {
                        "No preferred releases yet. Set 1G1R regions, then choose Sort from the system menu."
                    } else {
                        "No games match these filters."
                    }}
                    <Show when=no_preferred>
                        <wa-button size="small" on:click=move |_| {
                            let id = state.system_id.get_untracked();
                            state.systems.with_untracked(|systems| {
                                if let Some(system) = systems.iter().find(|system| system.id == id) {
                                    modals.open_settings(id, &system.name);
                                }
                            });
                        }>Sorting settings</wa-button>
                    </Show>
                    <Show when=move || state.games.with(|games| !games.is_empty())>
                        <wa-button size="small" on:click=move |_| state.clear_filters()>Clear filters</wa-button>
                    </Show>
                </div>
            </Show>
            <div
                node_ref=viewport
                class="panel-body"
                role="listbox"
                aria-label="Games"
                on:scroll=move |_| {
                    if let Some(element) = viewport.get_untracked() {
                        window.measure(&element);
                    }
                }
                on:keydown=move |ev: web_sys::KeyboardEvent| {
                    // Keys pressed in a row's action menu belong to the menu.
                    let in_menu = ev
                        .target()
                        .and_then(|target| {
                            wasm_bindgen::JsCast::dyn_into::<web_sys::Element>(target).ok()
                        })
                        .and_then(|element| element.closest("wa-dropdown").ok().flatten())
                        .is_some();
                    if in_menu {
                        return;
                    }
                    let total = state.filtered_games.with(Vec::len);
                    if total == 0 {
                        return;
                    }
                    let current = active_index.get().unwrap_or(0);
                    let target = match ev.key().as_str() {
                        "ArrowDown" | "ArrowRight" => (current + 1).min(total - 1),
                        "ArrowUp" | "ArrowLeft" => current.saturating_sub(1),
                        "Home" => 0,
                        "End" => total - 1,
                        "Enter" | " " => current,
                        _ => return,
                    };
                    ev.prevent_default();
                    // Arrow = select, matching a click: choosing a game loads its ROMs.
                    let new_id = state.filtered_games.with(|indices| {
                        state.games.with(|games| games[indices[target]].id)
                    });
                    state.game_id.set(new_id);
                    if let Some(element) = viewport.get_untracked() {
                        element.set_scroll_top((target as f64 * ROW_HEIGHT) as i32);
                        window.measure(&element);
                    }
                    focus_row(new_id);
                }
            >
                <Spacer rows=Signal::derive(move || range.get().0) />
                <For each=move || rows.get() key=|entry| entry.clone() let:entry>
                    {
                        let (position, game) = entry;
                        let id = game.id;
                        let name = game.name.clone();
                        let color = game_color(&game);
                        let weight = if game.sorting == 1 { "row-elected" } else { "" };
                        let description = row_title(&name, game.description.as_deref().unwrap_or_default());
                        let selected = move || state.game_id.get() == id;
                        let has_files = game.completion > 0;
                        view! {
                            <div class=move || row_class(position, selected())>
                                <button
                                    id=format!("game-{id}")
                                    role="option"
                                    class=format!("plain-button row-label {weight} {color}")
                                    title=description
                                    aria-selected=move || selected().then_some("true")
                                    tabindex=move || {
                                        if active_index.get() == Some(position) {
                                            "0"
                                        } else {
                                            "-1"
                                        }
                                    }
                                    on:click=move |_| state.game_id.set(id)
                                >
                                    {name.clone()}
                                </button>
                                <div style="padding-inline-end: var(--wa-space-2xs);">
                                    <Show
                                        when=move || state.purging_game_id.get() == id
                                        fallback=move || {
                                            let game = game.clone();
                                            let game_for_info = game.clone();
                                            let export_name = game.name.clone();
                                            view! {
                                                <wa-dropdown>
                                                    <button
                                                        slot="trigger"
                                                        class="plain-button icon-button"
                                                        aria-label="Game actions"
                                                    >
                                                        <wa-icon name="ellipsis-vertical"></wa-icon>
                                                    </button>
                                                    <wa-dropdown-item on:click=move |_| {
                                                        state.game_info_target.set(Some(game_for_info.clone()));
                                                        state.game_info_open.set(true);
                                                    }>
                                                        <wa-icon slot="icon" name="circle-info"></wa-icon>
                                                        Info
                                                    </wa-dropdown-item>
                                                    <wa-dropdown-item
                                                        disabled=!has_files
                                                        on:click=move |_| state.open_export(state.system_id.get_untracked(), Some((game.id, export_name.clone())))
                                                    >
                                                        <wa-icon slot="icon" name="file-export"></wa-icon>
                                                        "Export a copy…"
                                                    </wa-dropdown-item>
                                                    <wa-dropdown-item
                                                        variant="danger"
                                                        disabled=!has_files
                                                        on:click=move |_| {
                                                            state.purge_game_target.set(Some(game.clone()));
                                                            state.purge_game_modal_open.set(true);
                                                        }
                                                    >
                                                        <wa-icon slot="icon" name="trash"></wa-icon>
                                                        Delete
                                                    </wa-dropdown-item>
                                                </wa-dropdown>
                                            }
                                        }
                                    >
                                        <wa-spinner></wa-spinner>
                                    </Show>
                                </div>
                            </div>
                        }
                    }
                </For>
                <Spacer rows=Signal::derive(move || total().saturating_sub(range.get().1)) />
            </div>
        </div>
    }
}

#[component]
fn RomsCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let selection = Memo::new(move |_| {
        let id = state.game_id.get();
        if id < 0 {
            return None;
        }
        state.games.with(|games| {
            games.iter().find(|game| game.id == id).map(|game| {
                let status = if game.sorting == 2 {
                    "Ignored"
                } else {
                    completion_word(game.completion)
                };
                (game.name.clone(), status)
            })
        })
    });
    let rows = move || {
        let roms: Vec<(usize, Rom)> = state.roms.get().into_iter().enumerate().collect();
        roms
    };
    view! {
        <div class="panel" id="roms">
            <CardHeader title="ROMs" loading=state.loading_roms />
            <Show when=move || !state.loading_roms.get() && state.roms_failed.get()>
                <Retry label="Could not load ROMs." />
            </Show>
            <div class="panel-body">
                <Show when=move || state.game_id.get() == -1>
                    <div class="empty-state">"Select a game to see its ROMs."</div>
                </Show>
                {move || selection.get().map(|(name, status)| view! {
                    <div class="selection">
                        <strong>{name}</strong>
                        <Show when=move || !state.loading_roms.get() && !state.roms_failed.get()>
                            <span>{move || state.roms.with(|roms| {
                                let present = roms.iter().filter(|rom| rom.romfile.is_some()).count();
                                let unit = if roms.len() == 1 { "ROM" } else { "ROMs" };
                                format!("{status} · {present} of {} {unit} present", roms.len())
                            })}</span>
                        </Show>
                    </div>
                })}
                <For each=rows key=|entry| entry.clone() let:entry>
                    {
                        let (position, rom) = entry;
                        let name = rom.name.clone();
                        let color = rom_color(&rom);
                        view! {
                            <div class=move || row_class(position, false)>
                                <span class=format!("row-label {color}") title=name.clone()>
                                    {name.clone()}
                                </span>
                                {(!rom.ignored && rom.romfile.is_none()).then(|| view! { <span class="row-count">Missing</span> })}
                                <button
                                    class="plain-button icon-button"
                                    aria-label="ROM information"
                                    title="Information"
                                    style="margin-inline-end: var(--wa-space-2xs);"
                                    on:click=move |_| {
                                        state.rom_info_target.set(Some(rom.clone()));
                                        state.rom_info_open.set(true);
                                    }
                                >
                                    <wa-icon name="circle-info"></wa-icon>
                                </button>
                            </div>
                        }
                    }
                </For>
            </div>
        </div>
    }
}

#[component]
fn RomfilesCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let rows = move || {
        let romfiles: Vec<(usize, Romfile)> =
            state.romfiles.get().into_iter().enumerate().collect();
        romfiles
    };
    view! {
        <div class="panel">
            <CardHeader title="ROM Files" loading=state.loading_roms />
            <div class="panel-body">
                <Show when=move || !state.loading_roms.get() && !state.roms_failed.get() && state.romfiles.with(Vec::is_empty)>
                    <div class="empty-state">
                        {move || if state.game_id.get() < 0 { "Stored files and downloads appear here." } else { "No files stored for this game." }}
                        <ImportRoms />
                    </div>
                </Show>
                <Show when=move || state.romfiles.with(|files| !files.is_empty()) && state.roms.with(|roms| roms.iter().any(|rom| !rom.ignored && rom.romfile.is_none()))>
                    <div class="wa-cluster" style="padding: var(--wa-space-s) var(--wa-space-m);">
                        <ImportRoms />
                    </div>
                </Show>
                <For each=rows key=|entry| entry.clone() let:entry>
                    {
                        let (position, romfile) = entry;
                        let id = romfile.id;
                        // Keep bare filenames when the server already returned a relative path.
                        let display = romfile.path.split_once('/').map_or(romfile.path.as_str(), |(_, path)| path);
                        let format = romfile_format(&romfile.path);
                        view! {
                            <div class=move || row_class(position, false)>
                                <span class="row-label" title=romfile.path.clone()>{display.to_owned()}</span>
                                <span class="row-count">{format} " · " <wa-format-bytes prop:value=romfile.size as f64></wa-format-bytes></span>
                                <a
                                    href=format!("/romfiles/{id}")
                                    download
                                    aria-label="Download the stored file"
                                    title="Download the stored file"
                                    class="icon-button" style="margin-inline-end: var(--wa-space-2xs);"
                                >
                                    <wa-icon name="download"></wa-icon>
                                </a>
                            </div>
                        }
                    }
                </For>
            </div>
        </div>
    }
}

#[component]
fn StatsCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let loading = state.loading_library;
    let stat = move |value: fn(&LibraryStats) -> i64| move || state.library.with(value);
    // What conversion saved against what the DATs declare: nothing to say
    // before there is anything to save on.
    let saved = move || {
        state.library.with(|stats| {
            (stats.total_original_size > 0)
                .then(|| 1.0 - stats.total_actual_size as f64 / stats.total_original_size as f64)
        })
    };
    let complete = move || {
        state.library.with(|stats| {
            if stats.games > 0 {
                100.0 * stats.games_complete as f64 / stats.games as f64
            } else {
                0.0
            }
        })
    };
    // A figure, or a dash while the library is being weighed.
    let number = move |value: fn(&LibraryStats) -> i64| {
        view! {
            <Show when=move || !loading.get() fallback=|| "—">
                <wa-format-number prop:value=move || stat(value)() as f64></wa-format-number>
            </Show>
        }
    };
    let bytes = move |value: fn(&LibraryStats) -> i64| {
        view! {
            <Show when=move || !loading.get() fallback=|| "—">
                <wa-format-bytes prop:value=move || stat(value)() as f64 display="short"></wa-format-bytes>
            </Show>
        }
    };
    // What the DATs declare, then what it weighs on disk.
    let weighed = move |original: fn(&LibraryStats) -> i64, actual: fn(&LibraryStats) -> i64| {
        view! { {bytes(original)} " → " {bytes(actual)} }
    };

    view! {
        <div class="panel" style="flex: none;">
            <details open>
                <summary class="panel-header">
                    <span>Library</span>
                    <span class="library-summary">
                        {number(|s| s.games_complete)} " complete · " {bytes(|s| s.total_actual_size)} " on disk"
                        <Show when=move || !loading.get() && saved().is_some_and(|s| s > 0.0)>
                            " · " <wa-format-number prop:value=move || saved().unwrap_or_default() type="percent" maximum-fraction-digits="1"></wa-format-number> " saved"
                        </Show>
                    </span>
                </summary>
                <div class="wa-grid wa-gap-l library-stats">
                    <div class="wa-stack wa-gap-3xs">
                        <InfoRow label="Systems">{number(|stats| stats.systems)}</InfoRow>
                        <InfoRow label="Games">{number(|stats| stats.games)}</InfoRow>
                        <InfoRow label="ROMs">{number(|stats| stats.roms)}</InfoRow>
                        <InfoRow label="ROM Files">{number(|stats| stats.romfiles)}</InfoRow>
                        <InfoRow label="Patches">{number(|stats| stats.patches)}</InfoRow>
                    </div>
                    <div class="wa-stack wa-gap-3xs">
                        // A row of its own, as tall as the others, so the
                        // three columns line up.
                        <div class="wa-cluster library-completion">
                            <wa-progress-bar prop:value=complete label="Complete games"></wa-progress-bar>
                        </div>
                        <InfoRow label="Complete">{number(|stats| stats.games_complete)}</InfoRow>
                        <InfoRow label="Incomplete">{number(|stats| stats.games_incomplete)}</InfoRow>
                        <InfoRow label="Wanted">
                            {number(|stats| stats.games - stats.games_complete - stats.games_incomplete)}
                        </InfoRow>
                        <InfoRow label="Ignored">{number(|stats| stats.games_ignored)}</InfoRow>
                    </div>
                    <div class="wa-stack wa-gap-3xs">
                        <InfoRow label="Total">
                            {weighed(|stats| stats.total_original_size, |stats| stats.total_actual_size)}
                        </InfoRow>
                        <InfoRow label="1G1R">
                            {weighed(
                                |stats| stats.one_region_original_size,
                                |stats| stats.one_region_actual_size,
                            )}
                        </InfoRow>
                        // Always a row, a dash until there is a saving to tell,
                        // so the card does not change height as it loads.
                        <InfoRow label="Saved">
                            <Show when=move || !loading.get() && saved().is_some() fallback=|| "—">
                                <wa-format-number
                                    prop:value=move || saved().unwrap_or_default()
                                    type="percent"
                                    maximum-fraction-digits="1"
                                ></wa-format-number>
                            </Show>
                        </InfoRow>
                        // Each system's store figures are its share, so their sum
                        // counts a store shared by a group once.
                        <Show when=move || state.library.with(|stats| stats.store_dedup_saved.is_some())>
                            <InfoRow label="Dedup Savings">
                                {bytes(|stats| stats.store_dedup_saved.unwrap_or_default())}
                            </InfoRow>
                            <InfoRow label="Parity Cost">
                                {bytes(|stats| stats.store_parity_cost.unwrap_or_default())}
                            </InfoRow>
                        </Show>
                    </div>
                </div>
            </details>
        </div>
    }
}

/// What only the Trash empties: said in both delete dialogs.
const TRASH_NOTE: (&str, &str) = (
    "circle-info",
    "Nothing leaves the disk until the Trash is emptied with Purge ROM files.",
);

/// Where the files go: said in both delete dialogs.
const TRASH_MOVE: (&str, &str) = (
    "folder-open",
    "Its files move to the system's Trash folder.",
);

const SYSTEM_EFFECTS: &[(&str, &str)] = &[
    (
        "database",
        "The system and its games are removed from the catalog.",
    ),
    TRASH_MOVE,
    TRASH_NOTE,
];

const GAME_EFFECTS: &[(&str, &str)] = &[
    (
        "database",
        "The game stays in the catalog, shown as missing.",
    ),
    TRASH_MOVE,
    ("link", "Files shared with other games stay in place."),
    TRASH_NOTE,
];

#[component]
fn DeleteModal(open: RwSignal<bool>, target: RwSignal<Option<System>>) -> impl IntoView {
    let state = expect_context::<AppState>();
    let name = Signal::derive(move || {
        target.with(|system| {
            system
                .as_ref()
                .map(|system| system.name.clone())
                .unwrap_or_default()
        })
    });
    let detail = Signal::derive(move || {
        target.with(|system| match system {
            Some(system) if system.games_total > 0 => {
                format!(
                    "{} of {} games complete",
                    system.games_complete, system.games_total
                )
            }
            _ => "No games".to_string(),
        })
    });
    let confirm = Callback::new(move |()| {
        if let Some(system) = target.get_untracked() {
            spawn_local(async move { purge_system(state, system.id).await });
        }
        target.set(None);
    });

    view! {
        <DeleteDialog
            open=open
            title="Delete system"
            name=name
            detail=detail
            effects=SYSTEM_EFFECTS
            on_confirm=confirm
        />
    }
}

#[component]
fn PurgeGameModal() -> impl IntoView {
    let state = expect_context::<AppState>();
    let target = state.purge_game_target;
    let name = Signal::derive(move || {
        target.with(|game| {
            game.as_ref()
                .map(|game| game.name.clone())
                .unwrap_or_default()
        })
    });
    // The games list only ever shows the selected system's games.
    let detail = Signal::derive(move || {
        let system_id = state.system_id.get();
        state.systems.with(|systems| {
            systems
                .iter()
                .find(|system| system.id == system_id)
                .map(|system| system.name.clone())
                .unwrap_or_default()
        })
    });
    let confirm = Callback::new(move |()| {
        if let Some(game) = target.get_untracked() {
            spawn_local(async move { purge_game(state, game.id).await });
        }
    });

    view! {
        <DeleteDialog
            open=state.purge_game_modal_open
            title="Delete game"
            name=name
            detail=detail
            effects=GAME_EFFECTS
            on_confirm=confirm
        />
    }
}

/// The stack transient notifications appear in.
///
/// One element for the whole app, and empty on purpose: `push_notification`
/// hands messages to it, and it owns their placement, timing and dismissal.
/// Previously this was a hand-placed `wa-callout` holding a single message, so
/// a second notification arriving replaced the first rather than stacking under
/// it.
#[component]
fn Toast() -> impl IntoView {
    // Bottom-end, where the hand-placed callout used to sit. The default
    // top-end would land the stack on the navbar, over the search field and the
    // notifications bell the toast is telling you to look at.
    view! { <wa-toast placement="bottom-end"></wa-toast> }
}
