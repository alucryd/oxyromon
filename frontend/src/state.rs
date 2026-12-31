//! Global reactive state.
//!
//! `AppState` is `Copy` (signals and memos both are), provided once at the app
//! root via `provide_context` and pulled back with `expect_context` in any
//! component.
//!
//! Source state is held in `RwSignal`s; everything the views derive from it —
//! the filtered lists, the counts — is a `Memo` that pulls from those sources
//! when read, rather than something an effect has to push into place after
//! every change.

use leptos::prelude::*;

use std::ops::ControlFlow;

use leptos::task::spawn_local;

use crate::api::{fetch_library_stats, fetch_roms, fetch_systems, stream_games};
use crate::link::Link;
use crate::model::{
    ActiveJob, Game, ImportReport, LibraryStats, Rom, Romfile, System, SystemGameCounts,
};
use crate::notify::Notifier;

// Setting keys (mirror store.js).
pub const ONE_REGIONS_KEY: &str = "REGIONS_ONE";
pub const ALL_REGIONS_KEY: &str = "REGIONS_ALL";
pub const LANGUAGES_ALL_KEY: &str = "LANGUAGES_ALL";
pub const LANGUAGES_ONE_KEY: &str = "LANGUAGES_ONE";
pub const ELECTION_ORDER_KEY: &str = "ELECTION_ORDER";
pub const DISCARD_RELEASES_KEY: &str = "DISCARD_RELEASES";
pub const DISCARD_FLAGS_KEY: &str = "DISCARD_FLAGS";
pub const DISCARD_CATEGORIES_KEY: &str = "DISCARD_CATEGORIES";
pub const STRICT_ONE_REGIONS_KEY: &str = "REGIONS_ONE_STRICT";
pub const INFER_CLONES_KEY: &str = "INFER_CLONES";
pub const PREFER_PARENTS_KEY: &str = "PREFER_PARENTS";
pub const PREFER_FORMAT_KEY: &str = "PREFER_FORMAT";
pub const PREFER_REGIONS_KEY: &str = "PREFER_REGIONS";
pub const PREFER_VERSIONS_KEY: &str = "PREFER_VERSIONS";
pub const PREFER_FLAGS_KEY: &str = "PREFER_FLAGS";
pub const ROM_DIRECTORY_KEY: &str = "ROM_DIRECTORY";
pub const TMP_DIRECTORY_KEY: &str = "TMP_DIRECTORY";
pub const GAME_SUBFOLDERS_KEY: &str = "GAME_SUBFOLDERS";
pub const CUSTOM_SYSTEM_KEY: &str = "CUSTOM_SYSTEM";
pub const GROUP_SUBSYSTEMS_KEY: &str = "GROUP_SUBSYSTEMS";
pub const ONE_REGIONS_SUBFOLDERS_KEY: &str = "REGIONS_ONE_SUBFOLDERS";
pub const ALL_REGIONS_SUBFOLDERS_KEY: &str = "REGIONS_ALL_SUBFOLDERS";
pub const ORE_STORE_KEY: &str = "ORE_STORE";
pub const ORE_STORE_BATCH_KEY: &str = "ORE_STORE_BATCH";
pub const ORE_STORE_PARITY_KEY: &str = "ORE_STORE_PARITY";
pub const ORE_PROFILE_KEY: &str = "ORE_PROFILE";
pub const ORE_COMPRESSION_ALGORITHM_KEY: &str = "ORE_COMPRESSION_ALGORITHM";

pub const GAME_SUBFOLDERS_CHOICES: [&str; 3] = ["never", "multiple", "always"];
pub const PREFER_REGIONS_CHOICES: [&str; 3] = ["none", "broad", "narrow"];
pub const PREFER_VERSIONS_CHOICES: [&str; 3] = ["none", "new", "old"];
pub const PREFER_FORMAT_CHOICES: [&str; 11] = [
    "ORIGINAL", "7Z", "CHD", "CSO", "JB", "NSZ", "ORE", "RVZ", "WUX", "ZIP", "ZSO",
];
pub const SUBFOLDER_SCHEMES_CHOICES: [&str; 2] = ["none", "alpha"];
pub const ORE_STORE_BATCH_CHOICES: [&str; 2] = ["run", "game"];
pub const ORE_COMPRESSION_ALGORITHM_CHOICES: [&str; 3] = ["auto", "zstd", "lzma2"];
pub const ORE_PROFILE_CHOICES: [&str; 2] = ["stream", "archive"];

