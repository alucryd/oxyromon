use super::alloy::{is_recipe, payload};
use super::common::*;
use super::config::*;
use super::database::*;
use super::mimetype::{ARCHIVE_EXTENSIONS, NON_ORIGINAL_EXTENSIONS, ZIP_EXTENSION, has_extension};
use super::model::*;
use super::progress::*;
use super::prompt::*;
use super::util::*;
use anyhow::{Context, Result, bail};
use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::ProgressBar;
use itertools::Itertools;
use num_traits::FromPrimitive;
use rayon::prelude::*;
use regex::{Regex, RegexSet};
use shiratsu_naming::naming::nointro::{NoIntroName, NoIntroToken, NoIntroVersion};
use shiratsu_naming::naming::{FlagType, TokenizedName};
use shiratsu_naming::region::Region;
use sqlx::sqlite::SqliteConnection;
use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, hash_map::Entry};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::LazyLock;
use std::time::Duration;
use strum::{IntoEnumIterator, VariantNames};

mod plan;
#[cfg(feature = "server")]
use plan::Destination;
use plan::{DiscardRules, Why};
#[cfg(feature = "server")]
pub(crate) use plan::{SortPlan, SortPreview, SortRegions, plan, preview, sort_reviewed};

pub static LANGUAGE_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Z][a-z]").unwrap());
pub static VARIANT_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Z]{2}").unwrap());

/// Flags that only tell editions of a game apart, which `INFER_CLONES` leaves
/// out of a game's title: budget lines and reissues, limited editions and
/// bundles, dump and distribution details, and demos. Igir and Retool leave out
/// much the same when they group games by name.
const EDITION_FLAGS: &[&str] = &[
    // budget lines and reissues
    r".*\bbest\b.*",
    "bps the choice",
    "budget",
    ".*classics",
    ".*essentials",
    "fukkokuban",
    "fukyuuban.*",
    "greatest hits",
    "hit squad.*",
    r"honkakuha de \d+",
    "kixx.*",
    "major wave",
    "mega hits!",
    "platinum",
    r".*\bprice\b.*",
    "psone books",
    "recalled",
    "renkaban",
    "reprint",
    ".*rerelease",
    "sold out.*",
    "spike library",
    "ultimate hits",
    r".*\bvalue\b.*",
    "xplosiv",
    // limited editions and bundles
    ".* box",
    ".* pack",
    ".* set",
    ".*collector's.*",
    ".*deluxe.*",
    ".*doukon.*",
    ".*gentei.*",
    ".*limited.*",
    ".*premium.*",
    ".*seisanban.*",
    ".*shokai.*",
    ".*shoten.*",
    ".*taiouban.*",
    ".*tokubetsu.*",
    "special edition",
    // dumps and distribution
    "aftermarket",
    "alt( .*)?",
    "covermount",
    "culture publishers",
    "digital release",
    "disney classic games",
    "edc",
    "evercade",
    "hibaihin",
    "lodgenet",
    "magazine",
    "made in .*",
    "no edc",
    "not for resale",
    r".*\boem",
    "pirate",
    r"review (code|kit \d+)",
    "steam",
    "switch online",
    "unl",
    ".*virtual console",
    // serials, Sega ring codes and dates
    r"[a-z]{4}-\d{5}",
    r"(\d{1,2}[abcmrs]+\d?,? ?)+",
    r"re?-?\d*",
    r"\d{4}-\d{2}-\d{2}",
    r"\d{8}",
    // demos
    r".*\bdemo\b.*",
    ".*kiosk.*",
    "otameshi.*",
    "preview",
    "sample",
    ".*taikenban.*",
    "trial.*",
];

static EDITION_FLAGS_REGEX: LazyLock<RegexSet> = LazyLock::new(|| {
    RegexSet::new(EDITION_FLAGS.iter().map(|flag| format!("(?i)^(?:{flag})$"))).unwrap()
});

/// A flag naming a disc or an add-on of its own stays in a game's title, even
/// one that reads like an edition, such as "Premium Pack Bonus Disc"
static DISTINCT_FLAG_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:add-?on|bonus|disc|disk|dlc|expansion|map|mission)\b").unwrap()
});

/// The flags ending a clone list search term, such as ` (Disc 1) (Premium Box)`
static TRAILING_FLAGS_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?: \([^()]*\))+$").unwrap());

