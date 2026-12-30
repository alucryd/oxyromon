//! What a sort would do, for the web UI to show before it is confirmed. It is
//! decided by [`super::sort_system`] itself, stopped before it writes anything.

use super::*;
#[cfg(feature = "server")]
use indexmap::IndexMap;
use std::cell::RefCell;
#[cfg(feature = "server")]
use std::hash::{DefaultHasher, Hash, Hasher};

/// Where a file would go.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "server", derive(async_graphql::Enum))]
pub(crate) enum Destination {
    OneRegion,
    System,
    Trash,
}

/// Another release a planned file is of.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "server", derive(async_graphql::SimpleObject))]
pub(crate) struct SharedRelease {
    pub name: String,
    /// The rule that decided for it.
    pub why: String,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "server", derive(async_graphql::SimpleObject))]
pub(crate) struct PlannedMove {
    /// The game, or the release of a game, the file is of.
    pub release: String,
    /// Where the file is and would go, from the ROM directory.
    pub from: String,
    pub to: String,
    pub destination: Destination,
    /// Whether the file is copied there, for a game that shares it, rather than moved.
    pub copy: bool,
    /// Whether it leaves the Trash.
    pub restored: bool,
    /// The rule that decided.
    pub why: String,
    /// The other releases that share the file and its new place.
    pub shared_with: Vec<SharedRelease>,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
#[cfg_attr(feature = "server", derive(async_graphql::SimpleObject))]
pub(crate) struct SystemSortPlan {
    pub id: i64,
    pub name: String,
    /// The files that are already where they belong.
    pub unchanged: i64,
    pub moves: Vec<PlannedMove>,
    /// The games to be kept, wanted or ignored that were not, or no longer, and those
    /// that lose a ROM.
    pub changed_games: i64,
    /// Which those are, and what each becomes.
    #[cfg_attr(feature = "server", graphql(skip))]
    pub changes: Vec<(i64, i64)>,
    /// Those that lose a ROM, whose file is another game's, and that ROM.
    #[cfg_attr(feature = "server", graphql(skip))]
    pub replaced: Vec<(i64, i64)>,
    /// Whether the empty ZIPs that list its clones are to be written, or removed,
    /// where their parents' archives go.
    pub clone_stubs: bool,
}

#[cfg(feature = "server")]
#[derive(Debug, async_graphql::SimpleObject)]
pub(crate) struct SortPlan {
    /// Of all the systems' plans hold.
    pub fingerprint: String,
    pub systems: Vec<SystemSortPlan>,
}

#[cfg(feature = "server")]
impl SortPlan {
    pub(super) fn new(systems: Vec<SystemSortPlan>) -> Self {
        let mut hasher = DefaultHasher::new();
        systems.hash(&mut hasher);
        Self {
            fingerprint: format!("{:016x}", hasher.finish()),
            systems,
        }
    }
}

#[cfg(feature = "server")]
/// The regions of the settings, or those proposed in their place.
#[derive(Clone, Debug, async_graphql::InputObject)]
pub(crate) struct SortRegions {
    /// `REGIONS_ONE`, best first.
    pub one: Vec<String>,
    /// `REGIONS_ALL`.
    pub all: Vec<String>,
}

/// A release of the title a preview shows.
#[cfg(feature = "server")]
#[derive(Clone, Debug, PartialEq, Eq, async_graphql::SimpleObject)]
pub(crate) struct ExampleRelease {
    /// The game's.
    pub id: i64,
    pub name: String,
    /// Whether the library has all its files.
    pub owned: bool,
    pub destination: Destination,
    pub why: String,
}

/// One title of a system, and where a sort files each of its releases.
#[cfg(feature = "server")]
#[derive(Clone, Debug, PartialEq, Eq, async_graphql::SimpleObject)]
pub(crate) struct SortExample {
    pub system: String,
    pub releases: Vec<ExampleRelease>,
}

/// What the sort preferences do.
#[cfg(feature = "server")]
#[derive(Debug, async_graphql::SimpleObject)]
pub(crate) struct SortPreview {
    /// Null when no system can show one.
    pub example: Option<SortExample>,
    /// The systems whose releases 1G1R can't compare: their DATs don't group
    /// them, and `INFER_CLONES` is off.
    pub ungrouped: Vec<String>,
}

/// The sort under way, over all its systems.
#[derive(Default)]
pub(super) struct Run {
    /// Only an example is asked for.
    #[cfg(feature = "server")]
    exemplifying: bool,
    /// The game whose title is to be the example, or none to pick one.
    #[cfg(feature = "server")]
    example_of: Option<i64>,
    #[cfg(feature = "server")]
    example: Option<SortExample>,
    #[cfg(feature = "server")]
    proposed: Option<SortRegions>,
    /// Nothing is to be written, only planned.
    planning: bool,
    /// The systems' plans when planning, or when a reviewed one is to be kept to.
    plans: Vec<SystemSortPlan>,
    reviewed: bool,
    moved: usize,
    copied: usize,
    skipped: usize,
    /// When planning, what the sort would have written by now: the state of the
    /// games, and the ROMs whose file is another game's, with their games.
    sortings: HashMap<i64, i64>,
    unlinked: HashSet<i64>,
    lacking: HashSet<i64>,
}

tokio::task_local! {
    static RUN: RefCell<Run>;
}

pub(super) const CHANGED: &str =
    "The library or its settings changed since you reviewed this sort. Review it again";

fn note(change: impl FnOnce(&mut Run)) {
    let _ = RUN.try_with(|run| change(&mut run.borrow_mut()));
}

pub(super) fn is_planning() -> bool {
    RUN.try_with(|run| run.borrow().planning).unwrap_or(false)
}

/// Whether a system's plan is to be [`submit`]ted.
pub(super) fn is_plan_needed() -> bool {
    RUN.try_with(|run| run.borrow().planning || run.borrow().reviewed)
        .unwrap_or(false)
}

#[cfg(feature = "server")]
pub(super) fn is_exemplifying() -> bool {
    RUN.try_with(|run| run.borrow().exemplifying)
        .unwrap_or(false)
}

#[cfg(feature = "server")]
/// The regions proposed in the place of the setting `key`'s.
pub(super) fn proposed_regions(key: &str) -> Option<Vec<String>> {
    let proposed = RUN.try_with(|run| run.borrow().proposed.clone()).ok()??;
    match key {
        "REGIONS_ONE" => Some(proposed.one),
        "REGIONS_ALL" => Some(proposed.all),
        _ => None,
    }
}

/// Keeps the plan when planning. Fails when it is not the one reviewed.
pub(super) fn submit(plan: SystemSortPlan) -> Result<()> {
    RUN.with(|run| {
        let mut run = run.borrow_mut();
        if run.planning {
            run.plans.push(plan);
        } else if !run.plans.contains(&plan) {
            bail!(CHANGED);
        }
        Ok(())
    })
}

pub(super) fn note_moved() {
    note(|run| run.moved += 1);
}

pub(super) fn note_copied() {
    note(|run| run.copied += 1);
}

/// Files neither moved nor copied, as another has their place.
pub(super) fn note_skipped(count: usize) {
    note(|run| run.skipped += count);
}

/// One of those files moved after all.
pub(super) fn note_unskipped() {
    note(|run| run.skipped -= 1);
}

pub(super) fn note_sorting(game_id: i64, sorting: i64) {
    note(|run| {
        run.sortings.insert(game_id, sorting);
    });
}

/// The state of `game`, or the one the sort being planned gives it.
pub(super) fn sorting(game: &Game) -> i64 {
    RUN.try_with(|run| run.borrow().sortings.get(&game.id).copied())
        .ok()
        .flatten()
        .unwrap_or(game.sorting)
}

pub(super) fn note_unlinked(
    rom_ids: impl IntoIterator<Item = i64>,
    game_ids: impl IntoIterator<Item = i64>,
) {
    note(|run| {
        run.unlinked.extend(rom_ids);
        run.lacking.extend(game_ids);
    });
}

/// Whether the sort being planned unlinks this ROM from its file.
pub(super) fn is_unlinked(rom_id: i64) -> bool {
    RUN.try_with(|run| run.borrow().unlinked.contains(&rom_id))
        .unwrap_or(false)
}

/// The games as the sort being planned leaves them: incomplete once it unlinks one
/// of their ROMs.
pub(super) fn without_unlinked(mut games: Vec<Game>) -> Vec<Game> {
    note(|run| {
        for game in &mut games {
            if game.completion == Completion::Full as i64 && run.lacking.contains(&game.id) {
                game.completion = Completion::Partial as i64;
            }
        }
    });
    games
}

/// What sorting the systems `matches` selects would do now.
#[cfg(feature = "server")]
pub(crate) async fn plan(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<SortPlan> {
    let run = Run {
        planning: true,
        ..Default::default()
    };
    RUN.scope(RefCell::new(run), async {
        sort_systems(connection, matches, progress_bar).await?;
        Ok(SortPlan::new(RUN.with(RefCell::take).plans))
    })
    .await
}

/// Sorts the systems `matches` selects, when that does what the plan with the
/// fingerprint `reviewed` says and nothing else, and tells what it did.
#[cfg(feature = "server")]
pub(crate) async fn sort_reviewed(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
    reviewed: &str,
) -> Result<String> {
    let plan = plan(connection, matches, progress_bar).await?;
    if plan.fingerprint != reviewed {
        bail!(CHANGED);
    }
    let run = Run {
        plans: plan.systems,
        reviewed: true,
        ..Default::default()
    };
    RUN.scope(RefCell::new(run), async {
        let result = sort_systems(connection, matches, progress_bar).await;
        let Run {
            moved,
            copied,
            skipped,
            ..
        } = RUN.with(RefCell::take);
        let files = |count, done| match count {
            1 => format!("1 file {done}"),
            count => format!("{count} files {done}"),
        };
        let mut done = vec![];
        if moved > 0 || copied == 0 {
            done.push(files(moved, "moved"));
        }
        if copied > 0 {
            done.push(files(copied, "copied"));
        }
        if skipped > 0 {
            done.push(format!("{skipped} skipped as another file has the place"));
        }
        let message = done.join(", ");
        match result {
            Ok(()) => Ok(message),
            Err(e) if moved + copied + skipped > 0 => {
                Err(e.context(format!("{message}, then one failed")))
            }
            Err(e) => Err(e),
        }
    })
    .await
}

/// What the settings of a system, or the global ones, do to a title, with
/// `proposed` regions if any. The title is the one of the game `example_of`, or
/// one that shows the most of them.
#[cfg(feature = "server")]
pub(crate) async fn preview(
    connection: &mut SqliteConnection,
    system: Option<&System>,
    example_of: Option<i64>,
    proposed: Option<SortRegions>,
) -> Result<SortPreview> {
    let mut systems = find_sortable_systems(connection).await;
    match system {
        Some(system) => systems.retain(|sorted| sorted.id == system.id),
        // one with regions of its own says nothing of the global ones
        None => {
            let mut followers = vec![];
            for system in systems {
                let own = find_settings(connection, Some(system.id)).await;
                if !own
                    .iter()
                    .any(|setting| ["REGIONS_ONE", "REGIONS_ALL"].contains(&setting.key.as_str()))
                {
                    followers.push(system);
                }
            }
            systems = followers;
        }
    }

    let mut ungrouped = vec![];
    for system in systems.iter().filter(|system| !system.grouped) {
        let one_regions = match &proposed {
            Some(proposed) => proposed.one.clone(),
            None => get_list(connection, "REGIONS_ONE", Some(system.id)).await,
        };
        if !one_regions.is_empty() && !get_bool(connection, "INFER_CLONES", Some(system.id)).await {
            ungrouped.push(system.name.clone());
        }
    }

    if let Some(id) = example_of
        && let Some(game) = find_game_by_id_opt(connection, id).await?
        && systems.iter().any(|system| system.id == game.system_id)
    {
        systems.retain(|system| system.id == game.system_id);
    }
    // a library's own files make the example, if it has any
    let example_system = systems
        .iter()
        .find(|system| system.owned)
        .or(systems.first());
    let example = match example_system {
        Some(system) => {
            let run = Run {
                planning: true,
                exemplifying: true,
                example_of,
                proposed,
                ..Default::default()
            };
            let system = find_system_by_id(connection, system.id).await;
            RUN.scope(RefCell::new(run), async {
                let matches = subcommand().try_get_matches_from(["sort-roms", "--all", "--yes"])?;
                let progress_bar = ProgressBar::hidden();
                sort_one_system(connection, &matches, &progress_bar, &system).await?;
                anyhow::Ok(RUN.with(RefCell::take).example)
            })
            .await?
        }
        None => None,
    };
    Ok(SortPreview { example, ungrouped })
}

/// Keeps the title a preview shows, out of the `games` going to each place.
#[cfg(feature = "server")]
pub(super) fn submit_example(
    system: &System,
    games: &[(Destination, &[Game])],
    whys: &HashMap<i64, Why>,
    rules: &DiscardRules<'_>,
    clone_list_titles: &[CloneListTitle],
) {
    let by_id = games_by_id(games.iter().map(|(_, games)| *games));
    let grouped = by_id.values().any(|game| game.parent_id.is_some());
    let destinations: HashMap<i64, Destination> = games
        .iter()
        .flat_map(|(destination, games)| games.iter().map(|game| (game.id, *destination)))
        .collect();
    let games = by_id
        .values()
        .copied()
        .sorted_by_key(|game| (&game.name, game.id));
    // by title when nothing else groups them, even if the sort doesn't: what
    // it then does to each is the point
    let titles: Vec<Vec<Game>> = match grouped {
        true => {
            let mut titles: IndexMap<i64, Vec<Game>> = IndexMap::new();
            for game in games {
                let parent_id = game.parent_id.unwrap_or(game.id);
                titles.entry(parent_id).or_default().push(game.clone());
            }
            titles.into_values().collect()
        }
        false => group_games_by_title(games.cloned().collect(), clone_list_titles).0,
    };
    let owned = |game: &Game| game.completion == Completion::Full as i64;
    let example_of = RUN.with(|run| run.borrow().example_of);
    let shown = titles
        .iter()
        .find(|releases| releases.iter().any(|game| Some(game.id) == example_of))
        .or_else(|| {
            titles.iter().max_by_key(|releases| {
                let places: HashSet<Destination> =
                    releases.iter().map(|game| destinations[&game.id]).collect();
                (
                    releases.iter().any(owned),
                    // enough to compare, few enough to read
                    (2..=6).contains(&releases.len()),
                    places.len(),
                    releases.iter().filter(|game| owned(game)).count(),
                )
            })
        });
    let example = shown.map(|releases| SortExample {
        system: system.name.clone(),
        releases: releases
            .iter()
            .sorted_by_key(|game| (destinations[&game.id] as u8, &game.name))
            .map(|game| ExampleRelease {
                id: game.id,
                name: game.name.clone(),
                owned: owned(game),
                destination: destinations[&game.id],
                why: explain(system, &by_id, whys, rules, game),
            })
            .collect(),
    });
    note(|run| run.example = example);
}

/// What decided where a game goes, noted as each is.
pub(super) enum Why {
    /// 1G1R: elected, although a release ranked above it is missing.
    Elected { above: Option<i64> },
    /// 1G1R: another release was elected, if one was, and no region of this
    /// one is kept.
    NotElected { elected: Option<i64> },
    /// 1G1R or regions: one of its regions is kept.
    RegionKept,
    /// Regions: none of its regions is.
    RegionNotKept,
    /// One of the discard rules, or the languages.
    Discarded,
    /// Its type, BIOS, parent or clone.
    Arcade,
    /// No region is asked for.
    Everything,
}

/// The rules that discard a game, but for its languages, as [`trim_ignored_games`]
/// takes them.
pub(super) struct DiscardRules<'a> {
    pub releases: &'a [&'a str],
    pub flags: &'a [&'a str],
    pub categories: &'a [&'a str],
}

