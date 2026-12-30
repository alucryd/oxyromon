//! What became of each file an import was given. The importers note it as they
//! go, wherever they decide; [`summarize`] then tells the CLI, the web UI and
//! MCP the same thing.

use super::{MatchResult, MatchState};
use crate::database::{find_games_by_ids, find_roms_with_romfile_by_game_ids};
use crate::model::Rom;
use crate::progress::{print_success, print_warning};
use anyhow::Result;
use indicatif::ProgressBar;
use serde::Serialize;
use sqlx::sqlite::SqliteConnection;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use strum::IntoEnumIterator;

/// From what says the least of a file to what says the most: of two systems'
/// outcomes, or two hashes', the later one here is the file's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, strum::EnumIter)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    Unmatched,
    Present,
    NeedsChoice,
    Failed,
    Added,
}

impl Outcome {
    fn label(self) -> &'static str {
        match self {
            Outcome::Unmatched => "without a match",
            Outcome::Present => "already present",
            Outcome::NeedsChoice => "to choose a match for",
            Outcome::Failed => "failed",
            Outcome::Added => "added",
        }
    }
}

/// A file inside an archive.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Member {
    pub name: String,
    pub outcome: Outcome,
    /// The ROM it matches, which only storing it makes it.
    #[serde(skip)]
    rom_id: Option<i64>,
}