pub fn subcommand() -> Command {
    Command::new("sort-roms")
        .about("Sort ROM files according to region and version preferences")
        .arg(
            Arg::new("REGIONS_ALL")
                .short('r')
                .long("regions")
                .help("Set the regions to keep (unordered)")
                .required(false)
                .num_args(1..),
        )
        .arg(
            Arg::new("REGIONS_ALL_SUBFOLDERS")
                .long("subfolders")
                .help("Set the subfolders scheme for games")
                .required(false)
                .num_args(1)
                .value_parser(PossibleValuesParser::new(SubfolderScheme::VARIANTS)),
        )
        .arg(
            Arg::new("REGIONS_ONE")
                .short('o')
                .long("1g1r")
                .help("Set the 1G1R regions to keep (ordered)")
                .required(false)
                .num_args(1..),
        )
        .arg(
            Arg::new("REGIONS_ONE_SUBFOLDERS")
                .long("1g1r-subfolders")
                .help("Set the subfolders scheme for 1G1R games")
                .required(false)
                .num_args(1)
                .value_parser(PossibleValuesParser::new(SubfolderScheme::VARIANTS)),
        )
        .arg(
            Arg::new("WANTED")
                .short('w')
                .long("wanted")
                .help("Show wanted games")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("ALL")
                .short('a')
                .long("all")
                .help("Sort all systems")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("SYSTEM")
                .short('s')
                .long("system")
                .help(super::SYSTEM_HELP)
                .required(false)
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("YES")
                .short('y')
                .long("yes")
                .help("Automatically say yes to prompts")
                .required(false)
                .action(ArgAction::SetTrue),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    sort_systems(connection, matches, progress_bar).await
}

async fn sort_systems(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let systems = match matches.get_many::<String>("SYSTEM") {
        Some(system_names) => resolve_systems_by_name_like(connection, system_names).await?,
        None => prompt_for_systems(connection, None, false, false, matches.get_flag("ALL")).await?,
    };

    for system in systems {
        sort_one_system(connection, matches, progress_bar, &system).await?;
        print_separator(progress_bar);
    }

    Ok(())
}

/// Sorts `system` by its settings, or those `matches` has in their place.
async fn sort_one_system(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
    system: &System,
) -> Result<()> {
    let all_regions_subfolders = matches
        .get_one::<String>("REGIONS_ALL_SUBFOLDERS")
        .map(|s| SubfolderScheme::from_str(s.as_str()).unwrap_or(SubfolderScheme::None));
    let one_regions_subfolders = matches
        .get_one::<String>("REGIONS_ONE_SUBFOLDERS")
        .map(|s| SubfolderScheme::from_str(s.as_str()).unwrap_or(SubfolderScheme::None));

    let answer_yes = matches.get_flag("YES");
    let print_wanted = matches.get_flag("WANTED");

    let system_id = Some(system.id);
    let all_regions = get_regions(connection, matches, "REGIONS_ALL", system_id).await?;
    let one_regions = get_regions(connection, matches, "REGIONS_ONE", system_id).await?;
    let all_regions_arcade = get_list(connection, "REGIONS_ALL_ARCADE", system_id)
        .await
        .into_iter()
        .map(|s| ArcadeRomType::from_str(s.as_str()).unwrap())
        .collect_vec();
    let one_regions_arcade = get_list(connection, "REGIONS_ONE_ARCADE", system_id)
        .await
        .into_iter()
        .map(|s| ArcadeRomType::from_str(s.as_str()).unwrap())
        .collect_vec();
    let languages = get_list(connection, "LANGUAGES_ALL", system_id).await;
    let election_order = get_list(connection, "ELECTION_ORDER", system_id)
        .await
        .into_iter()
        .map(|criterion| ElectionCriterion::from_str(criterion.as_str()).unwrap())
        .collect_vec();
    let preferred_languages = get_list(connection, "LANGUAGES_ONE", system_id).await;
    let ignored_releases = get_list(connection, "DISCARD_RELEASES", system_id).await;
    let ignored_flags = get_list(connection, "DISCARD_FLAGS", system_id).await;
    let ignored_categories = get_list(connection, "DISCARD_CATEGORIES", system_id).await;
    let prefer_parents = get_bool(connection, "PREFER_PARENTS", system_id).await;
    let preferred_regions = PreferredRegion::from_str(
        &get_string(connection, "PREFER_REGIONS", system_id)
            .await
            .unwrap(),
    )
    .unwrap();
    let preferred_versions = PreferredVersion::from_str(
        &get_string(connection, "PREFER_VERSIONS", system_id)
            .await
            .unwrap(),
    )
    .unwrap();
    let preferred_flags = get_list(connection, "PREFER_FLAGS", system_id).await;
    let one_regions_strict = get_bool(connection, "REGIONS_ONE_STRICT", system_id).await;
    let infer_clones = get_bool(connection, "INFER_CLONES", system_id).await;

    print_header(progress_bar, &format!("Sorting \"{}\"", system.name));
    let mut shared_files = SharedFiles::default();
    // again whenever it had to read files, as what they hold can change what the
    // games lack
    while !sort_system(
        connection,
        progress_bar,
        answer_yes,
        print_wanted,
        system,
        &all_regions,
        &one_regions,
        &all_regions_arcade,
        &one_regions_arcade,
        &languages.iter().map(String::as_str).collect_vec(),
        &ignored_releases.iter().map(String::as_str).collect_vec(),
        &ignored_flags.iter().map(String::as_str).collect_vec(),
        &ignored_categories.iter().map(String::as_str).collect_vec(),
        prefer_parents,
        &preferred_regions,
        &preferred_versions,
        &preferred_flags.iter().map(String::as_str).collect_vec(),
        &all_regions_subfolders,
        &one_regions_subfolders,
        one_regions_strict,
        infer_clones,
        &election_order,
        &preferred_languages.iter().map(String::as_str).collect_vec(),
        &mut shared_files,
    )
    .await?
    {}

    Ok(())
}

pub async fn get_regions(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    key: &str,
    system_id: Option<i64>,
) -> Result<Vec<Region>> {
    #[cfg(feature = "server")]
    let proposed = plan::proposed_regions(key);
    #[cfg(not(feature = "server"))]
    let proposed = None;
    let all_regions: Vec<String> = if matches.contains_id(key) {
        let mut regions: Vec<String> = matches
            .get_many::<String>(key)
            .unwrap()
            .map(String::to_owned)
            .collect();
        regions.dedup();
        regions
    } else if let Some(regions) = proposed {
        regions
    } else {
        get_list(connection, key, system_id).await
    };
    let mut parsed_regions = vec![];
    for region in &all_regions {
        parsed_regions.extend(parse_regions(region).with_context(|| format!("Invalid {key}"))?);
    }
    Ok(parsed_regions)
}

/// Returns false when it has read more files into `shared_files` and is to be
/// called again.
#[allow(clippy::too_many_arguments)]
async fn sort_system(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    answer_yes: bool,
    print_wanted: bool,
    system: &System,
    all_regions: &[Region],
    one_regions: &[Region],
    all_regions_arcade: &[ArcadeRomType],
    one_regions_arcade: &[ArcadeRomType],
    languages: &[&str],
    ignored_releases: &[&str],
    ignored_flags: &[&str],
    ignored_categories: &[&str],
    prefer_parents: bool,
    preferred_regions: &PreferredRegion,
    preferred_versions: &PreferredVersion,
    preferred_flags: &[&str],
    all_regions_subfolders: &Option<SubfolderScheme>,
    one_regions_subfolders: &Option<SubfolderScheme>,
    one_regions_strict: bool,
    infer_clones: bool,
    election_order: &[ElectionCriterion],
    preferred_languages: &[&str],
    shared_files: &mut SharedFiles,
) -> Result<bool> {
    progress_bar.enable_steady_tick(Duration::from_millis(100));

    let mut games: Vec<Game>;
    let mut all_regions_games: Vec<Game> = vec![];
    let mut one_region_games: Vec<Game> = vec![];
    let mut ignored_games: Vec<Game> = vec![];
    let mut incomplete_all_regions_games: Vec<Game> = vec![];
    let mut incomplete_one_region_games: Vec<Game> = vec![];
    let mut romfile_moves: Vec<RomfileMove> = vec![];
    let mut whys: HashMap<i64, Why> = HashMap::new();
    shared_files.wanted.clear();

    let romfiles = find_romfiles_by_system_id(connection, system.id).await;
    let mut romfiles_by_id: HashMap<i64, Romfile> = romfiles
        .into_iter()
        .map(|romfile| (romfile.id, romfile))
        .collect();

    let patch_romfiles = find_patch_romfiles_by_system_id(connection, system.id).await;
    // those in the trash, or whose delta is
    let trashed_patch_ids: HashSet<i64> = patch_romfiles
        .iter()
        .filter(|romfile| is_in_trash(Path::new(&romfile.path)))
        .map(|romfile| romfile.parent_id.unwrap_or(romfile.id))
        .collect();
    for romfile in patch_romfiles {
        romfiles_by_id.insert(romfile.id, romfile);
    }

    let playlist_romfiles = find_playlist_romfiles_by_system_id(connection, system.id).await;
    for romfile in playlist_romfiles {
        romfiles_by_id.insert(romfile.id, romfile);
    }

    // 1G1R mode
    if !system.arcade && !one_regions.is_empty() {
        let parent_games =
            plan::without_unlinked(find_parent_games_by_system_id(connection, system.id).await);
        let clone_games =
            plan::without_unlinked(find_clone_games_by_system_id(connection, system.id).await);

        // without Parent-Clone data, every game is a parent of its own
        let inferred = infer_clones && clone_games.is_empty();
        let mut priorities: HashMap<i64, i64> = HashMap::new();
        let groups = if inferred {
            let clone_list_titles =
                find_clone_list_titles_by_system_id(connection, system.id).await;
            let (groups, clone_list_priorities) =
                group_games_by_title(parent_games, &clone_list_titles);
            priorities = clone_list_priorities;
            groups
        } else {
            let mut clone_games_by_parent_id: HashMap<i64, Vec<Game>> = HashMap::new();
            clone_games.into_iter().for_each(|game| {
                let group = clone_games_by_parent_id
                    .entry(game.parent_id.unwrap())
                    .or_default();
                group.push(game);
            });
            parent_games
                .into_iter()
                .map(|parent_game| {
                    let mut games = clone_games_by_parent_id
                        .remove(&parent_game.id)
                        .unwrap_or_default();
                    games.push(parent_game);
                    games
                })
                .collect_vec()
        };

        let priority = |game: &Game| priorities.get(&game.id).copied().unwrap_or(1);
        // ranking languages only means something with languages to rank
        let rank_languages = election_order.contains(&ElectionCriterion::Language)
            && !preferred_languages.is_empty();
        // releases annotated with `import-metadata` rank by the languages
        // they ship, whatever their DAT names say
        let annotated_languages = if rank_languages {
            find_annotated_languages_by_system_id(connection, system.id).await
        } else {
            HashMap::new()
        };
        // a refresh rate only means something on systems with a video
        // standard: a handheld runs at 60 Hz whatever its region says
        let rank_refresh_rates = election_order.contains(&ElectionCriterion::RefreshRate)
            && find_annotation_video_standard_by_system_id(connection, system.id).await;
        let annotated_rates = if rank_refresh_rates {
            find_annotated_refresh_rates_by_system_id(connection, system.id).await
        } else {
            HashMap::new()
        };
        for group in groups {
            games = group;
            // each criterion of ELECTION_ORDER ranks in the order it is listed,
            // then the clone list priority, then the weights: a criterion left
            // out doesn't rank
            games.sort_by(|a, b| {
                election_order
                    .iter()
                    .fold(Ordering::Equal, |ordering, criterion| {
                        ordering.then_with(|| match criterion {
                            ElectionCriterion::Language if rank_languages => {
                                language_rank(a, preferred_languages, &annotated_languages).cmp(
                                    &language_rank(b, preferred_languages, &annotated_languages),
                                )
                            }
                            ElectionCriterion::RefreshRate if rank_refresh_rates => {
                                refresh_rate_rank(a, &annotated_rates)
                                    .cmp(&refresh_rate_rank(b, &annotated_rates))
                            }
                            ElectionCriterion::Region => {
                                region_rank(a, one_regions).cmp(&region_rank(b, one_regions))
                            }
                            _ => Ordering::Equal,
                        })
                    })
                    .then_with(|| priority(a).cmp(&priority(b)))
                    .then_with(|| {
                        sort_games_by_weight(
                            a,
                            b,
                            // an inferred group has no parent to favor
                            prefer_parents && !inferred,
                            preferred_regions,
                            preferred_versions,
                            preferred_flags,
                        )
                    })
            });

            // trim ignored games: releases, flags and categories discard, but
            // LANGUAGES_ALL demotes rather than drops a group's last releases:
            // a game whose only releases all speak unwanted languages is kept
            // rather than trimmed, so it still makes 1G1R
            let (mut left_games, right_games) = trim_ignored_games(
                games,
                &[],
                ignored_releases,
                ignored_flags,
                ignored_categories,
                system.arcade,
            );
            whys.extend(left_games.iter().map(|game| (game.id, Why::Discarded)));
            ignored_games.append(&mut left_games);
            games = right_games;
            let (mut left_games, right_games) =
                trim_ignored_games(games, languages, &[], &[], &[], system.arcade);
            games = if right_games.is_empty() && !left_games.is_empty() {
                left_games
            } else {
                whys.extend(left_games.iter().map(|game| (game.id, Why::Discarded)));
                ignored_games.append(&mut left_games);
                right_games
            };

            // find the one game we want to keep, if any: the best-ranked game
            // in a preferred region, games in no preferred region being left
            // to the region filters below
            let no_full = games
                .iter()
                .all(|game| game.completion != Completion::Full as i64);
            let in_one_regions = |game: &Game| {
                Region::try_from_tosec_region(&game.regions)
                    .unwrap_or_default()
                    .iter()
                    .any(|region| one_regions.contains(region))
            };
            let i = games.iter().position(|game| {
                (game.completion == Completion::Full as i64 || one_regions_strict || no_full)
                    && in_one_regions(game)
            });
            let elected = i.map(|i| games[i].id);
            if let Some(i) = i {
                let above = games[..i].iter().find(|game| in_one_regions(game));
                let above = above.map(|game| game.id);
                let game = games.remove(i);
                whys.insert(game.id, Why::Elected { above });
                if game.completion == Completion::Full as i64 {
                    one_region_games.push(game);
                } else {
                    incomplete_one_region_games.push(game);
                }
            }

            // go through the remaining games
            while !games.is_empty() {
                let game = games.remove(0);
                let region_in_all_regions = is_in_regions(&game, all_regions);
                let why = match region_in_all_regions {
                    true => Why::RegionKept,
                    false => Why::NotElected { elected },
                };
                whys.insert(game.id, why);
                if region_in_all_regions {
                    if game.completion == Completion::Full as i64 {
                        all_regions_games.push(game);
                    } else {
                        incomplete_all_regions_games.push(game);
                    }
                } else {
                    ignored_games.push(game);
                }
            }
        }
    // Regions mode
    } else if !system.arcade && !all_regions.is_empty() {
        games = plan::without_unlinked(find_games_by_system_id(connection, system.id).await);

        // trim ignored games
        let (mut left_games, right_games) = trim_ignored_games(
            games,
            languages,
            ignored_releases,
            ignored_flags,
            ignored_categories,
            system.arcade,
        );
        whys.extend(left_games.iter().map(|game| (game.id, Why::Discarded)));
        ignored_games.append(&mut left_games);
        games = right_games;

        for game in games {
            let region_in_all_regions = is_in_regions(&game, all_regions);
            let why = match region_in_all_regions {
                true => Why::RegionKept,
                false => Why::RegionNotKept,
            };
            whys.insert(game.id, why);
            if region_in_all_regions {
                if game.completion == Completion::Full as i64 {
                    all_regions_games.push(game);
                } else {
                    incomplete_all_regions_games.push(game);
                }
            } else {
                ignored_games.push(game);
            }
        }
    // arcade
    } else if system.arcade && (!one_regions_arcade.is_empty() || !all_regions_arcade.is_empty()) {
        let mut parent_games =
            plan::without_unlinked(find_parent_games_by_system_id(connection, system.id).await);
        let mut clone_games =
            plan::without_unlinked(find_clone_games_by_system_id(connection, system.id).await);

        // trim ignored games
        let (mut left_games, right_games) = trim_ignored_games(
            parent_games,
            languages,
            ignored_releases,
            ignored_flags,
            ignored_categories,
            system.arcade,
        );
        whys.extend(left_games.iter().map(|game| (game.id, Why::Discarded)));
        ignored_games.append(&mut left_games);
        parent_games = right_games;
        let (mut left_games, right_games) = trim_ignored_games(
            clone_games,
            languages,
            ignored_releases,
            ignored_flags,
            ignored_categories,
            system.arcade,
        );
        whys.extend(left_games.iter().map(|game| (game.id, Why::Discarded)));
        ignored_games.append(&mut left_games);
        clone_games = right_games;
        let kept = parent_games.iter().chain(&clone_games);
        whys.extend(kept.map(|game| (game.id, Why::Arcade)));

        let (mut bios_games, mut parent_games): (Vec<Game>, Vec<Game>) =
            parent_games.into_iter().partition(|game| game.bios);

        if one_regions_arcade.contains(&ArcadeRomType::Bios) {
            one_region_games.append(&mut bios_games);
        } else if all_regions_arcade.contains(&ArcadeRomType::Bios) {
            all_regions_games.append(&mut bios_games);
        } else {
            ignored_games.append(&mut bios_games);
        }

        if one_regions_arcade.contains(&ArcadeRomType::Parent) {
            one_region_games.append(&mut parent_games);
        } else if all_regions_arcade.contains(&ArcadeRomType::Parent) {
            all_regions_games.append(&mut parent_games);
        } else {
            ignored_games.append(&mut parent_games);
        }

        if all_regions_arcade.contains(&ArcadeRomType::Clone) {
            all_regions_games.append(&mut clone_games);
        } else {
            ignored_games.append(&mut clone_games);
        }
    } else {
        games = plan::without_unlinked(find_games_by_system_id(connection, system.id).await);

        // trim ignored games
        let (mut left_games, right_games) = trim_ignored_games(
            games,
            languages,
            ignored_releases,
            ignored_flags,
            ignored_categories,
            system.arcade,
        );
        whys.extend(left_games.iter().map(|game| (game.id, Why::Discarded)));
        ignored_games.append(&mut left_games);
        games = right_games;

        for game in games {
            whys.insert(game.id, Why::Everything);
            if game.completion == Completion::Full as i64 {
                all_regions_games.push(game);
            } else {
                incomplete_all_regions_games.push(game)
            }
        }
    }

    let discard_rules = DiscardRules {
        releases: ignored_releases,
        flags: ignored_flags,
        categories: ignored_categories,
    };
    #[cfg(feature = "server")]
    if plan::is_exemplifying() {
        let clone_list_titles = find_clone_list_titles_by_system_id(connection, system.id).await;
        plan::submit_example(
            system,
            &[
                (Destination::OneRegion, &one_region_games),
                (Destination::OneRegion, &incomplete_one_region_games),
                (Destination::System, &all_regions_games),
                (Destination::System, &incomplete_all_regions_games),
                (Destination::Trash, &ignored_games),
            ],
            &whys,
            &discard_rules,
            &clone_list_titles,
        );
        return Ok(true);
    }

    let system_directory = get_system_directory(connection, system).await?;
    let rom_directory = get_rom_directory(connection).await;

    let mut transaction = begin_transaction(connection).await;

    let merged_parents = if matches!(
        Merging::from_i64(system.merging),
        Some(Merging::Merged | Merging::FullMerged)
    ) {
        Some(
            MergedParentIndex::load(
                &mut transaction,
                &[
                    &all_regions_games,
                    &one_region_games,
                    &incomplete_all_regions_games,
                    &incomplete_one_region_games,
                    &ignored_games,
                ],
            )
            .await,
        )
    } else {
        None
    };

    // the games whose state changes, and to what
    let mut changes: Vec<(i64, i64)> = vec![];

    // process all region games
    for game in all_regions_games.iter_mut() {
        if set_sorting(&mut transaction, game, Sorting::AllRegions).await {
            changes.push((game.id, game.sorting));
        }
        romfile_moves.append(
            &mut sort_game(
                &mut transaction,
                system,
                game,
                &romfiles_by_id,
                &trashed_patch_ids,
                merged_parents.as_ref(),
                shared_files,
                all_regions_subfolders,
            )
            .await?,
        );
    }

    // process one region games
    for game in one_region_games.iter_mut() {
        if set_sorting(&mut transaction, game, Sorting::OneRegion).await {
            changes.push((game.id, game.sorting));
        }
        romfile_moves.append(
            &mut sort_game(
                &mut transaction,
                system,
                game,
                &romfiles_by_id,
                &trashed_patch_ids,
                merged_parents.as_ref(),
                shared_files,
                one_regions_subfolders,
            )
            .await?,
        );
    }

    // process incomplete games
    for game in incomplete_all_regions_games.iter_mut() {
        if set_sorting(&mut transaction, game, Sorting::AllRegions).await {
            changes.push((game.id, game.sorting));
        }
        romfile_moves.append(
            &mut sort_game(
                &mut transaction,
                system,
                game,
                &romfiles_by_id,
                &trashed_patch_ids,
                merged_parents.as_ref(),
                shared_files,
                all_regions_subfolders,
            )
            .await?,
        );
    }
    for game in incomplete_one_region_games.iter_mut() {
        if set_sorting(&mut transaction, game, Sorting::OneRegion).await {
            changes.push((game.id, game.sorting));
        }
        romfile_moves.append(
            &mut sort_game(
                &mut transaction,
                system,
                game,
                &romfiles_by_id,
                &trashed_patch_ids,
                merged_parents.as_ref(),
                shared_files,
                one_regions_subfolders,
            )
            .await?,
        );
    }

    // process ignored games
    for game in ignored_games.iter_mut() {
        if set_sorting(&mut transaction, game, Sorting::Ignored).await {
            changes.push((game.id, game.sorting));
        }
        romfile_moves.append(
            &mut sort_game(
                &mut transaction,
                system,
                game,
                &romfiles_by_id,
                &trashed_patch_ids,
                merged_parents.as_ref(),
                shared_files,
                &None,
            )
            .await?,
        );
    }

    let SharedFiles { wanted, known, .. } = &mut *shared_files;
    wanted.retain(|_, places| places.len() > 1);
    if wanted.keys().any(|id| !known.contains_key(id)) {
        // reading them takes a while: not with the database locked
        transaction.rollback().await?;
        read_shared_files(connection, progress_bar, system, shared_files).await?;
        return Ok(false);
    }

    if print_wanted {
        let mut all_incomplete_games: Vec<&Game> = vec![];
        all_incomplete_games.extend(incomplete_all_regions_games.iter());
        all_incomplete_games.extend(incomplete_one_region_games.iter());
        all_incomplete_games.sort_by_key(|game| &game.name);
        let mut wanted_roms: Vec<Rom> = find_roms_without_romfile_by_game_ids(
            &mut transaction,
            &all_incomplete_games
                .par_iter()
                .map(|game| game.id)
                .collect::<Vec<i64>>(),
        )
        .await;

        if !wanted_roms.is_empty() {
            print_subheader(progress_bar, "Wanted:");
            wanted_roms.sort_by_key(|rom| rom.game_id);
            for rom in wanted_roms {
                let game = all_incomplete_games
                    .iter()
                    .find(|&game| game.id == rom.game_id)
                    .unwrap();
                let checksum = vec![&rom.crc, &rom.md5, &rom.sha1]
                    .into_iter()
                    .find(|checksum| checksum.is_some())
                    .map(|checksum| checksum.as_ref().unwrap().as_str());
                print_info(
                    progress_bar,
                    &format!(
                        "{} ({}) [{}]",
                        rom.name,
                        game.name,
                        checksum.unwrap_or("n/a")
                    ),
                );
            }
        } else {
            print_skip(progress_bar, "No wanted ROMs");
        }
    }

    progress_bar.disable_steady_tick();
    plan_copies(&mut transaction, shared_files, &mut romfile_moves).await?;
    keep_out_of_trash(&mut transaction, progress_bar, &mut romfile_moves).await?;

    // sort moves and print a summary
    romfile_moves.sort_by(|a, b| {
        a.path
            .cmp(&b.path)
            .then_with(|| a.copy.is_some().cmp(&b.copy.is_some()))
            .then_with(|| a.romfile.id.cmp(&b.romfile.id))
    });
    // a romfile holding several ROMs is planned once a ROM
    romfile_moves.dedup_by(|a, b| {
        let same = a.romfile.id == b.romfile.id && a.path == b.path;
        if same {
            b.rom_ids.append(&mut a.rom_ids);
            b.game_ids.append(&mut a.game_ids);
        }
        same
    });

    if plan::is_plan_needed() {
        let clone_stubs = has_clone_stubs(&mut transaction, system).await
            || find_romfiles_owned_by_system_id(&mut transaction, system.id)
                .await
                .iter()
                .any(|romfile| romfile.romfile_type == RomfileType::Stub as i64);
        let plan = plan::system_plan(
            system,
            &[
                &all_regions_games,
                &one_region_games,
                &incomplete_all_regions_games,
                &incomplete_one_region_games,
                &ignored_games,
            ],
            &whys,
            &discard_rules,
            &romfile_moves,
            romfiles_by_id.len(),
            &rom_directory,
            changes.clone(),
            shared_files.replaced.clone(),
            clone_stubs,
        );
        plan::submit(plan)?;
        if plan::is_planning() {
            // nothing was written
            return Ok(true);
        }
    }

    if !romfile_moves.is_empty() {
        print_subheader(progress_bar, "Summary:");
        for romfile_move in &romfile_moves {
            let suffix = match romfile_move.copy {
                Some(_) => " (copy)",
                None => "",
            };
            print_action(
                progress_bar,
                &format!(
                    "\"{}\" → \"{}\"{suffix}",
                    Path::new(&romfile_move.romfile.path)
                        .file_name()
                        .unwrap()
                        .to_str()
                        .unwrap(),
                    romfile_move.path.display()
                ),
            );
        }

        // The sort states written while planning are committed here, before any
        // file moves: they are derived, and committing now frees the write lock
        // before the moves, which may cross filesystems and take a long time
        // (#471).
        commit_transaction(transaction).await;

        // The stored system completion excludes ignored games, and declining
        // the prompt below or a failing move returns early: recompute it from
        // the committed sort states now, so planning changes never leave the
        // system wrongly complete or incomplete (#478). The system row alone:
        // the full completion also creates missing empty files, which must
        // wait for the user's answer.
        if !changes.is_empty() {
            update_system_completion(connection, system.id).await;
        }

        // prompt user for confirmation
        if answer_yes || confirm(true)? {
            let mut groups = order_moves(romfile_moves);
            let directories = (system_directory.as_path(), rom_directory.as_path());
            let mut staying = vec![];
            for index in 0..groups.len() {
                if link_to_equal_file(connection, progress_bar, directories, &mut groups, index)
                    .await?
                {
                    plan::note_skipped(groups[index].len());
                    continue;
                }
                if stays(connection, progress_bar, &groups[index]).await? {
                    plan::note_skipped(groups[index].len());
                    staying.push(index);
                    continue;
                }
                for romfile_move in &groups[index] {
                    match &romfile_move.copy {
                        Some(kept_at) => {
                            make_copy(connection, progress_bar, romfile_move, kept_at).await?
                        }
                        None => {
                            make_move(connection, progress_bar, directories, romfile_move).await?
                        }
                    }
                }
            }
            // last, so that they take no place that a move needs
            for index in staying {
                take_patches_out_of_trash(connection, progress_bar, directories, &groups[index])
                    .await?;
            }
        } else {
            return Ok(true);
        }
    } else {
        commit_transaction(transaction).await;
        print_skip(progress_bar, "Already sorted, nothing to do");
    }

    sync_clone_stubs(connection, progress_bar, system, true).await?;

    // update games and systems completion: after the prompt, since this also
    // creates missing empty files, which a declined sort must not leave behind
    if !changes.is_empty() {
        compute_system_completion(connection, progress_bar, system).await?;
    }

    Ok(true)
}

/// Moves a file, and removes the directories this leaves empty, up to the system's
/// or the global ROM one, `directories`.
async fn make_move(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    (system_directory, rom_directory): (&Path, &Path),
    romfile_move: &RomfileMove<'_>,
) -> Result<()> {
    // a short transaction per move, committed the moment the move succeeds: a
    // failure further down the list can no longer roll back the stored path of a
    // file that has already moved (#471). The path resolves outside the
    // transaction, and the record takes the write lock as it begins, so no commit
    // from another connection can stale the snapshot its write reads: a moved
    // file's new path is stored, or the run says so (#478).
    let common_romfile = romfile_move.romfile.as_common(connection).await?;
    // the directory it leaves, taken before the move: a file still in the global
    // ROM directory only resolves there until then
    let directory = common_romfile.path.parent().unwrap().to_path_buf();
    // last, so that only what another run commits between this read and the rename
    // goes unseen
    check_not_moved(connection, romfile_move).await?;
    let moved_romfile = common_romfile
        .rename(progress_bar, &romfile_move.path, true)
        .await?;
    let mut transaction = begin_immediate_transaction(connection).await;
    moved_romfile
        .update(&mut transaction, progress_bar, romfile_move.romfile.id)
        .await?;
    commit_transaction(transaction).await;
    plan::note_moved();
    remove_empty_directories(progress_bar, directory, system_directory, rom_directory).await
}

/// Whether `REGIONS_ALL` keeps the game, the unknown region standing for any.
fn is_in_regions(game: &Game, all_regions: &[Region]) -> bool {
    all_regions.contains(&Region::Unknown)
        || Region::try_from_tosec_region(&game.regions)
            .unwrap_or_default()
            .iter()
            .any(|region| all_regions.contains(region))
}

/// Files the game under `sorting`, in the database too unless only planning.
/// False when it was already.
async fn set_sorting(connection: &mut SqliteConnection, game: &mut Game, sorting: Sorting) -> bool {
    let value = sorting as i64;
    let changed = match plan::is_planning() {
        true => {
            plan::note_sorting(game.id, value);
            game.sorting != value
        }
        false => game.update_sorting(connection, sorting).await,
    };
    game.sorting = value;
    changed
}

/// Deletes `directory` and its parents while they are empty, up to the system
/// directory, or the global ROM directory for a file moved out of it.
async fn remove_empty_directories(
    progress_bar: &ProgressBar,
    mut directory: PathBuf,
    system_directory: &Path,
    rom_directory: &Path,
) -> Result<()> {
    while directory != system_directory
        && directory != rom_directory
        && directory
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_none())
    {
        remove_directory(progress_bar, &directory, true).await?;
        directory = directory.parent().unwrap().to_path_buf();
    }
    Ok(())
}