/// Height of one row, in pixels. The games list is virtualized, so this has to
/// match the CSS (`--row-height` in `styles.css`) exactly.
pub const ROW_HEIGHT: f64 = 40.0;

impl System {
    /// Wanted, incomplete or complete.
    fn completion_index(&self) -> usize {
        match self.completion {
            2 => 2,
            1 => 1,
            _ => 0,
        }
    }
}

/// Every system, then those of each completion.
pub fn system_counts(systems: &[System]) -> (usize, [usize; 3]) {
    let mut counts = [0; 3];
    for system in systems {
        counts[system.completion_index()] += 1;
    }
    (systems.len(), counts)
}

impl Game {
    // Wanted, incomplete or complete. Unknown API values stay visible but don't
    // belong to a named count.
    fn completion_index(&self) -> Option<usize> {
        usize::try_from(self.completion)
            .ok()
            .filter(|&index| index < 3)
    }

    /// Picked by a 1G1R sort.
    pub fn is_one_region(&self) -> bool {
        self.sorting == 1
    }

    /// Discarded by a sort.
    pub fn is_ignored(&self) -> bool {
        self.sorting == 2
    }

    fn is_listed(&self, one_region: bool) -> bool {
        !self.is_ignored() && (!one_region || self.is_one_region())
    }
}

/// The part of the library a narrow window shows, from the systems to the
/// files of a game.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Pane {
    Systems,
    Games,
    Details,
}

impl Pane {
    /// As the stylesheet and the panes' ids name it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Systems => "systems",
            Self::Games => "games",
            Self::Details => "details",
        }
    }
}

/// The games one of the library's totals counts.
#[derive(Clone, Copy, PartialEq)]
pub enum Total {
    Complete,
    Incomplete,
    Wanted,
    Ignored,
}

impl Total {
    pub fn label(self) -> &'static str {
        match self {
            Self::Complete => "Complete",
            Self::Incomplete => "Incomplete",
            Self::Wanted => "Wanted",
            Self::Ignored => "Ignored",
        }
    }

    pub fn of(self, counts: &SystemGameCounts) -> i64 {
        match self {
            Self::Complete => counts.complete,
            Self::Incomplete => counts.incomplete,
            Self::Wanted => counts.wanted,
            Self::Ignored => counts.ignored,
        }
    }
}

/// Every game the list may hold, then those of each completion.
pub fn completion_counts(games: &[Game], one_region: bool) -> (usize, [usize; 3]) {
    let mut total = 0;
    let mut counts = [0; 3];
    for game in games.iter().filter(|game| game.is_listed(one_region)) {
        total += 1;
        if let Some(index) = game.completion_index() {
            counts[index] += 1;
        }
    }
    (total, counts)
}

#[derive(Clone, PartialEq)]
struct GameFilter {
    completion: Option<usize>,
    one_region: bool,
    needle: String,
}

impl GameFilter {
    fn keep(&self, game: &Game) -> bool {
        game.is_listed(self.one_region)
            && (self.completion.is_none()
                || game.completion_index().is_none()
                || game.completion_index() == self.completion)
            && self.is_named(game)
    }

    /// The ignored games are listed apart, whatever their completion.
    fn keep_ignored(&self, game: &Game) -> bool {
        game.is_ignored() && self.is_named(game)
    }

    fn is_named(&self, game: &Game) -> bool {
        self.needle.is_empty() || game.name_lower.contains(&self.needle)
    }
}

/// Global reactive state.
///
/// Fields are split into *sources* — the things that are fetched or that the
/// user drives directly — and *derived* values, which are [`Memo`]s recomputed
/// from those sources on demand. Nothing writes a derived field; adding a new
/// view of the data means adding a memo, not another effect that has to
/// remember to fire.
/// A system, and the id and name of one of its games, or all.
pub type ExportTarget = (i64, Option<(i64, String)>);