impl DiscardRules<'_> {
    /// The settings are called what the web UI does.
    fn explain(&self, game: &Game, arcade: bool) -> String {
        let trims = |languages, releases, flags, categories| {
            let games = vec![game.clone()];
            let (ignored, _) =
                trim_ignored_games(games, languages, releases, flags, categories, arcade);
            !ignored.is_empty()
        };
        let rule = if trims(&[], &[], &[], self.categories) {
            "Discard Categories lists its category"
        } else if trims(&[], self.releases, &[], &[]) {
            "Discard Releases lists its release status"
        } else if trims(&[], &[], self.flags, &[]) {
            "Discard Flags lists one of its flags"
        } else {
            "Languages lists none of its languages"
        };
        rule.to_owned()
    }
}

fn games_by_id<'a>(games: impl Iterator<Item = &'a [Game]>) -> HashMap<i64, &'a Game> {
    games.flatten().map(|game| (game.id, game)).collect()
}

/// Why `game`, one of the `games` of `system`, goes where it does.
fn explain(
    system: &System,
    games: &HashMap<i64, &Game>,
    whys: &HashMap<i64, Why>,
    rules: &DiscardRules<'_>,
    game: &Game,
) -> String {
    let name = |id: &i64| games.get(id).map_or("", |game| game.name.as_str());
    let missing = |id: &i64| {
        games
            .get(id)
            .is_some_and(|game| game.completion != Completion::Full as i64)
    };
    match whys.get(&game.id) {
        Some(Why::Elected { above: Some(id) }) => format!(
            "Picked for 1G1R. \"{}\" ranks higher, but you don't have it",
            name(id)
        ),
        Some(Why::Elected { above: None }) => {
            "Picked for 1G1R: the best release by your preferences".to_owned()
        }
        Some(Why::NotElected { elected: Some(id) }) if missing(id) => format!(
            "\"{}\" was picked for 1G1R, though you don't have it, and All Regions lists none of this release's regions",
            name(id)
        ),
        Some(Why::NotElected { elected: Some(id) }) => format!(
            "\"{}\" was picked for 1G1R, and All Regions lists none of this release's regions",
            name(id)
        ),
        Some(Why::NotElected { elected: None }) => {
            "Neither 1G1R Regions nor All Regions lists its regions".to_owned()
        }
        Some(Why::RegionKept) => "All Regions lists one of its regions".to_owned(),
        Some(Why::RegionNotKept) => "All Regions lists none of its regions".to_owned(),
        Some(Why::Discarded) => rules.explain(game, system.arcade),
        Some(Why::Arcade) => {
            let kind = match game {
                game if game.bios => "BIOS",
                game if game.parent_id.is_some() => "clone",
                _ => "parent",
            };
            match Sorting::from_i64(game.sorting) {
                Some(Sorting::Ignored) => format!(
                    "It is a {kind}, which neither REGIONS_ONE_ARCADE nor REGIONS_ALL_ARCADE lists"
                ),
                Some(Sorting::OneRegion) => format!("REGIONS_ONE_ARCADE lists {kind} sets"),
                _ => format!("REGIONS_ALL_ARCADE lists {kind} sets"),
            }
        }
        Some(Why::Everything) | None => "No region is set, so every game is kept".to_owned(),
    }
}