/// An empty ZIP: its end-of-central-directory record alone.
const EMPTY_ZIP: [u8; 22] = [
    0x50, 0x4B, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// Whether the clones of `system` get stubs.
async fn has_clone_stubs(connection: &mut SqliteConnection, system: &System) -> bool {
    system.arcade
        && matches!(
            Merging::from_i64(system.merging),
            Some(Merging::Merged | Merging::FullMerged)
        )
        && get_bool(connection, "ARCADE_CLONE_STUBS", Some(system.id)).await
}

/// With `ARCADE_CLONE_STUBS` on, writes an empty ZIP named after each complete
/// clone of a merged arcade set beside its parent's archive, where MAME and
/// FBNeo cores find the clone's files, so that a frontend listing a game per
/// file lists the clones too; and deletes the stubs no longer wanted, as when
/// their parent moved, their clone is ignored or the set is no longer merged.
/// With `keep` false, every stub of the system goes.
pub(crate) async fn sync_clone_stubs(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    keep: bool,
) -> Result<()> {
    let mut wanted: BTreeSet<PathBuf> = BTreeSet::new();
    if keep && has_clone_stubs(connection, system).await {
        let games = find_games_by_system_id(connection, system.id).await;
        let games_by_id: HashMap<i64, &Game> = games.iter().map(|game| (game.id, game)).collect();
        let clones: Vec<&Game> = games
            .iter()
            .filter(|game| {
                game.parent_id.is_some()
                    && !game.bios
                    && !game.device
                    && game.completion == Completion::Full as i64
                    && game.sorting != Sorting::Ignored as i64
            })
            .collect();
        let parent_ids: Vec<i64> = clones
            .iter()
            .filter_map(|game| game.parent_id)
            .unique()
            .collect();
        let parent_roms = find_roms_with_romfile_by_game_ids(connection, &parent_ids).await;
        // where each clone's own files are, CHDs aside
        let clone_romfile_ids: HashMap<i64, Vec<Option<i64>>> = find_roms_with_romfile_by_game_ids(
            connection,
            &clones.iter().map(|game| game.id).collect::<Vec<i64>>(),
        )
        .await
        .into_iter()
        .filter(|rom| rom.parent_id.is_none() && !rom.disk)
        .map(|rom| (rom.game_id, rom.romfile_id))
        .into_group_map();
        let romfile_ids: Vec<i64> = parent_roms
            .iter()
            .filter_map(|rom| rom.romfile_id)
            .unique()
            .collect();
        let romfiles_by_id: HashMap<i64, Romfile> = find_romfiles_by_ids(connection, &romfile_ids)
            .await
            .into_iter()
            .map(|romfile| (romfile.id, romfile))
            .collect();
        // each parent's own archive, named after it, its romfile and where it is now
        let mut archives: HashMap<i64, (i64, PathBuf)> = HashMap::new();
        for rom in &parent_roms {
            let Some(romfile) = rom.romfile_id.and_then(|id| romfiles_by_id.get(&id)) else {
                continue;
            };
            let path = Path::new(&romfile.path);
            if archives.contains_key(&rom.game_id)
                || path.file_stem().and_then(|stem| stem.to_str())
                    != Some(games_by_id[&rom.game_id].name.as_str())
                || !path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| ARCHIVE_EXTENSIONS.contains(&extension))
            {
                continue;
            }
            archives.insert(
                rom.game_id,
                (romfile.id, romfile.as_common(connection).await?.path),
            );
        }
        for clone in clones {
            let parent = games_by_id[&clone.parent_id.unwrap()];
            if parent.sorting == Sorting::Ignored as i64 {
                continue;
            }
            if let Some((archive_id, archive)) = archives.get(&parent.id) {
                // a stub launches the clone from its parent's archive alone
                if clone_romfile_ids
                    .get(&clone.id)
                    .is_some_and(|ids| ids.iter().any(|id| *id != Some(*archive_id)))
                {
                    continue;
                }
                wanted.insert(archive.with_file_name(format!("{}.{}", clone.name, ZIP_EXTENSION)));
            }
        }
    }

    let system_directory = get_system_directory(connection, system).await?;
    let rom_directory = get_rom_directory(connection).await;
    let mut existing: BTreeSet<PathBuf> = BTreeSet::new();
    for romfile in find_romfiles_owned_by_system_id(connection, system.id).await {
        if romfile.romfile_type != RomfileType::Stub as i64 {
            continue;
        }
        let path = romfile.as_common(connection).await?.path;
        // a stub deleted by hand loses its record below, and is written again
        if wanted.contains(&path) && path.is_file() {
            existing.insert(path);
            continue;
        }
        if path.is_file() {
            remove_file(progress_bar, &path, false).await?;
        }
        delete_romfile_by_id(connection, romfile.id).await;
        if let Some(directory) = path.parent() {
            remove_empty_directories(
                progress_bar,
                directory.to_path_buf(),
                &system_directory,
                &rom_directory,
            )
            .await?;
        }
    }
    for path in wanted.difference(&existing) {
        // a clone with an archive of its own needs no stub, and keeps it
        if path.exists() {
            print_skip(
                progress_bar,
                &format!("\"{}\" already exists, no stub written", path.display()),
            );
            continue;
        }
        print_action(progress_bar, &format!("Creating \"{}\"", path.display()));
        tokio::fs::write(path, EMPTY_ZIP)
            .await
            .with_context(|| format!("Failed to write \"{}\"", path.display()))?;
        CommonRomfile::from_path(path)?
            .create(connection, progress_bar, RomfileType::Stub, Some(system.id))
            .await?;
    }
    Ok(())
}