#[derive(Clone, Copy)]
pub struct AppState {
    // === Sources ===

    // Selection.
    pub system_id: RwSignal<i64>,
    pub game_id: RwSignal<i64>,
    /// The game to select once its system is, then to scroll to once the list
    /// has it; see [`AppState::show_game`].
    pub next_game_id: RwSignal<Option<i64>>,
    pub revealed_game_id: RwSignal<Option<i64>>,
    /// The selection to restore, until its system and its game are found; see
    /// [`crate::link`].
    pub link: RwSignal<Option<Link>>,
    pub purging_system_id: RwSignal<i64>,
    pub sorting_system_id: RwSignal<i64>,
    pub checking_system_id: RwSignal<i64>,
    pub purging_irds_system_id: RwSignal<i64>,
    pub generating_playlists: RwSignal<bool>,
    pub purging_roms: RwSignal<bool>,
    /// Why the last purge of ROM files failed, if it did.
    pub purge_roms_error: RwSignal<Option<String>>,
    pub purging_game_id: RwSignal<i64>,

    /// Fired when the server has changed the data behind the selection, to
    /// fetch it again without changing the selection; see [`AppState::refresh`].
    pub refresh: Trigger,

    /// The pane last opened, and the one a narrow window shows: that one, or
    /// the last before it that has something to show.
    pub opened_pane: RwSignal<Pane>,
    pub pane: Memo<Pane>,

    // Filters.
    pub system_completion: RwSignal<Option<usize>>,
    pub system_name_filter: RwSignal<String>,
    /// One completion, or all of them.
    pub completion: RwSignal<Option<usize>>,
    /// Only the games a 1G1R sort picked.
    pub one_region: RwSignal<bool>,
    pub name_filter: RwSignal<String>,

    // Modals.
    pub download_dat_modal_open: RwSignal<bool>,
    pub import_dat_modal_open: RwSignal<bool>,
    pub import_rom_modal_open: RwSignal<bool>,
    /// The system the import dialog matches files against, all when none; see
    /// [`AppState::open_rom_import`].
    pub import_rom_system_id: RwSignal<Option<i64>>,
    pub purge_rom_modal_open: RwSignal<bool>,
    pub verify_modal_open: RwSignal<bool>,
    /// The system the verify dialog is about, all when none.
    pub verify_modal_system_id: RwSignal<Option<i64>>,
    pub sort_modal_open: RwSignal<bool>,
    /// The system the sort dialog reviews, all when none.
    pub sort_modal_system_id: RwSignal<Option<i64>>,
    pub purge_game_modal_open: RwSignal<bool>,
    /// The game the purge dialog is about, picked from its row's menu.
    pub purge_game_target: RwSignal<Option<Game>>,
    pub game_info_open: RwSignal<bool>,
    /// The game the info dialog is about, picked from its row's menu.
    pub game_info_target: RwSignal<Option<Game>>,
    pub rom_info_open: RwSignal<bool>,
    /// The ROM the info dialog is about, picked from its row. Every field
    /// it shows is already in the row, so this carries the whole ROM.
    pub rom_info_target: RwSignal<Option<Rom>>,
    pub export_modal_open: RwSignal<bool>,
    /// The system the export dialog is about, and one of its games, by id and
    /// name, or all.
    pub export_modal_target: RwSignal<Option<ExportTarget>>,
    pub convert_rom_modal_open: RwSignal<bool>,
    pub convert_rom_system_id: RwSignal<i64>,
    pub import_patch_modal_open: RwSignal<bool>,
    pub import_patch_system_id: RwSignal<i64>,
    pub import_ird_modal_open: RwSignal<bool>,
    pub import_ird_system_id: RwSignal<i64>,
    pub settings_modal_open: RwSignal<bool>,
    pub about_modal_open: RwSignal<bool>,
    pub total_modal_open: RwSignal<bool>,
    pub ignored_modal_open: RwSignal<bool>,
    /// The total whose games are listed system by system.
    pub total: RwSignal<Total>,