/// The plan of `system`: the `moves` its `games` are to make, and the `changes` of
/// their states.
#[allow(clippy::too_many_arguments)]
pub(super) fn system_plan(
    system: &System,
    games: &[&[Game]],
    whys: &HashMap<i64, Why>,
    rules: &DiscardRules<'_>,
    moves: &[RomfileMove<'_>],
    file_count: usize,
    rom_directory: &Path,
    changes: Vec<(i64, i64)>,
    replaced: Vec<(i64, i64)>,
    clone_stubs: bool,
) -> SystemSortPlan {
    let games = games_by_id(games.iter().copied());
    let relative = |path: &Path| {
        let path = path.strip_prefix(rom_directory).unwrap_or(path);
        path.display().to_string()
    };
    let moved: HashSet<i64> = moves
        .iter()
        .filter(|romfile_move| romfile_move.copy.is_none())
        .map(|romfile_move| romfile_move.romfile.id)
        .collect();
    let moves = moves
        .iter()
        .filter_map(|romfile_move| {
            let mut sharing = romfile_move
                .game_ids
                .iter()
                .unique()
                .filter_map(|id| games.get(id));
            let game = sharing.next()?;
            let destination = match Sorting::from_i64(game.sorting) {
                Some(Sorting::OneRegion) => Destination::OneRegion,
                Some(Sorting::Ignored) => Destination::Trash,
                _ => Destination::System,
            };
            let was_trashed = is_in_trash(Path::new(&romfile_move.romfile.path));
            Some(PlannedMove {
                release: game.name.clone(),
                // a copy is made once the file is where it stays
                from: relative(romfile_move.copy.as_ref().unwrap_or(&romfile_move.source)),
                to: relative(&romfile_move.path),
                destination,
                copy: romfile_move.copy.is_some(),
                restored: was_trashed && destination != Destination::Trash,
                why: explain(system, &games, whys, rules, game),
                shared_with: sharing
                    .map(|game| SharedRelease {
                        name: game.name.clone(),
                        why: explain(system, &games, whys, rules, game),
                    })
                    .collect(),
            })
        })
        .collect();
    let changed_games = changes.iter().chain(&replaced).map(|(id, _)| id);
    let changed_games = changed_games.unique().count() as i64;
    SystemSortPlan {
        id: system.id,
        name: system.name.clone(),
        unchanged: (file_count - moved.len()) as i64,
        moves,
        changed_games,
        changes,
        replaced,
        clone_stubs,
    }
}