/// Ancestor names and linked romfiles for a `Merged` system, so `sort_game`
/// skips only archives that actually belong to a clone's parent and still sorts
/// separate split clone archives.
struct MergedParentIndex {
    games: HashMap<i64, (String, Option<i64>)>,
    parent_romfile_ids: HashMap<i64, HashSet<i64>>,
}

impl MergedParentIndex {
    async fn load(connection: &mut SqliteConnection, game_lists: &[&[Game]]) -> Self {
        let mut games: HashMap<i64, (String, Option<i64>)> = HashMap::new();
        let mut parent_ids: HashSet<i64> = HashSet::new();
        for list in game_lists {
            for game in *list {
                games.insert(game.id, (game.name.clone(), game.parent_id));
                if let Some(parent_id) = game.parent_id {
                    parent_ids.insert(parent_id);
                }
            }
        }
        let mut parent_romfile_ids: HashMap<i64, HashSet<i64>> = HashMap::new();
        if !parent_ids.is_empty() {
            let parent_ids: Vec<i64> = parent_ids.into_iter().collect();
            for rom in find_roms_with_romfile_by_game_ids(connection, &parent_ids).await {
                if let Some(romfile_id) = rom.romfile_id {
                    parent_romfile_ids
                        .entry(rom.game_id)
                        .or_default()
                        .insert(romfile_id);
                }
            }
        }
        Self {
            games,
            parent_romfile_ids,
        }
    }

    fn is_ancestor_archive(&self, game: &Game, romfile: &Romfile) -> bool {
        let stem = Path::new(&romfile.path)
            .file_stem()
            .and_then(|stem| stem.to_str());
        let mut visited: HashSet<i64> = HashSet::new();
        let mut current = game.parent_id;
        while let Some(ancestor_id) = current {
            if !visited.insert(ancestor_id) {
                break;
            }
            if self
                .parent_romfile_ids
                .get(&ancestor_id)
                .is_some_and(|ids| ids.contains(&romfile.id))
            {
                return true;
            }
            let Some((ancestor_name, next_parent_id)) = self.games.get(&ancestor_id) else {
                break;
            };
            if stem == Some(ancestor_name.as_str()) {
                return true;
            }
            current = *next_parent_id;
        }
        false
    }
}

/// A file to move, and where.
struct RomfileMove<'a> {
    /// The games it was planned for: several when they share the file.
    game_ids: Vec<i64>,
    romfile: &'a Romfile,
    source: PathBuf,
    path: PathBuf,
    /// The file it moves with, and where that one goes: a patch's is its ROM's,
    /// any other file's is itself.
    moves_with: (i64, PathBuf),
    /// The ROMs it is for: those a copy is made for, or all those the file takes
    /// along. None for a patch, a playlist or a container.
    rom_ids: Vec<i64>,
    /// Set when the file is copied there rather than moved: where the file itself
    /// goes, or stays, for the other games that share it.
    copy: Option<PathBuf>,
}

/// The moves, those of a ROM's file and its patches together, in the order they
/// are to be made: that of `romfile_moves`, but a file at the place of another
/// goes first. Those in each other's place have no such order, and stay.
fn order_moves(romfile_moves: Vec<RomfileMove<'_>>) -> Vec<Vec<RomfileMove<'_>>> {
    let mut groups: Vec<Vec<RomfileMove>> = vec![];
    let mut indices: HashMap<(i64, PathBuf), usize> = HashMap::new();
    for romfile_move in romfile_moves {
        let index = *indices
            .entry(romfile_move.moves_with.clone())
            .or_insert(groups.len());
        if index == groups.len() {
            groups.push(vec![]);
        }
        groups[index].push(romfile_move);
    }
    // a ROM's file goes last: only one that is still to move takes its patches along
    for moves in &mut groups {
        moves.sort_by_key(|romfile_move| romfile_move.romfile.id == romfile_move.moves_with.0);
    }

    let leaving: HashMap<&Path, usize> = groups
        .iter()
        .enumerate()
        .flat_map(|(index, moves)| moves.iter().map(move |m| (m, index)))
        // a copy frees no place
        .filter(|(romfile_move, _)| romfile_move.copy.is_none())
        .map(|(romfile_move, index)| (romfile_move.source.as_path(), index))
        .collect();
    let mut order = Vec::with_capacity(groups.len());
    let mut seen = vec![false; groups.len()];
    for first in 0..groups.len() {
        if std::mem::replace(&mut seen[first], true) {
            continue;
        }
        // each waits for the one after it to leave
        let mut waiting = vec![first];
        while let Some(&index) = waiting.last() {
            let next = groups[index]
                .iter()
                .filter_map(|romfile_move| leaving.get(romfile_move.path.as_path()))
                .find(|index| !seen[**index]);
            match next {
                Some(&next) => {
                    seen[next] = true;
                    waiting.push(next);
                }
                None => {
                    order.push(index);
                    waiting.pop();
                }
            }
        }
    }

    let mut groups: Vec<Option<Vec<RomfileMove>>> = groups.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|index| groups[index].take())
        .collect()
}