    // Notifications + transient toast.
    pub notifier: Notifier,
    pub active_jobs: RwSignal<Vec<ActiveJob>>,

    // === Async data ===
    //
    // The games and roms resources re-run whenever the selection they
    // read changes, so nothing has to remember to kick off a fetch; they are
    // reached only through the memos below. The systems resource reads no
    // signal, so it is kept here to be refetched explicitly when an SSE event
    // says the set of systems changed.
    pub systems_resource: LocalResource<Option<Vec<System>>>,
    pub systems_failed: Memo<bool>,
    pub games_failed: RwSignal<bool>,
    pub roms_failed: Memo<bool>,

    /// Games of the selected system, growing as chunks arrive. Not a resource:
    /// a resource resolves to one value, and the point here is to be usable
    /// before the last chunk lands. Exposed so the list can clone just the rows
    /// it is about to draw.
    pub games: RwSignal<Vec<Game>>,
    /// The system those are of, which follows the selected one.
    pub games_system_id: RwSignal<i64>,
    /// Whether the rows on screen are old ones, left there until a refresh has
    /// the new ones.
    pub refreshing_games: RwSignal<bool>,

    // === Derived ===
    /// Lists rendered in full; these are bounded by one system or one game.
    pub systems: Memo<Vec<System>>,
    pub filtered_systems: Memo<Vec<System>>,
    pub roms: Memo<Vec<Rom>>,

    /// Every distinct romfile of the selected game, deduplicated by path.
    pub romfiles: Memo<Vec<Romfile>>,

    /// Indices into `games_resource` of the games matching the filters, in
    /// order. A system can hold tens of thousands of games, so the list is
    /// kept as indices and the visible window is cloned out at draw time.
    pub filtered_games: Memo<Vec<usize>>,
    /// The ignored games the search lets through, as indices too.
    pub ignored_games: Memo<Vec<usize>>,

    /// The whole library's figures, for the statistics card.
    pub library: Memo<LibraryStats>,

    /// Set for the duration of each fetch, by the resource wrappers above.
    pub loading_systems: RwSignal<bool>,
    pub loading_games: RwSignal<bool>,
    pub loading_roms: RwSignal<bool>,
    pub loading_library: RwSignal<bool>,
}

impl AppState {
    /// Open the export dialog for a system, or one of its games.
    pub fn open_export(&self, system_id: i64, game: Option<(i64, String)>) {
        self.export_modal_target.set(Some((system_id, game)));
        self.export_modal_open.set(true);
    }