/// A file, or a disc or title folder, given to the import.
#[derive(Clone, Debug)]
pub(crate) struct Input {
    pub name: String,
    pub outcome: Outcome,
    /// Why it, or a part of it, failed.
    pub reason: Option<String>,
    pub members: Vec<Member>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ImportedGame {
    pub id: i64,
    pub system_id: i64,
    pub name: String,
    pub complete: bool,
    /// Added to a custom system by this import, rather than matched.
    pub new: bool,
}

#[derive(Debug)]
pub(crate) struct ImportSummary {
    pub inputs: Vec<Input>,
    pub games: Vec<ImportedGame>,
    pub roms: usize,
}

#[derive(Default)]
pub(super) struct Run {
    /// Of the input being imported.
    outcome: Option<Outcome>,
    reason: Option<String>,
    members: Vec<Member>,
    /// The ROMs it stored, as they were before.
    stored: BTreeMap<i64, Rom>,
    /// Of the inputs before it.
    inputs: BTreeMap<PathBuf, Input>,
    /// The ROMs they stored, each with its game.
    roms: BTreeMap<i64, i64>,
    /// The games added to custom systems.
    new_games: BTreeSet<i64>,
}

tokio::task_local! {
    /// The import under way. A file imported outside of one, as a DAT update
    /// does to move it, is no input: nothing is noted.
    pub(super) static RUN: RefCell<Run>;
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn note(change: impl FnOnce(&mut Run)) {
    let _ = RUN.try_with(|run| change(&mut run.borrow_mut()));
}

impl Run {
    /// Raise the outcome of the member at hand, or of the input when it has none.
    fn raise(&mut self, outcome: Outcome) {
        match self.members.last_mut() {
            Some(member) => member.outcome = member.outcome.max(outcome),
            None => self.outcome = self.outcome.max(Some(outcome)),
        }
    }

    fn match_member(&mut self, rom: &Rom) {
        if let Some(member) = self.members.last_mut() {
            member.rom_id = Some(rom.id);
        }
    }

    /// Keep what became of the input at `path`, which another system can have
    /// searched for too, or which can have been given twice.
    fn record(&mut self, path: &Path, input: Input) {
        let Some(known) = self.inputs.get_mut(path) else {
            self.inputs.insert(path.to_owned(), input);
            return;
        };
        // an archive can hold several members of one name, in the same order
        // each time
        let mut places: HashMap<String, VecDeque<usize>> = HashMap::new();
        for (index, member) in known.members.iter().enumerate() {
            let places = places.entry(member.name.clone()).or_default();
            places.push_back(index);
        }
        for member in input.members {
            match places.get_mut(&member.name).and_then(VecDeque::pop_front) {
                Some(index) => {
                    let known = &mut known.members[index];
                    known.outcome = known.outcome.max(member.outcome);
                }
                None => known.members.push(member),
            }
        }
        let is_tie = input.outcome == known.outcome;
        let (reason, other) = match input.outcome > known.outcome {
            true => (input.reason, known.reason.take()),
            false => (known.reason.take(), input.reason),
        };
        known.outcome = known.outcome.max(input.outcome);
        // what one system failed at is moot once another has the whole file
        let outcomes = known.members.iter().map(|member| member.outcome);
        let is_failed = outcomes
            .chain([known.outcome])
            .any(|outcome| outcome == Outcome::Failed);
        known.reason = match is_failed {
            true => reason.or(other),
            false => reason.filter(|_| !is_tie || other.is_some()),
        };
    }
}

/// The notes that follow are about the file `name` of the archive being imported.
pub(super) fn note_member(name: &str) {
    note(|run| {
        run.members.push(Member {
            name: name.to_owned(),
            outcome: Outcome::Unmatched,
            rom_id: None,
        })
    });
}

/// The member at hand is `rom`.
pub(super) fn note_member_rom(rom: &Rom) {
    note(|run| run.match_member(rom));
}

/// What the matcher found of a file by one of its hashes.
pub(super) fn note_match(match_result: &MatchResult) {
    note(|run| match match_result.state {
        MatchState::Valid => {
            if let Some(rom) = &match_result.rom {
                run.match_member(rom);
            }
        }
        MatchState::Duplicate => run.raise(Outcome::Present),
        MatchState::Skipped => run.raise(Outcome::NeedsChoice),
        MatchState::Invalid => {}
    });
}

/// The library has this file already.
pub(crate) fn note_present() {
    note(|run| run.raise(Outcome::Present));
}

/// Several systems, or none, may be this file's.
pub(super) fn note_needs_choice() {
    note(|run| run.raise(Outcome::NeedsChoice));
}

/// The input is left out for a `reason` that is about neither its hashes nor
/// a choice. It must not name a folder of the server: the web UI shows it.
pub(super) fn note_failure(reason: impl Into<String>) {
    note(|run| {
        run.outcome = run.outcome.max(Some(Outcome::Failed));
        run.reason = Some(reason.into());
    });
}

/// The game was added for the input at hand, which it has now.
pub(super) fn note_new_game(game_id: i64) {
    note(|run| {
        run.new_games.insert(game_id);
    });
}

/// The input at hand could not be stored as the new game added for it, for a
/// reason noted already or not.
pub(super) fn note_not_added() {
    note(|run| {
        run.outcome = Some(Outcome::Failed);
        run.reason
            .get_or_insert_with(|| "it could not be added as a new game".to_owned());
    });
}

/// The inputs under `directory`, or the one at it, that nothing matches.
pub(super) fn unmatched_inputs(directory: &Path) -> Vec<PathBuf> {
    let unmatched = |run: &RefCell<Run>| {
        let run = run.borrow();
        let inputs = run.inputs.iter().filter(|(path, input)| {
            input.outcome == Outcome::Unmatched && path.starts_with(directory)
        });
        inputs.map(|(path, _)| path.clone()).collect()
    };
    RUN.try_with(unmatched).unwrap_or_default()
}

/// These ROMs, given as they were before, have a file now.
pub(crate) fn note_stored<'a>(roms: impl IntoIterator<Item = &'a Rom>) {
    note(|run| {
        for rom in roms {
            run.stored.entry(rom.id).or_insert_with(|| rom.clone());
        }
    });
}

/// The input at `path` is over. When `result` is a failure, what it stored may
/// be rolled back, or committed a file at a time: the database tells.
pub(super) async fn finish_input<T>(
    connection: &mut SqliteConnection,
    path: &Path,
    result: &Result<T>,
) {
    let mut kept = BTreeMap::new();
    if result.is_err() {
        let stored = RUN.try_with(|run| run.borrow().stored.clone());
        kept = stored.unwrap_or_default();
        let game_ids: BTreeSet<i64> = kept.values().map(|rom| rom.game_id).collect();
        let game_ids: Vec<i64> = game_ids.into_iter().collect();
        let roms = find_roms_with_romfile_by_game_ids(connection, &game_ids).await;
        let romfile_ids: HashMap<i64, Option<i64>> =
            roms.iter().map(|rom| (rom.id, rom.romfile_id)).collect();
        // one imported again with --force had a file before
        kept.retain(|id, rom| {
            let romfile_id = romfile_ids.get(id);
            romfile_id.is_some_and(|romfile_id| *romfile_id != rom.romfile_id)
        });
    }
    note(|run| {
        let mut outcome = run.outcome.take();
        let mut reason = run.reason.take();
        let mut members = std::mem::take(&mut run.members);
        let mut stored = std::mem::take(&mut run.stored);
        if let Err(error) = result {
            outcome = Some(Outcome::Failed);
            // its message can name the server's folders
            log::warn!("{}: {error:#}", path.display());
            reason = Some("it could not be read or stored".to_owned());
            stored = kept;
        }
        let of_members = members.iter().map(|member| member.outcome).max();
        let left = outcome.max(of_members).unwrap_or(Outcome::Unmatched);
        // a member that matches, but was not stored, is left for what the input is
        for member in &mut members {
            let Some(id) = member.rom_id else { continue };
            if stored.contains_key(&id) {
                member.outcome = Outcome::Added;
            } else if member.outcome == Outcome::Unmatched {
                member.outcome = left;
            }
        }
        let outcome = match stored.is_empty() || result.is_err() {
            true => left,
            false => Outcome::Added,
        };
        run.roms
            .extend(stored.into_iter().map(|(id, rom)| (id, rom.game_id)));

        let input = Input {
            name: file_name(path),
            outcome,
            reason,
            members,
        };
        run.record(path, input);
    });
}

/// The files imported from `directory` are those `archive`, which was given,
/// was extracted to: they are one input, and its members.
pub(super) fn gather_extracted(archive: &Path, directory: &Path) {
    note(|run| {
        let (extracted, others) = std::mem::take(&mut run.inputs)
            .into_iter()
            .partition::<BTreeMap<_, _>, _>(|(path, _)| path.starts_with(directory));
        run.inputs = others;
        let mut gathered = Input {
            name: file_name(archive),
            outcome: Outcome::Unmatched,
            reason: None,
            members: vec![],
        };
        for (path, input) in extracted {
            gathered.outcome = gathered.outcome.max(input.outcome);
            gathered.reason = gathered.reason.or(input.reason);
            // an archive in the archive has its own
            if input.members.is_empty() {
                let name = path.strip_prefix(directory).unwrap_or(&path);
                gathered.members.push(Member {
                    name: name.to_string_lossy().into_owned(),
                    outcome: input.outcome,
                    rom_id: None,
                });
            } else {
                gathered.members.extend(input.members);
            }
        }
        run.record(archive, gathered);
    });
}

/// The outcome of the import under way, over but for conversions: its games'
/// completion is computed.
pub(super) async fn summarize(connection: &mut SqliteConnection) -> ImportSummary {
    let run = RUN.with(RefCell::take);
    let game_ids: BTreeSet<i64> = run.roms.values().copied().collect();
    let game_ids: Vec<i64> = game_ids.into_iter().collect();
    let mut games = find_games_by_ids(connection, &game_ids).await;
    games.sort_by_key(|game| game.id);
    let games = games.into_iter().map(|game| ImportedGame {
        id: game.id,
        system_id: game.system_id,
        complete: game.completion == crate::model::Completion::Full as i64,
        new: run.new_games.contains(&game.id),
        name: game.name,
    });
    ImportSummary {
        inputs: run.inputs.into_values().collect(),
        games: games.collect(),
        roms: run.roms.len(),
    }
}

/// "2 added, 1 without a match"
fn tally(outcomes: impl Iterator<Item = Outcome> + Clone) -> String {
    Outcome::iter()
        .rev()
        .filter_map(|outcome| {
            let count = outcomes.clone().filter(|other| *other == outcome).count();
            (count > 0).then(|| format!("{count} {}", outcome.label()))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl ImportSummary {
    fn new_game_count(&self) -> usize {
        self.games.iter().filter(|game| game.new).count()
    }

    #[cfg(feature = "mcp")]
    pub(crate) fn count(&self, outcome: Outcome) -> usize {
        self.inputs
            .iter()
            .filter(|input| input.outcome == outcome)
            .count()
    }

    /// The result event of the web UI's job: an error when a file failed and
    /// none was added, skipped when none was for any other reason.
    #[cfg(feature = "server")]
    pub(crate) fn report(&self) -> serde_json::Value {
        let failed = self.roms == 0 && self.count(Outcome::Failed) > 0;
        serde_json::json!({
            "success": !failed,
            "skipped": self.roms == 0 && !failed,
            "message": self.message(),
            "import": self.to_json(),
        })
    }

    /// The whole import in a line: what it added, then what became of its files
    /// when they are several.
    pub(crate) fn message(&self) -> String {
        let added = match self.games.as_slice() {
            [] => None,
            [game] if game.new => Some(format!("Added \"{}\" as a new game.", game.name)),
            [game] if game.complete => Some(format!("Imported \"{}\".", game.name)),
            [game] => Some(format!("Imported \"{}\", still incomplete.", game.name)),
            games => {
                let new = match self.new_game_count() {
                    0 => String::new(),
                    new => format!(", {new} of them new"),
                };
                Some(format!(
                    "Imported {} ROMs of {} games{new}.",
                    self.roms,
                    games.len()
                ))
            }
        };
        match self.inputs.as_slice() {
            [] => "No files to import. Nothing added.".to_owned(),
            [input] => {
                let name = &input.name;
                let added = match (&input.outcome, &input.reason) {
                    (Outcome::Failed, Some(reason)) => {
                        added.map(|added| format!("{added} {name}: {reason}."))
                    }
                    _ => added,
                };
                let added = added.unwrap_or_else(|| {
                    let what = match (input.outcome, &input.reason) {
                        (Outcome::Present, _) => format!("{name} is already in the library."),
                        (Outcome::NeedsChoice, _) => format!("{name} has several matches."),
                        (Outcome::Failed, Some(reason)) => format!("{name}: {reason}."),
                        (Outcome::Failed, None) => format!("Could not import {name}."),
                        (Outcome::Unmatched | Outcome::Added, _) => format!("No match for {name}."),
                    };
                    format!("{what} Nothing added.")
                });
                let members = input.members.iter().map(|member| member.outcome);
                if members.len() > 1 && members.clone().any(|member| member != Outcome::Added) {
                    let count = members.len();
                    format!("{added} {count} files in {name}: {}.", tally(members))
                } else {
                    added
                }
            }
            inputs => format!(
                "{} {} files: {}.",
                added.as_deref().unwrap_or("Nothing added."),
                inputs.len(),
                tally(inputs.iter().map(|input| input.outcome))
            ),
        }
    }

    pub(super) fn print(&self, progress_bar: &ProgressBar) {
        if self.roms > 0 {
            print_success(progress_bar, &self.message());
        } else {
            print_warning(progress_bar, &self.message());
        }
    }

    /// The counts, the games and the files, those not added first, as are the
    /// members of each. Files, members and games past `LISTED` are only counted: a folder can hold
    /// tens of thousands, and each open page is sent this.
    #[cfg(feature = "mcp")]
    pub(crate) fn to_json(&self) -> serde_json::Value {
        const LISTED: usize = 100;
        let mut inputs: Vec<&Input> = self.inputs.iter().collect();
        inputs.sort_by_key(|input| input.outcome == Outcome::Added);
        let files: Vec<serde_json::Value> = inputs
            .into_iter()
            .take(LISTED)
            .map(|input| {
                let mut members: Vec<&Member> = input.members.iter().collect();
                members.sort_by_key(|member| member.outcome == Outcome::Added);
                members.truncate(LISTED);
                serde_json::json!({
                    "name": input.name,
                    "outcome": input.outcome,
                    "reason": input.reason,
                    "member_count": input.members.len(),
                    "members": members,
                })
            })
            .collect();
        let members = self.inputs.iter().flat_map(|input| &input.members);
        let unmatched_members = members
            .clone()
            .filter(|member| member.outcome == Outcome::Unmatched)
            .count();
        serde_json::json!({
            "file_count": self.inputs.len(),
            "member_count": members.count(),
            "rom_count": self.roms,
            "game_count": self.games.len(),
            "new_game_count": self.new_game_count(),
            "added": self.count(Outcome::Added),
            "present": self.count(Outcome::Present),
            "unmatched": self.count(Outcome::Unmatched),
            "unmatched_members": unmatched_members,
            "needs_choice": self.count(Outcome::NeedsChoice),
            "failed": self.count(Outcome::Failed),
            "files": files,
            "games": self.games.iter().take(LISTED).collect::<Vec<_>>(),
        })
    }
}