/// Links the ROMs of the file that `groups[index]` moves or copies to the one the
/// database has at its new place, if that one has the same bytes, and moves their
/// patches there. A file that would have moved stays, for `purge-roms` once no ROM
/// has it. If the other file is still to move, it stays as well, and its ROMs get a
/// copy: that is this one when each is in the other's place. Returns whether it did.
async fn link_to_equal_file(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    directories: (&Path, &Path),
    groups: &mut [Vec<RomfileMove<'_>>],
    index: usize,
) -> Result<bool> {
    let Some((rom_move, patches)) = groups[index].split_last() else {
        return Ok(false);
    };
    if rom_move.rom_ids.is_empty() || find_common_place(&groups[index]).is_some() {
        return Ok(false);
    }
    let Some((romfile, other)) = find_equal_files(connection, progress_bar, rom_move).await? else {
        return Ok(false);
    };
    // the other file can't stay and give its ROMs a copy: only one that is its ROM is
    // copied
    if groups
        .iter()
        .filter_map(|moves| moves.last())
        .map(|other_move| (other_move.romfile, &other_move.rom_ids))
        .any(|(row, rom_ids)| row.id == other.id && row.path == other.path && rom_ids.is_empty())
    {
        return Ok(false);
    }
    for patch in patches {
        if is_taken(connection, progress_bar, patch).await? {
            return Ok(false);
        }
    }

    // before a patch moves, as it would leave the ROM behind
    if !are_unchanged(connection, [&romfile, &other]).await {
        return Ok(false);
    }
    for patch in patches {
        make_move(connection, progress_bar, directories, patch).await?;
    }
    if !link_roms(connection, &rom_move.rom_ids, &romfile, &other).await? {
        return Ok(false);
    }
    print_info(
        progress_bar,
        &format!(
            "\"{}\" and \"{}\" have the same bytes, using the latter",
            romfile.path, other.path
        ),
    );

    let path = rom_move.path.clone();
    let other_move = groups
        .iter_mut()
        .filter_map(|moves| moves.last_mut())
        .find(|other_move| other_move.romfile.id == other.id && other_move.copy.is_none());
    if let Some(other_move) = other_move {
        other_move.copy = Some(path);
    }
    Ok(true)
}

/// The file that `rom_move` moves or copies, and the one the database has at its new
/// place, if the two have the same bytes.
async fn find_equal_files(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    rom_move: &RomfileMove<'_>,
) -> Result<Option<(Romfile, Romfile)>> {
    let path = &rom_move.path;
    let romfile = match &rom_move.copy {
        Some(kept_at) => Some(find_shared_file(connection, rom_move, kept_at).await?),
        None => find_romfiles_by_ids(connection, &[rom_move.romfile.id])
            .await
            .pop(),
    };
    let Some(romfile) = romfile else {
        return Ok(None);
    };
    // another system's too: with two rows for one file, sorting one system takes it from
    // the other
    let Some(other) = find_romfile_by_file(connection, romfile.system_id, path)
        .await?
        .filter(|other| other.id != romfile.id)
    else {
        return Ok(None);
    };
    let source = romfile.as_common(connection).await?;
    let equal = source.path.is_file()
        && path.is_file()
        && !paths_refer_to_same_file(&source.path, path)
        && has_same_bytes(connection, progress_bar, &source, path)
            .await
            .unwrap_or(false);
    Ok(equal.then_some((romfile, other)))
}

/// Whether the database still has these files as they were read.
async fn are_unchanged(connection: &mut SqliteConnection, romfiles: [&Romfile; 2]) -> bool {
    let rows = find_romfiles_by_ids(connection, &romfiles.map(|romfile| romfile.id)).await;
    romfiles.iter().all(|romfile| rows.contains(romfile))
}

/// Links the ROMs that `from` has among these to `to`: another run may have given
/// one another file. Does nothing, and returns false, if it changed the two files.
async fn link_roms(
    connection: &mut SqliteConnection,
    rom_ids: &[i64],
    from: &Romfile,
    to: &Romfile,
) -> Result<bool> {
    let mut transaction = try_begin_immediate_transaction(connection)
        .await
        .context("Failed to begin immediate transaction")?;
    if !are_unchanged(&mut transaction, [from, to]).await {
        return Ok(false);
    }
    for &rom_id in rom_ids {
        if find_rom_by_id(&mut transaction, rom_id).await.romfile_id == Some(from.id) {
            update_rom_romfile(&mut transaction, rom_id, Some(to.id)).await;
        }
    }
    commit_transaction(transaction).await;
    Ok(true)
}

/// Whether `moves`, those of a ROM's file and its patches, are not to be made, as
/// another file has the place of one of them, or two of them have one place. All stay
/// then: outside the trash a patch only moves along with its ROM, and one left behind
/// would never follow.
async fn stays(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    moves: &[RomfileMove<'_>],
) -> Result<bool> {
    let Some(rom_move) = moves.last() else {
        return Ok(false);
    };
    // the patches of a ROM that is at its place
    if rom_move.romfile.id != rom_move.moves_with.0 {
        return Ok(true);
    }
    let path = &rom_move.romfile.path;
    let leaving = match (&rom_move.copy, moves.len() > 1) {
        (None, false) => format!("leaving \"{path}\" where it is"),
        (None, true) => format!("leaving \"{path}\" and its patches where they are"),
        (Some(_), _) => format!("not copying \"{path}\""),
    };
    if let Some(path) = find_common_place(moves) {
        print_warning(
            progress_bar,
            &format!(
                "Two files would be moved to \"{}\", {leaving}",
                path.display()
            ),
        );
        return Ok(true);
    }
    for romfile_move in moves {
        if !is_taken(connection, progress_bar, romfile_move).await? {
            continue;
        }
        if romfile_move.copy.is_none() {
            check_not_moved(connection, romfile_move).await?;
        }
        print_warning(
            progress_bar,
            &format!(
                "\"{}\" is already taken, {leaving}",
                romfile_move.path.display()
            ),
        );
        return Ok(true);
    }
    // before a patch moves, as it would leave the ROM behind. Not for an archive: the one
    // that another of its games took is gone from here, and the patch may be in the trash
    if rom_move.copy.is_none() && !rom_move.rom_ids.is_empty() {
        check_not_moved(connection, rom_move).await?;
    }
    Ok(false)
}

/// Moves the patches of `moves`, which are not made, from the trash to beside the file
/// their ROM uses, unless that is in the trash or is to go there: `purge-roms --trash`
/// would delete them. They move along once the ROM does. If it is at its place, `moves`
/// are those of its patches alone, and their deltas go too.
async fn take_patches_out_of_trash(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    directories: (&Path, &Path),
    moves: &[RomfileMove<'_>],
) -> Result<()> {
    let Some((last, others)) = moves.split_last() else {
        return Ok(());
    };
    let (rom_romfile_id, rom_path) = &last.moves_with;
    let in_place = last.romfile.id != *rom_romfile_id;
    let patches = if in_place { moves } else { others };
    // some of these ROMs may have a copy elsewhere by now, or all be linked to an equal file
    let roms = find_roms_by_romfile_id(connection, *rom_romfile_id).await;
    let romfile_id = match last.rom_ids.first() {
        Some(&rom_id) if !roms.iter().any(|rom| last.rom_ids.contains(&rom.id)) => {
            find_rom_by_id(connection, rom_id).await.romfile_id
        }
        _ => Some(*rom_romfile_id),
    };
    let Some(romfile) = find_romfiles_by_ids(connection, romfile_id.as_slice())
        .await
        .pop()
    else {
        return Ok(());
    };
    if is_in_trash(Path::new(&romfile.path))
        || is_in_trash(&get_stored_path(connection, &romfile, rom_path).await?)
    {
        return Ok(());
    }
    let used = romfile.as_common(connection).await?.path;

    // a recipe goes with its files, or not at all: it can't be sorted without them. Only
    // its own path tells whether they are in the trash, as it can have a folder of that name
    let is_trashed = |patch: &RomfileMove| is_in_trash(Path::new(&patch.romfile.path));
    let recipe_ids: HashSet<i64> = patches
        .iter()
        .filter(|patch| is_recipe(&patch.source) && is_trashed(patch))
        .map(|patch| patch.romfile.id)
        .collect();
    let mut groups: BTreeMap<(i64, bool), Vec<RomfileMove>> = BTreeMap::new();
    for patch in patches {
        let key = match patch.romfile.parent_id {
            Some(id) if recipe_ids.contains(&id) => (id, false),
            // sorts after its patch
            Some(id) if in_place => (id, true),
            // a delta stays: the purge keeps it as long as its patch is not in the trash
            Some(_) => continue,
            None if is_trashed(patch) => (patch.romfile.id, false),
            None => continue,
        };
        let relative = patch.path.strip_prefix(rom_path.parent().unwrap())?;
        groups.entry(key).or_default().push(RomfileMove {
            game_ids: patch.game_ids.clone(),
            romfile: patch.romfile,
            source: patch.source.clone(),
            path: used.with_file_name(relative),
            moves_with: patch.moves_with.clone(),
            rom_ids: vec![],
            copy: None,
        });
    }
    'groups: for ((patch_id, is_delta), moves) in &groups {
        // without its patch, which a purge may delete, its row would only hold its name
        if *is_delta
            && let [patch] = &find_romfiles_by_ids(connection, &[*patch_id]).await[..]
            && is_in_trash(Path::new(&patch.path))
        {
            continue;
        }
        // not one of its files, which can be named as a recipe is
        let recipe_folder = moves
            .iter()
            .find(|romfile_move| {
                romfile_move.romfile.parent_id.is_none() && is_recipe(&romfile_move.source)
            })
            .map(|recipe| payload::folder(&recipe.path));
        for romfile_move in moves {
            // one deleted by hand can't move
            if !romfile_move.source.is_file() {
                continue 'groups;
            }
            // a recipe with a link in its folder stops every later sort
            if let Some(folder) = &recipe_folder
                && let Ok(relative) = romfile_move.path.strip_prefix(folder)
                && let Err(error) = payload::validate(folder, relative)
            {
                print_warning(
                    progress_bar,
                    &format!(
                        "Can't move a recipe's file to \"{}\" ({error:#}), leaving \"{}\" in Trash",
                        romfile_move.path.display(),
                        romfile_move.romfile.path
                    ),
                );
                continue 'groups;
            }
            if is_taken(connection, progress_bar, romfile_move).await? {
                print_warning(
                    progress_bar,
                    &format!(
                        "\"{}\" is already taken, leaving \"{}\" in Trash",
                        romfile_move.path.display(),
                        romfile_move.romfile.path
                    ),
                );
                continue 'groups;
            }
        }
        for romfile_move in moves {
            print_action(
                progress_bar,
                &format!(
                    "\"{}\" → \"{}\"",
                    romfile_move.romfile.path,
                    romfile_move.path.display()
                ),
            );
            plan::note_unskipped();
            make_move(connection, progress_bar, directories, romfile_move).await?;
        }
    }
    Ok(())
}

/// The place that two of `moves` have, if any: patches take the name of the file they
/// belong to, so those of two ROMs in one archive, or of two games that share a file,
/// can get the same.
fn find_common_place<'a>(moves: &'a [RomfileMove<'_>]) -> Option<&'a Path> {
    moves
        .iter()
        .map(|romfile_move| romfile_move.path.as_path())
        .duplicates()
        .next()
}

/// Fails when a file is no longer where it was when the moves were planned: two
/// games that share it may want it in two folders, and another run may have moved
/// it. The place it left may be another file's by now, which the move would take.
async fn check_not_moved(
    connection: &mut SqliteConnection,
    romfile_move: &RomfileMove<'_>,
) -> Result<()> {
    let romfile = romfile_move.romfile;
    if find_romfiles_by_path(connection, &romfile.path)
        .await
        .iter()
        .all(|other| other.id != romfile.id)
    {
        bail!(
            "Not moving \"{}\" to \"{}\": another game that shares the file, or another run, has already moved it",
            romfile.path,
            romfile_move.path.display()
        );
    }
    Ok(())
}

/// Whether the place a file is to be moved to is another one's: a file with
/// other bytes, or one the database lists there, even if it is gone, as it can't
/// list two of a system at one path.
async fn is_taken(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile_move: &RomfileMove<'_>,
) -> Result<bool> {
    let RomfileMove {
        romfile,
        path,
        copy,
        ..
    } = romfile_move;
    let shared_file = match copy {
        Some(kept_at) => Some(find_shared_file(connection, romfile_move, kept_at).await?),
        None => None,
    };
    let romfile = shared_file.as_ref().unwrap_or(romfile);
    let source = romfile.as_common(connection).await?;
    // a file moves within its own place, as to another case, but a copy would be itself
    if copy.is_some() && is_own_place(&source.path, path) {
        return Ok(true);
    }
    // the move reports a file that is missing
    if source.path.symlink_metadata().is_err() {
        return Ok(false);
    }
    if find_other_romfile_at(connection, romfile, path)
        .await?
        .is_some()
    {
        return Ok(true);
    }
    // one that can't be read may have other bytes
    Ok(holds_another_file(connection, progress_bar, &source, path)
        .await
        .unwrap_or(true))
}

/// The file the database lists at `path`, other than `romfile`, in its system.
async fn find_other_romfile_at(
    connection: &mut SqliteConnection,
    romfile: &Romfile,
    path: &Path,
) -> Result<Option<Romfile>> {
    let destination = CommonRomfile::from_path(&path)?.with_system(romfile.system_id);
    let Some(path) = destination.get_relative_path(connection).await?.to_str() else {
        return Ok(None);
    };
    Ok(find_romfiles_by_path(connection, path)
        .await
        .into_iter()
        .find(|other| other.id != romfile.id && other.system_id == romfile.system_id))
}

/// The files that games share.
#[derive(Default)]
struct SharedFiles {
    /// The games whose ROM's file is another game's, with that ROM.
    replaced: Vec<(i64, i64)>,
    /// The ROMs that want a file in each place, by file.
    wanted: HashMap<i64, BTreeMap<PathBuf, Vec<i64>>>,
    /// What becomes of those wanted in several places.
    known: HashMap<i64, SharedFile>,
}

#[derive(Clone, Copy, PartialEq)]
enum SharedFile {
    /// Each place gets one: it is the file of all the ROMs linked to it.
    Copied,
    /// It stays where it is: nothing tells whose file it is.
    Stays,
    /// It goes to the first place, and the run stops at the next: it is an archive or
    /// another container, or is missing, which the move reports.
    Moved,
}

/// Reads the files wanted in several places that are not known yet. Unlinks the ROMs
/// that do not match one that another ROM does: theirs was replaced, and with a copy
/// of it their game would look complete.
async fn read_shared_files(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    shared_files: &mut SharedFiles,
) -> Result<()> {
    let header = find_header_by_system_id(connection, system.id).await;
    let mut unlinked: Vec<(i64, i64)> = vec![];
    let mut games_unlinked: Vec<i64> = vec![];
    for &romfile_id in shared_files.wanted.keys().sorted() {
        if shared_files.known.contains_key(&romfile_id) {
            continue;
        }
        // another run may have deleted it since the planning, which comes again
        let Some(romfile) = find_romfiles_by_ids(connection, &[romfile_id]).await.pop() else {
            continue;
        };
        let roms = find_roms_by_romfile_id(connection, romfile_id).await;
        let common_romfile = romfile.as_common(connection).await?;
        let path = &common_romfile.path;
        let custom_extension = system.custom_extension.as_deref();
        if !path.is_file()
            || !roms
                .iter()
                .all(|rom| is_rom_itself(path, &rom.name, custom_extension))
        {
            shared_files.known.insert(romfile_id, SharedFile::Moved);
            continue;
        }

        let problem =
            match partition_matching(connection, progress_bar, &common_romfile, &header, &roms)
                .await
            {
                Ok((matching, others)) if !matching.is_empty() => {
                    shared_files.known.insert(romfile_id, SharedFile::Copied);
                    for rom in others {
                        let game = find_game_by_id(connection, rom.game_id).await;
                        // another system may list the file with a header this one's leaves out
                        if game.system_id != system.id {
                            continue;
                        }
                        print_warning(
                            progress_bar,
                            &format!(
                                "\"{}\" is another game's file, \"{}\" now misses \"{}\"",
                                romfile.path, game.name, rom.name
                            ),
                        );
                        unlinked.push((rom.id, romfile_id));
                        games_unlinked.push(game.id);
                        shared_files.replaced.push((game.id, rom.id));
                    }
                    continue;
                }
                Ok(_) => format!("matches none of the {} ROMs that share it", roms.len()),
                Err(error) => format!("can't be read ({error:#})"),
            };
        print_warning(
            progress_bar,
            &format!("\"{}\" {problem}, leaving it where it is", romfile.path),
        );
        shared_files.known.insert(romfile_id, SharedFile::Stays);
    }

    if plan::is_planning() {
        plan::note_unlinked(
            unlinked.into_iter().map(|(rom_id, _)| rom_id),
            games_unlinked,
        );
        return Ok(());
    }
    if !unlinked.is_empty() {
        let mut transaction = try_begin_immediate_transaction(connection)
            .await
            .context("Failed to begin immediate transaction")?;
        for (rom_id, romfile_id) in unlinked {
            // unless another run gave the ROM a file meanwhile
            if find_rom_by_id(&mut transaction, rom_id).await.romfile_id == Some(romfile_id) {
                update_rom_romfile(&mut transaction, rom_id, None).await;
            }
        }
        update_games_completion_by_system_id(&mut transaction, system.id).await;
        update_system_completion(&mut transaction, system.id).await;
        commit_transaction(transaction).await;
    }
    Ok(())
}

/// Whether the file at `path` is `rom`, rather than an archive or another container
/// that holds it: a CIA or a PSV has an extension of its own.
fn is_rom_itself(path: &Path, rom_name: &str, custom_extension: Option<&str>) -> bool {
    let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
        return path.extension().is_none() && Path::new(rom_name).extension().is_none();
    };
    !NON_ORIGINAL_EXTENSIONS.contains(&extension.to_lowercase().as_str())
        && (has_extension(Path::new(rom_name), extension) || custom_extension == Some(extension))
}

/// Makes copies of all the moves of a shared file but one, or of all when it stays
/// where a game wants it. It leaves the trash, or does not go there, when a game
/// wants it elsewhere: that one would lose it to `purge-roms --trash` if its copy
/// were not made.
async fn plan_copies(
    connection: &mut SqliteConnection,
    shared_files: &SharedFiles,
    romfile_moves: &mut Vec<RomfileMove<'_>>,
) -> Result<()> {
    let mut copies_to_source = vec![];
    let mut places_by_romfile_id = HashMap::new();
    for romfile_move in romfile_moves.iter_mut() {
        let RomfileMove {
            romfile,
            source,
            path,
            ..
        } = &*romfile_move;
        let copied = shared_files.known.get(&romfile.id) == Some(&SharedFile::Copied);
        let Some(rom_ids_by_path) = shared_files.wanted.get(&romfile.id).filter(|_| copied) else {
            continue;
        };
        // once a file, as each of its places has a move
        let places: &Vec<&PathBuf> = match places_by_romfile_id.entry(romfile.id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let mut places = vec![];
                for place in rom_ids_by_path.keys() {
                    if !is_in_trash(&get_stored_path(connection, romfile, place).await?) {
                        places.push(place);
                    }
                }
                if places.is_empty() {
                    places.extend(rom_ids_by_path.keys());
                }
                entry.insert(places)
            }
        };
        // the first place is the first moved to as well, so that the copies find the
        // file's old place free
        let kept_at = match places.contains(&source) {
            true => source,
            false => places[0],
        };
        if path != kept_at {
            romfile_move.copy = Some(kept_at.clone());
            continue;
        }
        if let Some(rom_ids) = rom_ids_by_path.get(source) {
            let mut game_ids = vec![];
            for rom_id in rom_ids {
                game_ids.push(find_rom_by_id(connection, *rom_id).await.game_id);
            }
            copies_to_source.push(RomfileMove {
                game_ids,
                romfile,
                source: source.clone(),
                path: source.clone(),
                moves_with: (romfile.id, source.clone()),
                rom_ids: rom_ids.clone(),
                copy: Some(kept_at.clone()),
            });
        }
        romfile_move.rom_ids = rom_ids_by_path.values().flatten().copied().collect();
    }
    romfile_moves.extend(copies_to_source);
    Ok(())
}

/// Drops the moves to the trash, patches included, of a file that a game that is kept uses:
/// that one would lose it to `purge-roms --trash`. Copies still go there. The file's games
/// are looked up, as the planning does not see all of them: not those of another system,
/// nor a merged clone whose files are in its parent's archive.
async fn keep_out_of_trash(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile_moves: &mut Vec<RomfileMove<'_>>,
) -> Result<()> {
    let mut trashed: BTreeMap<i64, (&Romfile, HashSet<PathBuf>)> = BTreeMap::new();
    for romfile_move in romfile_moves.iter() {
        let RomfileMove { romfile, path, .. } = romfile_move;
        if romfile_move.copy.is_none()
            && is_in_trash(&get_stored_path(connection, romfile, path).await?)
        {
            let (_, places) = trashed
                .entry(romfile.id)
                .or_insert((romfile, HashSet::new()));
            places.insert(path.clone());
        }
    }
    let mut dropped = HashSet::new();
    for (romfile_id, (romfile, places)) in trashed {
        // none for a patch or a playlist
        let roms = find_roms_by_romfile_id(connection, romfile_id).await;
        let game_ids: Vec<i64> = roms
            .iter()
            .filter(|rom| !plan::is_unlinked(rom.id))
            .map(|rom| rom.game_id)
            .unique()
            .collect();
        let games = find_games_by_ids(connection, &game_ids).await;
        let Some(kept) = games
            .iter()
            .find(|game| plan::sorting(game) != Sorting::Ignored as i64)
        else {
            continue;
        };
        if !is_in_trash(Path::new(&romfile.path)) {
            print_skip(
                progress_bar,
                &format!(
                    "\"{}\" does not go to Trash: \"{}\" is kept, and uses it too",
                    romfile.path, kept.name
                ),
            );
        }
        dropped.extend(places.into_iter().map(|place| (romfile_id, place)));
    }
    romfile_moves.retain(|romfile_move| !dropped.contains(&romfile_move.moves_with));
    Ok(())
}

fn is_in_trash(stored_path: &Path) -> bool {
    stored_path
        .components()
        .any(|component| component.as_os_str() == "Trash")
}

/// How the database would have `romfile` at `path`.
async fn get_stored_path(
    connection: &mut SqliteConnection,
    romfile: &Romfile,
    path: &Path,
) -> Result<PathBuf> {
    Ok(CommonRomfile::from_path(&path)?
        .with_system(romfile.system_id)
        .get_relative_path(connection)
        .await?
        .to_path_buf())
}

/// The `roms` that `romfile` matches, and those it does not. One that lists no
/// hash is in neither: nothing tells.
async fn partition_matching<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    header: &Option<Header>,
    roms: &'a [Rom],
) -> Result<(Vec<&'a Rom>, Vec<&'a Rom>)> {
    let (mut matching, mut others) = (vec![], vec![]);
    for algorithm in HashAlgorithm::iter() {
        let roms = roms
            .iter()
            .filter(|rom| get_hash_algorithm(rom).is_ok_and(|other| other == algorithm))
            .collect_vec();
        if roms.is_empty() {
            continue;
        }
        let (hash, size) = match header {
            Some(header) => {
                romfile
                    .get_headered_hash_and_size(connection, progress_bar, header, 1, 1, &algorithm)
                    .await?
            }
            None => {
                romfile
                    .get_hash_and_size(connection, progress_bar, 1, 1, &algorithm)
                    .await?
            }
        };
        for rom in roms {
            match compare_hash_and_size(rom, &hash, size, &algorithm) {
                Ok(()) => matching.push(rom),
                Err(_) => others.push(rom),
            }
        }
    }
    Ok((matching, others))
}