    /// Must be called inside a reactive owner (i.e. from a component), since it
    /// creates the resources and derived memos.
    pub fn new() -> Self {
        // --- Sources ---
        let system_id = RwSignal::new(-1);
        let game_id = RwSignal::new(-1);
        let purging_system_id = RwSignal::new(-1);
        let sorting_system_id = RwSignal::new(-1);
        let checking_system_id = RwSignal::new(-1);
        let purging_irds_system_id = RwSignal::new(-1);
        let generating_playlists = RwSignal::new(false);
        let purging_roms = RwSignal::new(false);
        let purge_roms_error = RwSignal::new(None);
        let purging_game_id = RwSignal::new(-1);
        let refresh = Trigger::new();

        let opened_pane = RwSignal::new(Pane::Systems);
        let pane = Memo::new(move |_| match opened_pane.get() {
            _ if system_id.get() < 0 => Pane::Systems,
            Pane::Details if game_id.get() < 0 => Pane::Games,
            pane => pane,
        });

        let system_completion = RwSignal::new(None);
        let system_name_filter = RwSignal::new(String::new());
        let completion = RwSignal::new(None);
        let one_region = RwSignal::new(false);
        let name_filter = RwSignal::new(String::new());

        // Built before the resources, which report their failures through it.
        let notifier = Notifier::new();

        // --- Async data ---
        //
        // Leptos 0.8 exposes no public `loading()` on a resource, and keeps the
        // previous value while a refetch is in flight, so each fetch drives its
        // own flag. The memos below read it to blank a list while it reloads
        // rather than leave the previous selection's rows on screen.
        let loading_systems = RwSignal::new(true);
        let systems_resource = LocalResource::new(move || {
            loading_systems.set(true);
            async move {
                let systems = fetch_systems(notifier).await;
                loading_systems.set(false);
                systems
            }
        });

        // Games stream in rather than arriving whole; see the field comment.
        // Each run takes a generation, so a stream whose system has since been
        // deselected can tell that it should stop appending.
        let loading_games = RwSignal::new(true);
        let games = RwSignal::new(Vec::<Game>::new());
        let games_system_id = RwSignal::new(-1);
        let refreshing_games = RwSignal::new(false);
        let games_failed = RwSignal::new(false);
        let games_generation = RwSignal::new(0u64);
        //
        // A refresh of the same system keeps the rows on screen and swaps the
        // new ones in once they are all here, so the list neither blanks nor
        // loses its scroll position.
        Effect::new(move |previous: Option<i64>| {
            refresh.track();
            let system_id = system_id.get();
            let refreshing = previous == Some(system_id);
            let generation = games_generation.get_untracked().wrapping_add(1);
            games_generation.set(generation);
            refreshing_games.set(refreshing);
            if !refreshing {
                games.set(Vec::new());
                loading_games.set(true);
                games_system_id.set(system_id);
            }
            spawn_local(async move {
                let mut fresh = Vec::new();
                let success = stream_games(notifier, system_id, |chunk| {
                    if games_generation.get_untracked() != generation {
                        return ControlFlow::Break(());
                    }
                    if refreshing {
                        fresh.extend(chunk);
                    } else {
                        games.update(|games| games.extend(chunk));
                    }
                    ControlFlow::Continue(())
                })
                .await;
                if games_generation.get_untracked() == generation {
                    games_failed.set(!success);
                    if refreshing && success {
                        games.set(fresh);
                    }
                    loading_games.set(false);
                    refreshing_games.set(false);
                }
            });
            system_id
        });

        let loading_roms = RwSignal::new(true);
        let shown_game = StoredValue::new(None::<i64>);
        let roms_resource = LocalResource::new(move || {
            refresh.track();
            // Only the game selection drives this. Changing system resets the
            // game to the sentinel, which re-runs this anyway; tracking the
            // system as well would first fire a doomed fetch pairing the new
            // system with the game selected under the old one.
            let game_id = game_id.get();
            let system_id = system_id.get_untracked();
            // Only a different game blanks the list; a refresh leaves the rows
            // up until the new ones replace them.
            if shown_game.get_value() != Some(game_id) {
                shown_game.set_value(Some(game_id));
                loading_roms.set(true);
            }
            async move {
                let roms = fetch_roms(notifier, game_id, system_id).await;
                loading_roms.set(false);
                roms
            }
        });

        // Library-wide, so only a refresh asks again, not a selection.
        let loading_library = RwSignal::new(true);
        let library_resource = LocalResource::new(move || {
            refresh.track();
            loading_library.set(true);
            async move {
                let stats = fetch_library_stats(notifier).await;
                loading_library.set(false);
                stats
            }
        });

        let library = Memo::new(move |_| library_resource.map(|stats| *stats).unwrap_or_default());

        // --- Derived ---

        let systems_failed =
            Memo::new(move |_| systems_resource.map(Option::is_none).unwrap_or(false));
        let roms_failed = Memo::new(move |_| roms_resource.map(Option::is_none).unwrap_or(false));
        let systems = Memo::new(move |_| {
            systems_resource
                .map(Clone::clone)
                .flatten()
                .unwrap_or_default()
        });

        let filtered_systems = Memo::new(move |_| {
            let completion = system_completion.get();
            let needle = system_name_filter.get().to_lowercase();
            systems.with(|systems| {
                let kept = |system: &&System| {
                    completion.is_none_or(|index| system.completion_index() == index)
                        && system.name.to_lowercase().contains(&needle)
                };
                systems.iter().filter(kept).cloned().collect::<Vec<_>>()
            })
        });

        let game_filter = Memo::new(move |_| GameFilter {
            completion: completion.get(),
            one_region: one_region.get(),
            needle: name_filter.get().to_lowercase(),
        });
        // Indices rather than games: this recomputes on every keystroke in the
        // name filter, and a full arcade set is tens of thousands of entries.
        // No blanking while loading: the whole point of streaming is that the
        // rows already in hand stay on screen while the rest arrive.
        let filtered_games = Memo::new(move |_| {
            game_filter.with(|filter| {
                games.with(|games| {
                    games
                        .iter()
                        .enumerate()
                        .filter(|(_, game)| filter.keep(game))
                        .map(|(index, _)| index)
                        .collect()
                })
            })
        });

        let ignored_games = Memo::new(move |_| {
            game_filter.with(|filter| {
                games.with(|games| {
                    let kept =
                        |(index, game): (usize, &Game)| filter.keep_ignored(game).then_some(index);
                    games.iter().enumerate().filter_map(kept).collect()
                })
            })
        });

        let roms = Memo::new(move |_| {
            if loading_roms.get() {
                return Vec::new();
            }
            roms_resource
                .map(Clone::clone)
                .flatten()
                .unwrap_or_default()
        });

        let romfiles = Memo::new(move |_| {
            if loading_roms.get() {
                return Vec::new();
            }
            roms_resource
                .map(|roms| {
                    let mut romfiles: Vec<Romfile> = roms
                        .iter()
                        .flatten()
                        .filter_map(|rom| rom.romfile.clone())
                        .collect();
                    romfiles.sort_by(|a, b| a.path.cmp(&b.path));
                    romfiles.dedup_by(|a, b| a.path == b.path);
                    romfiles
                })
                .unwrap_or_default()
        });

        Self {
            system_id,
            game_id,
            next_game_id: RwSignal::new(None),
            revealed_game_id: RwSignal::new(None),
            link: RwSignal::new(None),
            purging_system_id,
            sorting_system_id,
            checking_system_id,
            purging_irds_system_id,
            generating_playlists,
            purging_roms,
            purge_roms_error,
            purging_game_id,
            refresh,

            opened_pane,
            pane,

            system_completion,
            system_name_filter,
            completion,
            one_region,
            name_filter,

            download_dat_modal_open: RwSignal::new(false),
            import_dat_modal_open: RwSignal::new(false),
            import_rom_modal_open: RwSignal::new(false),
            import_rom_system_id: RwSignal::new(None),
            purge_rom_modal_open: RwSignal::new(false),
            verify_modal_open: RwSignal::new(false),
            verify_modal_system_id: RwSignal::new(None),
            sort_modal_open: RwSignal::new(false),
            sort_modal_system_id: RwSignal::new(None),
            purge_game_modal_open: RwSignal::new(false),
            purge_game_target: RwSignal::new(None),
            game_info_open: RwSignal::new(false),
            game_info_target: RwSignal::new(None),
            rom_info_open: RwSignal::new(false),
            rom_info_target: RwSignal::new(None),
            export_modal_open: RwSignal::new(false),
            export_modal_target: RwSignal::new(None),
            convert_rom_modal_open: RwSignal::new(false),
            convert_rom_system_id: RwSignal::new(-1),
            import_patch_modal_open: RwSignal::new(false),
            import_patch_system_id: RwSignal::new(-1),
            import_ird_modal_open: RwSignal::new(false),
            import_ird_system_id: RwSignal::new(-1),
            settings_modal_open: RwSignal::new(false),
            about_modal_open: RwSignal::new(false),
            total_modal_open: RwSignal::new(false),
            ignored_modal_open: RwSignal::new(false),
            total: RwSignal::new(Total::Complete),

            notifier,
            active_jobs: RwSignal::new(Vec::new()),

            systems_resource,
            systems_failed,
            games_failed,
            roms_failed,
            games,
            games_system_id,
            refreshing_games,

            systems,
            filtered_systems,
            roms,
            romfiles,
            filtered_games,
            ignored_games,

            library,

            loading_systems,
            loading_games,
            loading_roms,
            loading_library,
        }
    }

