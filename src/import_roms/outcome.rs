//! What became of each file an import was given. The importers note it as they
//! go, wherever they decide; [`summarize`] then tells the CLI, the web UI and
//! MCP the same thing.

use super::{MatchResult, MatchState};
use crate::database::{find_game_by_id, find_rom_by_id};
use crate::model::Rom;
use crate::progress::{print_success, print_warning};
use anyhow::Result;
use indicatif::ProgressBar;
use serde::Serialize;
use sqlx::sqlite::SqliteConnection;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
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
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Input {
    pub name: String,
    pub outcome: Outcome,
    /// Why it, or a part of it, failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<Member>,
}

#[derive(Debug, Serialize)]
pub(crate) struct ImportedGame {
    pub id: i64,
    pub system_id: i64,
    pub name: String,
    pub complete: bool,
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
    stored: BTreeSet<i64>,
    /// Of the inputs before it.
    inputs: BTreeMap<PathBuf, Input>,
    roms: BTreeSet<i64>,
}

tokio::task_local! {
    /// The import under way. A file imported outside of one, as a DAT update
    /// does to move it, is no input: nothing is noted.
    pub(super) static RUN: RefCell<Run>;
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

/// What the matcher found of a file by one of its hashes.
pub(super) fn note_match(match_result: &MatchResult) {
    note(|run| match match_result.state {
        MatchState::Valid => {
            if let Some(member) = run.members.last_mut() {
                member.rom_id = match_result.rom.as_ref().map(|rom| rom.id);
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

/// These ROMs have a file now.
pub(crate) fn note_stored<'a>(roms: impl IntoIterator<Item = &'a Rom>) {
    note(|run| run.stored.extend(roms.into_iter().map(|rom| rom.id)));
}

/// What was stored so far is committed: a later failure does not undo it.
pub(super) fn note_committed() {
    note(|run| run.roms.extend(&run.stored));
}

/// The input at `path` is over: `result` tells whether it failed, which rolls
/// back what it stored.
pub(super) fn finish_input<T>(path: &Path, result: &Result<T>) {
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
            stored.retain(|id| run.roms.contains(id));
        }
        let of_members = members.iter().map(|member| member.outcome).max();
        let left = outcome.max(of_members).unwrap_or(Outcome::Unmatched);
        // a member that matches, but was not stored, is left for what the input is
        for member in &mut members {
            if let Some(id) = member.rom_id {
                member.outcome = match stored.contains(&id) {
                    true => Outcome::Added,
                    false => left,
                };
            }
        }
        let outcome = match stored.is_empty() || result.is_err() {
            true => left,
            false => Outcome::Added,
        };
        run.roms.extend(stored);

        let input = Input {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            outcome,
            reason,
            members,
        };
        // another system searched for the same file
        match run.inputs.get_mut(path) {
            Some(known) => {
                for member in input.members {
                    match known.members.iter_mut().find(|m| m.name == member.name) {
                        Some(known) => known.outcome = known.outcome.max(member.outcome),
                        None => known.members.push(member),
                    }
                }
                if input.outcome > known.outcome {
                    known.outcome = input.outcome;
                    known.reason = input.reason;
                }
            }
            None => {
                run.inputs.insert(path.to_owned(), input);
            }
        }
    });
}

/// The outcome of the import under way, over but for conversions: its games'
/// completion is computed.
pub(super) async fn summarize(connection: &mut SqliteConnection) -> ImportSummary {
    let run = RUN.with(RefCell::take);
    let mut games = BTreeMap::new();
    for id in &run.roms {
        let game_id = find_rom_by_id(connection, *id).await.game_id;
        if let std::collections::btree_map::Entry::Vacant(entry) = games.entry(game_id) {
            let game = find_game_by_id(connection, game_id).await;
            entry.insert(ImportedGame {
                id: game.id,
                system_id: game.system_id,
                complete: game.completion == crate::model::Completion::Full as i64,
                name: game.name,
            });
        }
    }
    ImportSummary {
        inputs: run.inputs.into_values().collect(),
        games: games.into_values().collect(),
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
            [game] if game.complete => Some(format!("Imported \"{}\".", game.name)),
            [game] => Some(format!("Imported \"{}\", still incomplete.", game.name)),
            games => Some(format!(
                "Imported {} ROMs of {} games.",
                self.roms,
                games.len()
            )),
        };
        match self.inputs.as_slice() {
            [] => "No files to import. Nothing added.".to_owned(),
            [input] => {
                let added = added.unwrap_or_else(|| {
                    let name = &input.name;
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
                    format!(
                        "{added} {count} files in {}: {}.",
                        input.name,
                        tally(members)
                    )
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

    /// The counts, the games and the files, those not added first. Files,
    /// members and games past `LISTED` are only counted: a folder can hold
    /// tens of thousands, and each open page is sent this.
    #[cfg(feature = "mcp")]
    pub(crate) fn to_json(&self) -> serde_json::Value {
        const LISTED: usize = 100;
        let mut inputs: Vec<&Input> = self.inputs.iter().collect();
        inputs.sort_by_key(|input| input.outcome == Outcome::Added);
        let files: Vec<Input> = inputs
            .into_iter()
            .take(LISTED)
            .map(|input| Input {
                members: input.members.iter().take(LISTED).cloned().collect(),
                ..input.clone()
            })
            .collect();
        serde_json::json!({
            "file_count": self.inputs.len(),
            "member_count": self.inputs.iter().map(|input| input.members.len()).sum::<usize>(),
            "rom_count": self.roms,
            "game_count": self.games.len(),
            "added": self.count(Outcome::Added),
            "present": self.count(Outcome::Present),
            "unmatched": self.count(Outcome::Unmatched),
            "needs_choice": self.count(Outcome::NeedsChoice),
            "failed": self.count(Outcome::Failed),
            "files": files,
            "games": self.games.iter().take(LISTED).collect::<Vec<_>>(),
        })
    }
}