/// The file to copy: the one its ROMs have, where it was when the moves were planned
/// or where the others now have theirs. Fails when another run changed that.
async fn find_shared_file(
    connection: &mut SqliteConnection,
    romfile_move: &RomfileMove<'_>,
    kept_at: &Path,
) -> Result<Romfile> {
    let RomfileMove {
        romfile, rom_ids, ..
    } = romfile_move;
    let kept_at = get_stored_path(connection, romfile, kept_at).await?;
    let romfile_id = match rom_ids.first() {
        Some(&rom_id) => find_rom_by_id(connection, rom_id).await.romfile_id,
        None => None,
    };
    let row = find_romfiles_by_ids(connection, romfile_id.as_slice())
        .await
        .pop();
    match row {
        Some(row)
            if Path::new(&row.path) == kept_at
                || row.id == romfile.id && row.path == romfile.path =>
        {
            Ok(row)
        }
        _ => bail!(
            "Not copying \"{}\" to \"{}\": another run has moved it",
            romfile.path,
            romfile_move.path.display()
        ),
    }
}

/// Copies a shared file, and links to the copy the ROMs that want it there. The
/// others keep the file.
async fn make_copy(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile_move: &RomfileMove<'_>,
    kept_at: &Path,
) -> Result<()> {
    let path = &romfile_move.path;
    let romfile = find_shared_file(connection, romfile_move, kept_at).await?;
    let source = romfile.as_common(connection).await?.path;
    let destination = path.clone();
    tokio::task::spawn_blocking(move || replace_via_sibling(&source, &destination))
        .await
        .context("File copy task failed")??;
    let mut transaction = try_begin_immediate_transaction(connection)
        .await
        .context("Failed to begin immediate transaction")?;
    let copy_id = CommonRomfile::from_path(path)?
        .create(
            &mut transaction,
            progress_bar,
            RomfileType::Romfile,
            romfile.system_id,
        )
        .await?;
    for &rom_id in &romfile_move.rom_ids {
        // unless another run gave the ROM a file meanwhile
        if find_rom_by_id(&mut transaction, rom_id).await.romfile_id == Some(romfile.id) {
            update_rom_romfile(&mut transaction, rom_id, Some(copy_id)).await;
        }
    }
    commit_transaction(transaction).await;
    plan::note_copied();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn sort_game<'a>(
    connection: &mut SqliteConnection,
    system: &System,
    game: &Game,
    romfiles_by_id: &'a HashMap<i64, Romfile>,
    trashed_patch_ids: &HashSet<i64>,
    merged_parents: Option<&MergedParentIndex>,
    shared_files: &mut SharedFiles,
    subfolder_scheme: &Option<SubfolderScheme>,
) -> Result<Vec<RomfileMove<'a>>> {
    let mut romfile_moves: Vec<RomfileMove> = vec![];

    let roms = find_roms_with_romfile_by_game_id(connection, game.id).await;

    let mut roms_by_game_id: HashMap<i64, Vec<Rom>> = HashMap::new();
    roms.into_iter().for_each(|rom| {
        let group = roms_by_game_id.entry(rom.game_id).or_default();
        group.push(rom);
    });

    let roms = roms_by_game_id.get(&game.id);
    let roms = match roms {
        Some(roms) => roms,
        None => return Ok(romfile_moves),
    };
    for rom in roms {
        if plan::is_unlinked(rom.id) {
            continue;
        }
        // another run may have linked it since the files were read
        let Some(romfile) = romfiles_by_id.get(&rom.romfile_id.unwrap()) else {
            bail!("Another run has changed the files of \"{}\"", game.name);
        };
        // a merged clone's files in its parent's archive follow the parent,
        // while a separate clone archive still sorts with the clone
        if let Some(merged_parents) = merged_parents
            && game.parent_id.is_some()
            && Path::new(&romfile.path)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| ARCHIVE_EXTENSIONS.contains(&extension))
            && merged_parents.is_ancestor_archive(game, romfile)
        {
            continue;
        }
        if shared_files.known.get(&romfile.id) == Some(&SharedFile::Stays) {
            continue;
        }
        let common_romfile = romfile.as_common(connection).await?;
        let new_romfile_path = common_romfile
            .get_sorted_path(connection, system, game, rom, subfolder_scheme, &None)
            .await?;
        shared_files
            .wanted
            .entry(romfile.id)
            .or_default()
            .entry(new_romfile_path.clone())
            .or_default()
            .push(rom.id);
        let in_place = common_romfile.path == new_romfile_path;
        if !in_place || (!trashed_patch_ids.is_empty() && !is_in_trash(Path::new(&romfile.path))) {
            let moves_with = (romfile.id, new_romfile_path.clone());
            let patches = find_patches_by_rom_id(connection, rom.id).await;
            for patch in patches {
                // without a move of the ROM to follow, only what is in the trash moves
                if in_place && !trashed_patch_ids.contains(&patch.romfile_id) {
                    continue;
                }
                let patch_romfile = romfiles_by_id.get(&patch.romfile_id).unwrap();
                let moves = plan_patch_moves(
                    connection,
                    game.id,
                    romfiles_by_id,
                    patch_romfile,
                    &moves_with,
                    in_place,
                )
                .await;
                if !in_place {
                    romfile_moves.extend(moves?);
                    continue;
                }
                let is_trashed = |patch: &RomfileMove| is_in_trash(Path::new(&patch.romfile.path));
                // a patch that is gone, or a recipe that lacks a file it needs, stays, and must
                // not stop the run. A recipe outside the trash can have a folder of that name
                if let Ok(moves) = moves
                    && let Some(patch) = moves.last()
                    && patch.source.is_file()
                    && (is_trashed(patch) || !is_recipe(&patch.source))
                {
                    romfile_moves.extend(moves.into_iter().filter(is_trashed));
                }
            }
            if in_place {
                continue;
            }
            let custom_extension = system.custom_extension.as_deref();
            let rom_ids = match is_rom_itself(&common_romfile.path, &rom.name, custom_extension) {
                true => vec![rom.id],
                false => vec![],
            };
            romfile_moves.push(RomfileMove {
                game_ids: vec![game.id],
                romfile,
                source: common_romfile.path,
                path: new_romfile_path,
                moves_with,
                rom_ids,
                copy: None,
            });
        }
    }
    if let Some(playlist_id) = game.playlist_id {
        let playlist_romfile = romfiles_by_id.get(&playlist_id).unwrap();
        let new_playlist_romfile_path = game
            .get_playlist_path(connection, system, subfolder_scheme)
            .await?;
        let source = playlist_romfile.as_common(connection).await?.path;
        if source != new_playlist_romfile_path {
            romfile_moves.push(RomfileMove {
                game_ids: vec![game.id],
                romfile: playlist_romfile,
                source,
                path: new_playlist_romfile_path.clone(),
                moves_with: (playlist_id, new_playlist_romfile_path),
                rom_ids: vec![],
                copy: None,
            });
        }
    }

    Ok(romfile_moves)
}