    pub fn clear_system_filters(&self) {
        self.system_name_filter.set(String::new());
        self.system_completion.set(None);
    }

    pub fn clear_filters(&self) {
        self.name_filter.set(String::new());
        self.completion.set(None);
        self.one_region.set(false);
    }

    /// Drop the filters of the systems if they hide this one, which something
    /// else than its row opens.
    pub fn reveal_system(&self, id: i64) {
        let shown = self
            .filtered_systems
            .with_untracked(|systems| systems.iter().any(|system| system.id == id));
        if !shown {
            self.clear_system_filters();
        }
    }

    /// Whether the systems were fetched, be there none.
    pub fn systems_loaded(&self) -> bool {
        self.systems_resource
            .map(Option::is_some)
            .unwrap_or_default()
    }

    /// The name of a system in the list.
    pub fn system_name(&self, id: i64) -> String {
        self.systems.with(|systems| {
            let system = systems.iter().find(|system| system.id == id);
            system.map(|system| system.name.clone()).unwrap_or_default()
        })
    }

    /// Select a game of any system, whatever the filters, and scroll to it.
    pub fn show_game(&self, system_id: i64, game_id: i64) {
        self.link.set(None);
        self.clear_filters();
        self.next_game_id.set(Some(game_id));
        self.revealed_game_id.set(Some(game_id));
        self.reveal_system(system_id);
        // selecting a system deselects its game, or selects the next one
        self.system_id.set(system_id);
        self.opened_pane.set(Pane::Details);
    }

    /// Show the games of a system one of the library's totals counts.
    pub fn show_total(&self, system_id: i64, total: Total) {
        self.clear_filters();
        match total {
            Total::Complete => self.completion.set(Some(2)),
            Total::Incomplete => self.completion.set(Some(1)),
            Total::Wanted => self.completion.set(Some(0)),
            Total::Ignored => self.ignored_modal_open.set(true),
        }
        // the total may leave the selected game out
        self.game_id.set(-1);
        self.reveal_system(system_id);
        self.open_system(system_id);
    }

    /// Select a system and show its games. The selected one keeps its game.
    pub fn open_system(&self, system_id: i64) {
        self.link.set(None);
        if self.system_id.get_untracked() != system_id {
            self.system_id.set(system_id);
        }
        self.opened_pane.set(Pane::Games);
    }

    pub fn open_game(&self, game_id: i64) {
        self.link.set(None);
        self.game_id.set(game_id);
        self.opened_pane.set(Pane::Details);
    }

    /// Open the import dialog, set to match files against one system or all.
    pub fn open_rom_import(&self, system_id: Option<i64>) {
        self.import_rom_system_id.set(system_id);
        self.import_rom_modal_open.set(true);
    }

    /// Fetch everything on screen again, keeping the selection: for when the
    /// server has just changed it, by an import, a sort or a purge, or may have
    /// while the event stream was down.
    pub fn refresh(&self) {
        self.systems_resource.refetch();
        self.refresh.notify();
    }
}

/// What to do next after a ROM import.
#[derive(Clone, Copy)]
pub enum ImportAction {
    ShowGame { system_id: i64, game_id: i64 },
    CheckDat,
}

impl ImportAction {
    /// The one that fits the whole import, if one does.
    pub fn of(import: &ImportReport) -> Option<Self> {
        match import.games.as_slice() {
            [game] => Some(Self::ShowGame {
                system_id: game.system_id,
                game_id: game.id,
            }),
            [] if import.is_missing_dat() => Some(Self::CheckDat),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ShowGame { .. } => "Show game",
            Self::CheckDat => "Check DAT and system",
        }
    }

    pub fn run(self, state: AppState) {
        match self {
            Self::ShowGame { system_id, game_id } => state.show_game(system_id, game_id),
            Self::CheckDat => state.import_rom_modal_open.set(true),
        }
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

/// Split a `|`-separated list value into a `Vec<String>` (mirrors `splitList`).
pub fn split_list(value: &Option<String>) -> Vec<String> {
    match value {
        Some(v) if !v.is_empty() => v.split('|').map(|s| s.to_string()).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests;