/// The moves of a patch, with its delta or the files a recipe needs, that put it beside
/// its ROM, whose file and place `moves_with` are.
async fn plan_patch_moves<'a>(
    connection: &mut SqliteConnection,
    game_id: i64,
    romfiles_by_id: &'a HashMap<i64, Romfile>,
    patch_romfile: &'a Romfile,
    moves_with: &(i64, PathBuf),
    in_place: bool,
) -> Result<Vec<RomfileMove<'a>>> {
    let mut romfile_moves: Vec<RomfileMove> = vec![];
    let (_, rom_path) = moves_with;
    let patch_extension = Path::new(&patch_romfile.path)
        .extension()
        .unwrap()
        .to_str()
        .unwrap();
    let new_patch_romfile_path = rom_path.with_extension(patch_extension);
    let patch_path = patch_romfile.as_common(connection).await?.path;
    for child in find_romfiles_by_parent_id(connection, patch_romfile.id).await {
        if child.romfile_type != RomfileType::Patch as i64 {
            continue;
        }
        let Some(file) = romfiles_by_id.get(&child.id) else {
            continue;
        };
        let source = file.as_common(connection).await?.path;
        let target = if is_recipe(&patch_path) {
            let root = payload::folder(&new_patch_romfile_path);
            let old_root = payload::folder(&patch_path);
            let relative = source.strip_prefix(&old_root)?;
            payload::validate(&old_root, relative)?;
            // a ROM that is in place stops no run: the folder is checked before the move
            if !in_place {
                payload::validate(&root, relative)?;
            }
            let target = root.join(relative);
            if !source.is_file() {
                bail!(
                    "Cannot move recipe payload {} to {}",
                    source.display(),
                    target.display()
                );
            }
            target
        } else {
            // A delta deleted by hand can be regenerated later.
            let Some(ext) = source.extension() else {
                continue;
            };
            if !source.is_file() {
                continue;
            }
            rom_path.with_extension(ext)
        };
        romfile_moves.push(RomfileMove {
            game_ids: vec![game_id],
            romfile: file,
            source,
            path: target,
            moves_with: moves_with.clone(),
            rom_ids: vec![],
            copy: None,
        });
    }
    romfile_moves.push(RomfileMove {
        game_ids: vec![game_id],
        romfile: patch_romfile,
        source: patch_path,
        path: new_patch_romfile_path,
        moves_with: moves_with.clone(),
        rom_ids: vec![],
        copy: None,
    });
    Ok(romfile_moves)
}

/// The title a game is grouped by under `INFER_CLONES`: its name without its
/// regions, languages, versions, release status and edition flags, so that
/// `Game (USA)`, `Game (Europe) (Rev 1)` and `Game (Japan) (Premium Box)` share
/// one, while `Game (USA) (Disc 2)` and `Game (USA) (Bonus Disc)` have their own.
/// An update keeps its version, each version being installed in turn. A name
/// that doesn't follow No-Intro's convention is its own title. The edition
/// flags left out of the title come with it, lowercased.
fn get_title_and_editions(name: &str) -> (String, Vec<String>) {
    parse_title_and_editions(name).unwrap_or_else(|| (name.to_owned(), vec![]))
}

/// The title and edition flags of a clone list search term, which names a game
/// without its regions: `Game (Premium Box)` reads as `Game (World) (Premium
/// Box)` would
fn get_search_term_title_and_editions(search_term: &str) -> (String, Vec<String>) {
    let flags_start = TRAILING_FLAGS_REGEX
        .find(search_term)
        .map_or(search_term.len(), |flags| flags.start());
    let name = format!(
        "{} (World){}",
        &search_term[..flags_start],
        &search_term[flags_start..]
    );
    parse_title_and_editions(&name).unwrap_or_else(|| (search_term.to_owned(), vec![]))
}

fn parse_title_and_editions(name: &str) -> Option<(String, Vec<String>)> {
    let parsed_name = NoIntroName::try_parse(name).ok()?;
    // an update's versions install one after the other, so each is kept
    let update = parsed_name
        .iter()
        .any(|token| matches!(token, NoIntroToken::Flag { flag: "Update", .. }));
    let mut title: Vec<String> = vec![];
    let mut editions: Vec<String> = vec![];
    for token in parsed_name.iter() {
        match token {
            NoIntroToken::Title(text) => title.push(text.to_lowercase()),
            NoIntroToken::Version(versions) if update => {
                for version in versions {
                    title.push(
                        format!(
                            "({}{}{})",
                            version.version_type,
                            version.major,
                            version
                                .minor
                                .map(|minor| format!(".{minor}"))
                                .unwrap_or_default()
                        )
                        .to_lowercase(),
                    );
                }
            }
            NoIntroToken::Media { media_type, number } => {
                title.push(format!("({media_type} {number})").to_lowercase())
            }
            NoIntroToken::Flag { flag_type, flag } => {
                if DISTINCT_FLAG_REGEX.is_match(flag) || !EDITION_FLAGS_REGEX.is_match(flag) {
                    title.push(
                        match flag_type {
                            FlagType::Parenthesized => format!("({flag})"),
                            FlagType::Bracketed => format!("[{flag}]"),
                        }
                        .to_lowercase(),
                    );
                } else {
                    editions.push(flag.to_lowercase());
                }
            }
            _ => {}
        }
    }
    Some((title.join(" "), editions))
}

/// What a game is grouped by under `INFER_CLONES`
#[derive(Eq, Hash, PartialEq)]
enum GroupKey {
    Title(String),
    CloneList(String),
}

/// A clone list title, ready to match games against
struct CloneListMatcher<'a> {
    title: &'a CloneListTitle,
    search_term: SearchTerm,
    match_string: Option<Regex>,
}

enum SearchTerm {
    /// A title, and the edition flags a game needs to match it
    Short(String, Vec<String>),
    Full,
    Regex(Regex),
}

impl<'a> CloneListMatcher<'a> {
    /// None for a title whose regex doesn't compile
    fn new(title: &'a CloneListTitle) -> Option<Self> {
        let search_term = match CloneListNameType::from_i64(title.name_type)? {
            CloneListNameType::Short => {
                let (title, editions) = get_search_term_title_and_editions(&title.search_term);
                SearchTerm::Short(title, editions)
            }
            CloneListNameType::Full => SearchTerm::Full,
            CloneListNameType::Regex => {
                SearchTerm::Regex(Regex::new(&format!("(?i){}", title.search_term)).ok()?)
            }
        };
        let match_string = match &title.match_string {
            Some(pattern) => Some(Regex::new(pattern).ok()?),
            None => None,
        };
        Some(Self {
            title,
            search_term,
            match_string,
        })
    }

    /// How specifically the search term names the game, if it does: a full
    /// name or a regex most, then a title by the edition flags it names
    fn specificity(&self, game: &Game, title: &str, editions: &[String]) -> Option<usize> {
        match &self.search_term {
            SearchTerm::Short(search_title, search_editions) => (search_title == title
                && search_editions
                    .iter()
                    .all(|edition| editions.contains(edition)))
            .then_some(search_editions.len()),
            SearchTerm::Full => (self.title.search_term == game.name).then_some(usize::MAX),
            SearchTerm::Regex(regex) => regex.is_match(&game.name).then_some(usize::MAX),
        }
    }

    /// Whether the game's regions and languages include all the filter's, and
    /// its name matches the filter's pattern
    fn matches_conditions(&self, game: &Game) -> bool {
        if let Some(match_regions) = &self.title.match_regions {
            let regions = Region::try_from_tosec_region(&game.regions).unwrap_or_default();
            if !match_regions.split(',').all(|match_region| {
                Region::try_from_nointro_region(match_region)
                    .is_ok_and(|match_region| match_region.iter().all(|r| regions.contains(r)))
            }) {
                return false;
            }
        }
        if let Some(match_languages) = &self.title.match_languages {
            let languages: Vec<String> = NoIntroName::try_parse(&game.name)
                .map(|name| {
                    name.iter()
                        .filter_map(|token| match token {
                            NoIntroToken::Languages(languages) => Some(languages),
                            _ => None,
                        })
                        .flatten()
                        .map(|language| language.code.to_string())
                        .collect()
                })
                .unwrap_or_default();
            if !match_languages
                .split(',')
                .all(|match_language| languages.iter().any(|l| l == match_language))
            {
                return false;
            }
        }
        self.match_string
            .as_ref()
            .is_none_or(|regex| regex.is_match(&game.name))
    }
}

/// Groups games sharing a title, keeping their order. A clone list title
/// naming a game puts it in the title's group instead, with the title's
/// priority: the most specific one, then the first, whose conditions the game
/// meets.
fn group_games_by_title(
    games: Vec<Game>,
    clone_list_titles: &[CloneListTitle],
) -> (Vec<Vec<Game>>, HashMap<i64, i64>) {
    let matchers: Vec<CloneListMatcher> = clone_list_titles
        .iter()
        .filter_map(CloneListMatcher::new)
        .collect();
    let mut short_matchers: HashMap<&str, Vec<&CloneListMatcher>> = HashMap::new();
    let mut other_matchers: Vec<&CloneListMatcher> = vec![];
    for matcher in &matchers {
        match &matcher.search_term {
            SearchTerm::Short(title, _) => short_matchers.entry(title).or_default().push(matcher),
            _ => other_matchers.push(matcher),
        }
    }

    let mut groups: Vec<Vec<Game>> = vec![];
    let mut group_indices: HashMap<GroupKey, usize> = HashMap::new();
    let mut priorities: HashMap<i64, i64> = HashMap::new();
    for game in games {
        let (title, editions) = get_title_and_editions(&game.name);
        let clone_list_title = short_matchers
            .get(title.as_str())
            .into_iter()
            .flatten()
            .chain(other_matchers.iter())
            .filter_map(|matcher| {
                matcher
                    .specificity(&game, &title, &editions)
                    .map(|specificity| (specificity, matcher))
            })
            .filter(|(_, matcher)| matcher.matches_conditions(&game))
            // the most specific, then the first in the list
            .min_by_key(|(specificity, matcher)| (Reverse(*specificity), matcher.title.id))
            .map(|(_, matcher)| matcher.title);
        let key = match clone_list_title {
            Some(clone_list_title) => {
                priorities.insert(game.id, clone_list_title.priority);
                GroupKey::CloneList(clone_list_title.group_name.clone())
            }
            None => GroupKey::Title(title),
        };
        match group_indices.get(&key) {
            Some(&index) => groups[index].push(game),
            None => {
                group_indices.insert(key, groups.len());
                groups.push(vec![game]);
            }
        }
    }
    (groups, priorities)
}

fn trim_ignored_games(
    games: Vec<Game>,
    languages: &[&str],
    ignored_releases: &[&str],
    ignored_flags: &[&str],
    ignored_categories: &[&str],
    arcade: bool,
) -> (Vec<Game>, Vec<Game>) {
    let (mut ignored_games, games): (Vec<Game>, Vec<Game>) = games
        .into_iter()
        .partition(|game| has_ignored_category(game, ignored_categories));
    let (mut left_games, right_games) =
        trim_ignored_names(games, languages, ignored_releases, ignored_flags, arcade);
    ignored_games.append(&mut left_games);
    (ignored_games, right_games)
}

/// Whether one of the game's DAT categories is in `DISCARD_CATEGORIES`.
fn has_ignored_category(game: &Game, ignored_categories: &[&str]) -> bool {
    game.categories.as_deref().is_some_and(|categories| {
        categories
            .split('|')
            .any(|category| ignored_categories.contains(&category))
    })
}

fn trim_ignored_names(
    games: Vec<Game>,
    languages: &[&str],
    ignored_releases: &[&str],
    ignored_flags: &[&str],
    arcade: bool,
) -> (Vec<Game>, Vec<Game>) {
    if languages.is_empty() && ignored_releases.is_empty() && ignored_flags.is_empty() {
        return (vec![], games);
    }
    // TODO: use drain_filter when it hits stable
    if arcade {
        games.into_iter().partition(|game| {
            let comment = match game.comment.as_ref() {
                Some(comment) => comment,
                None => "",
            };
            for ignored_release in ignored_releases {
                if comment.contains(ignored_release) {
                    return true;
                }
            }
            false
        })
    } else {
        games.into_iter().partition(|game| {
            log::debug!("sort_roms::trim_ignored_games(\"{}\")", game.name);
            if let Ok(name) = NoIntroName::try_parse(&game.name) {
                for token in name.iter() {
                    if let NoIntroToken::Languages(_) = token
                        && !languages.is_empty()
                    {
                        let clean_parsed_languages = clean_languages(&name);
                        if !clean_parsed_languages.is_empty()
                            && !clean_parsed_languages
                                .iter()
                                .any(|language| languages.contains(&language.as_str()))
                        {
                            return true;
                        }
                    }
                    if let NoIntroToken::Release {
                        status: release,
                        number: _,
                    } = token
                    {
                        log::debug!("release: {}", release);
                        if ignored_releases.contains(release) {
                            log::debug!("ignoring release");
                            return true;
                        }
                    }
                    if let NoIntroToken::Flag {
                        flag_type: _,
                        flag: flags,
                    } = token
                    {
                        log::debug!("flags: {}", flags);
                        if ignored_flags.contains(flags) {
                            log::debug!("ignoring flag: {}", flags);
                            return true;
                        }
                        for flag in flags.split(", ") {
                            if ignored_flags.contains(&flag) {
                                log::debug!("ignoring flag: {}", flag);
                                return true;
                            }
                        }
                    }
                }
            }
            false
        })
    }
}

/// The languages of a parsed No-Intro name, tags that don't look like language
/// codes dropped, shared by the `LANGUAGES_ALL` filter and the language
/// ranking of the election
fn clean_languages(name: &NoIntroName) -> Vec<String> {
    name.iter()
        .filter_map(|token| match token {
            NoIntroToken::Languages(languages) => Some(languages),
            _ => None,
        })
        .flatten()
        .filter(|language| {
            LANGUAGE_REGEX.is_match(language.code)
                && (language.variant.is_none() || VARIANT_REGEX.is_match(language.variant.unwrap()))
        })
        .map(|language| language.code.to_string())
        .collect()
}

/// Where a game's languages rank among `preferred_languages`: the annotated
/// languages win over the name's tags, and the name's tags over unknown. The
/// best rank of the preferred languages it ships, `preferred_languages.len()`
/// when neither its annotations nor its name say anything of its languages,
/// and one past that when it ships preferred languages' worth of none.
/// Unknown beats known-absent: a release that doesn't say may still be
/// preferred, one that says otherwise isn't
fn language_rank(
    game: &Game,
    preferred_languages: &[&str],
    annotated_languages: &HashMap<i64, Vec<String>>,
) -> usize {
    // an annotation was verified in the game: the name's tags are moot,
    // whether they promised more or said nothing
    if let Some(languages) = annotated_languages.get(&game.id) {
        return languages
            .iter()
            .filter_map(|language| {
                preferred_languages
                    .iter()
                    .position(|preferred| preferred.eq_ignore_ascii_case(language))
            })
            .min()
            .unwrap_or(preferred_languages.len() + 1);
    }
    let languages = NoIntroName::try_parse(&game.name)
        .map(|name| clean_languages(&name))
        .unwrap_or_default();
    if languages.is_empty() {
        return preferred_languages.len();
    }
    languages
        .iter()
        .filter_map(|language| {
            preferred_languages
                .iter()
                .position(|preferred| preferred == language)
        })
        .min()
        .unwrap_or(preferred_languages.len() + 1)
}

/// Where a game ranks among `one_regions`: the rank of the first of its
/// regions that is a preferred one, past the end when none is
fn region_rank(game: &Game, one_regions: &[Region]) -> usize {
    let regions = Region::try_from_tosec_region(&game.regions).unwrap_or_default();
    one_regions
        .iter()
        .position(|region| regions.contains(region))
        .unwrap_or(one_regions.len())
}

/// The regions whose releases run at 60 Hz: NTSC, and Brazil's PAL-M
const REFRESH_RATE_60_REGIONS: &[Region] = &[
    Region::UnitedStates,
    Region::Japan,
    Region::SouthKorea,
    Region::Taiwan,
    Region::Brazil,
];

/// The regions whose releases run at 50 Hz: PAL and SECAM Europe, and Australia
const REFRESH_RATE_50_REGIONS: &[Region] = &[
    Region::Europe,
    Region::Albania,
    Region::Australia,
    Region::Austria,
    Region::Belgium,
    Region::Bosnia,
    Region::Bulgaria,
    Region::Croatia,
    Region::Cyprus,
    Region::Czechia,
    Region::Denmark,
    Region::Estonia,
    Region::Finland,
    Region::France,
    Region::Germany,
    Region::Greece,
    Region::Hungary,
    Region::Iceland,
    Region::Ireland,
    Region::Italy,
    Region::Latvia,
    Region::Lithuania,
    Region::Luxembourg,
    Region::Netherlands,
    Region::Norway,
    Region::Poland,
    Region::Portugal,
    Region::Romania,
    Region::Russia,
    Region::Serbia,
    Region::Slovakia,
    Region::Slovenia,
    Region::Spain,
    Region::Sweden,
    Region::Switzerland,
    Region::Turkey,
    Region::UnitedKingdom,
    Region::Yugoslavia,
];

/// Whether a release's regions tell its refresh rate, 60 Hz in the NTSC and
/// PAL-M regions, 50 Hz in the PAL and SECAM ones: an inference ranks where
/// the annotation is silent, and both ends of it rank the same, below the
/// annotated 60 and above unknown
fn region_infers_refresh_rate(game: &Game) -> bool {
    let regions = Region::try_from_tosec_region(&game.regions).unwrap_or_default();
    regions
        .iter()
        .any(|region| REFRESH_RATE_60_REGIONS.contains(region))
        || regions
            .iter()
            .any(|region| REFRESH_RATE_50_REGIONS.contains(region))
}

/// Where a game's refresh rate ranks, best first: annotated `60` or `50/60`,
/// then a rate its regions infer, then unknown, then annotated `50`. The
/// regions only guess where the annotations are silent; an annotation was
/// verified in the game, and a verified 50 sinks below a release that
/// simply doesn't say, as unknown outranks known-absent in the languages.
/// Any annotation that isn't `50` tops the ranking, safe only because
/// `import_metadata`'s `REFRESH_RATES` lets nothing else through
fn refresh_rate_rank(game: &Game, annotated_rates: &HashMap<i64, String>) -> usize {
    match annotated_rates.get(&game.id).map(String::as_str) {
        Some("50") => 3,
        Some(_) => 0,
        None => {
            if region_infers_refresh_rate(game) {
                1
            } else {
                2
            }
        }
    }
}

fn compare_versions(a: &[NoIntroVersion], b: &[NoIntroVersion]) -> Ordering {
    let (first_a, first_b) = match (a.first(), b.first()) {
        (Some(a), Some(b)) => (a, b),
        (Some(_), None) => return Ordering::Greater,
        (None, Some(_)) => return Ordering::Less,
        (None, None) => return Ordering::Equal,
    };
    let parse = |v: &NoIntroVersion| -> (u64, u64) {
        let major = v.major.parse::<u64>().unwrap_or(0);
        let minor = v.minor.and_then(|m| m.parse::<u64>().ok()).unwrap_or(0);
        (major, minor)
    };
    parse(first_a).cmp(&parse(first_b))
}

fn sort_games_by_weight(
    game_a: &Game,
    game_b: &Game,
    prefer_parents: bool,
    preferred_regions: &PreferredRegion,
    preferred_versions: &PreferredVersion,
    preferred_flags: &[&str],
) -> Ordering {
    let mut weight_a: u8 = 0;
    let mut weight_b: u8 = 0;

    if prefer_parents {
        if game_a.parent_id.is_none() {
            weight_a += 1;
        } else if game_b.parent_id.is_none() {
            weight_b += 1;
        }
    }

    if preferred_regions != &PreferredRegion::None {
        let regions_a = Region::try_from_tosec_region(&game_a.regions).unwrap_or_default();
        let regions_b = Region::try_from_tosec_region(&game_b.regions).unwrap_or_default();

        match regions_b.len().partial_cmp(&regions_a.len()).unwrap() {
            Ordering::Less => match preferred_regions {
                PreferredRegion::Broad => weight_a += 1,
                PreferredRegion::Narrow => weight_b += 1,
                PreferredRegion::None => {}
            },
            Ordering::Greater => match preferred_regions {
                PreferredRegion::Broad => weight_b += 1,
                PreferredRegion::Narrow => weight_a += 1,
                PreferredRegion::None => {}
            },
            Ordering::Equal => {}
        };
    }

    if preferred_versions != &PreferredVersion::None {
        let mut version_a = None;
        let mut version_b = None;

        if let Ok(name) = NoIntroName::try_parse(&game_a.name) {
            for token in name.iter() {
                if let NoIntroToken::Version(version) = token {
                    version_a = Some(version.to_owned());
                }
            }
        }
        if let Ok(name) = NoIntroName::try_parse(&game_b.name) {
            for token in name.iter() {
                if let NoIntroToken::Version(version) = token {
                    version_b = Some(version.to_owned());
                }
            }
        }
        if let (Some(version_a), Some(version_b)) = (version_a.as_ref(), version_b.as_ref()) {
            match compare_versions(version_a, version_b) {
                Ordering::Greater => match *preferred_versions {
                    PreferredVersion::New => weight_a += 1,
                    PreferredVersion::Old => weight_b += 1,
                    PreferredVersion::None => {}
                },
                Ordering::Less => match *preferred_versions {
                    PreferredVersion::New => weight_b += 1,
                    PreferredVersion::Old => weight_a += 1,
                    PreferredVersion::None => {}
                },
                Ordering::Equal => {}
            };
        } else if version_a.is_some() {
            match *preferred_versions {
                PreferredVersion::New => weight_a += 1,
                PreferredVersion::Old => weight_b += 1,
                PreferredVersion::None => {}
            }
        } else if version_b.is_some() {
            match *preferred_versions {
                PreferredVersion::New => weight_b += 1,
                PreferredVersion::Old => weight_a += 1,
                PreferredVersion::None => {}
            }
        }
    }

    if !preferred_flags.is_empty() {
        if let Ok(name) = NoIntroName::try_parse(&game_a.name) {
            for token in name.iter() {
                if let NoIntroToken::Flag {
                    flag_type: _,
                    flag: flags,
                } = token
                {
                    for flag in flags.split(", ") {
                        if preferred_flags.contains(&flag) {
                            weight_a += 1;
                        }
                    }
                }
            }
        }
        if let Ok(name) = NoIntroName::try_parse(&game_b.name) {
            for token in name.iter() {
                if let NoIntroToken::Flag {
                    flag_type: _,
                    flag: flags,
                } = token
                {
                    for flag in flags.split(", ") {
                        if preferred_flags.contains(&flag) {
                            weight_b += 1;
                        }
                    }
                }
            }
        }
    }

    // compare in reverse, we want higher weight first
    weight_b.partial_cmp(&weight_a).unwrap()
}

#[cfg(test)]
mod tests;
