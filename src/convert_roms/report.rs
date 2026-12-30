//! What a conversion did to each game, told from the files it had before and
//! after, and what one could do.

use super::*;
use crate::report::Finding;
use std::cell::RefCell;

tokio::task_local! {
    /// The games that failed a check, in the run under way, and why.
    static FAILED: RefCell<HashMap<i64, &'static str>>;
}

fn fail(rom: &Rom, reason: &'static str) {
    let _ = FAILED.try_with(|failed| failed.borrow_mut().insert(rom.game_id, reason));
}

/// Says that the converted files of the game `rom` is of failed their check.
pub(super) fn print_failed_check(progress_bar: &ProgressBar, rom: &Rom) {
    fail(
        rom,
        "The converted file did not match the DAT and was deleted",
    );
    print_error(progress_bar, "Integrity check failed, reverting conversion");
}

/// Says that the files of the game `rom` is of failed their check, before any
/// was converted.
pub(super) fn print_damaged_source(progress_bar: &ProgressBar, rom: &Rom) {
    fail(rom, "One of its files does not match the DAT");
    print_error(progress_bar, "Integrity check failed, skipping conversion");
}

/// A game's files: their paths and sizes.
type Files = Vec<(String, i64)>;

#[derive(Default)]
pub(crate) struct Report {
    converted: usize,
    already: usize,
    skipped: Vec<Finding>,
    failed: Vec<Finding>,
    /// What the systems' files weigh before and after, when it is asked for:
    /// every thin ORE's header is read twice for it.
    #[cfg(feature = "mcp")]
    weights: Option<(u64, u64)>,
}

impl Report {
    #[cfg(feature = "mcp")]
    pub(crate) fn weighing() -> Self {
        Self {
            weights: Some((0, 0)),
            ..Self::default()
        }
    }

    /// Converts `games`, and counts what that did to each.
    pub(super) async fn follow(
        &mut self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        system: System,
        format: &str,
        games: Vec<Game>,
        opts: &ConvertOpts,
    ) -> Result<()> {
        let game_ids: Vec<i64> = games.iter().map(|game| game.id).collect();
        let names: Vec<(i64, bool, String)> = games
            .iter()
            .map(|game| (game.id, game.jbfolder, game.name.clone()))
            .collect();
        let before = files_by_game_id(connection, &game_ids).await;
        #[cfg(feature = "mcp")]
        let system_id = system.id;
        #[cfg(feature = "mcp")]
        let weight = match self.weights {
            Some(_) => weigh(connection, system_id).await,
            None => None,
        };
        let (failed, messages) = FAILED
            .scope(RefCell::default(), async {
                // boxed: these futures are large, and each scope around one
                // moves it over the stack
                let (result, messages) = with_warnings(Box::pin(convert_system(
                    connection,
                    progress_bar,
                    system,
                    format,
                    games,
                    opts,
                )))
                .await;
                result?;
                anyhow::Ok((FAILED.with(RefCell::take), messages))
            })
            .await?;
        #[cfg(feature = "mcp")]
        if let Some((before, after)) = self.weights {
            // a size that cannot be told is left out, the conversion being done
            self.weights = match (weight, weigh(connection, system_id).await) {
                (Some(old), Some(new)) => Some((before + old, after + new)),
                _ => None,
            };
        }
        let after = files_by_game_id(connection, &game_ids).await;
        let none = Files::new();
        for (id, jbfolder, name) in names {
            let old = before.get(&id).unwrap_or(&none);
            let new = after.get(&id).unwrap_or(&none);
            if let Some(reason) = failed.get(&id) {
                self.failed.push(Finding {
                    path: name,
                    reason: reason.to_string(),
                });
            } else if old != new && is_in(format, jbfolder, new) {
                self.converted += 1;
            } else if is_in(format, jbfolder, old) {
                self.already += 1;
            } else {
                let reason =
                    reason(&messages, &name, old).unwrap_or_else(|| match old.is_empty() {
                        true => "It has no file of its own".to_owned(),
                        false => format!("{} does not convert to {format}", current(old)),
                    });
                self.skipped.push(Finding { path: name, reason });
            }
        }
        Ok(())
    }

    pub(crate) fn message(&self) -> String {
        let mut message = format!("{} converted", self.converted);
        for (count, what) in [
            (self.already, "already in this format"),
            (self.skipped.len(), "skipped"),
            (self.failed.len(), "failed"),
        ] {
            if count > 0 {
                message.push_str(&format!(", {count} {what}"));
            }
        }
        #[cfg(feature = "mcp")]
        if let Some((before, after)) = self.weights {
            let (what, bytes) = match before.checked_sub(after) {
                Some(saved) => ("saved", saved),
                None => ("more used", after - before),
            };
            message.push_str(&format!(". {} {what}", HumanBytes(bytes)));
        }
        message
    }

    #[cfg(feature = "mcp")]
    pub(crate) fn to_json(&self) -> serde_json::Value {
        use crate::report::Section;
        let sections: Vec<Section> = [
            (
                "failed",
                "Failed, original kept",
                "The original files are as they were. Verify them, and try again.",
                &self.failed,
            ),
            (
                "skipped",
                "Skipped, not converted",
                "These files are as they were.",
                &self.skipped,
            ),
        ]
        .into_iter()
        .filter(|(_, _, _, files)| !files.is_empty())
        .map(|(status, label, next_step, files)| {
            Section::new(status, label, next_step, files.iter())
        })
        .collect();
        serde_json::json!({
            "message": self.message(),
            "converted": self.converted,
            "already": self.already,
            "bytes_before": self.weights.map(|(before, _)| before),
            "bytes_after": self.weights.map(|(_, after)| after),
            "sections": sections,
        })
    }

    /// The result event of the web UI's job.
    #[cfg(feature = "server")]
    pub(crate) fn event(&self, label: &str) -> serde_json::Value {
        serde_json::json!({
            "success": true,
            "warning": !self.failed.is_empty() || !self.skipped.is_empty(),
            "message": format!("{label}: {}", self.message()),
            "report": self.to_json(),
        })
    }
}

#[cfg(feature = "mcp")]
async fn weigh(connection: &mut SqliteConnection, system_id: i64) -> Option<u64> {
    let weight = async {
        let romfiles = find_system_romfiles(connection, system_id, false).await?;
        crate::ore::actual_size(connection, &romfiles).await
    }
    .await;
    weight
        .inspect_err(|error| log::warn!("Failed to weigh the system: {error:#}"))
        .ok()
}

async fn files_by_game_id(
    connection: &mut SqliteConnection,
    game_ids: &[i64],
) -> HashMap<i64, Files> {
    let roms = find_roms_with_romfile_by_game_ids(connection, game_ids).await;
    let ids: HashSet<i64> = roms.iter().filter_map(|rom| rom.romfile_id).collect();
    let ids: Vec<i64> = ids.into_iter().collect();
    let romfiles: HashMap<i64, Romfile> = find_romfiles_by_ids(connection, &ids)
        .await
        .into_iter()
        .map(|romfile| (romfile.id, romfile))
        .collect();
    let mut files: HashMap<i64, Files> = HashMap::new();
    for rom in roms {
        if let Some(romfile) = rom.romfile_id.and_then(|id| romfiles.get(&id)) {
            let game = files.entry(rom.game_id).or_default();
            game.push((romfile.path.clone(), romfile.size));
        }
    }
    for game in files.values_mut() {
        game.sort();
        game.dedup();
    }
    files
}

/// The files' extensions as they are: conversions match the lower case ones.
fn extensions(files: &Files) -> impl Iterator<Item = String> + Clone + '_ {
    files.iter().filter_map(|(path, _)| {
        let extension = Path::new(path).extension()?;
        Some(extension.to_string_lossy().into_owned())
    })
}

/// Whether a game of these files is in `format`. Files beside the converted one,
/// as a GDI sheet beside its CHD, stay loose. Only a game with an IRD, whose
/// `jbfolder` is set, has a JB folder.
fn is_in(format: &str, jbfolder: bool, files: &Files) -> bool {
    let mut extensions = extensions(files);
    match format {
        "ORIGINAL" => {
            !files.is_empty()
                && !extensions.any(|extension| {
                    NON_ORIGINAL_EXTENSIONS.contains(&extension.as_str())
                        || ARCHIVE_EXTENSIONS.contains(&extension.as_str())
                })
        }
        "JB" => {
            jbfolder && files.len() > 1 && !extensions.any(|extension| extension == ISO_EXTENSION)
        }
        format => extensions.any(|extension| extension.eq_ignore_ascii_case(format)),
    }
}

/// The formats of a game's files, as one word: a container's name, or that they
/// are original ones.
fn current(files: &Files) -> String {
    extensions(files)
        .find(|extension| {
            NON_ORIGINAL_EXTENSIONS.contains(&extension.as_str())
                || ARCHIVE_EXTENSIONS.contains(&extension.as_str())
        })
        .map_or("ORIGINAL".to_owned(), |extension| extension.to_uppercase())
}

/// The warning that names the game or one of its files.
fn reason(messages: &[String], name: &str, files: &Files) -> Option<String> {
    let file_names = files.iter().filter_map(|(path, _)| {
        let name = Path::new(path).file_name()?.to_string_lossy();
        Some([format!("\"{name}\""), format!("/{name}\"")])
    });
    let names: Vec<String> = [format!("\"{name}\"")]
        .into_iter()
        .chain(file_names.flatten())
        .collect();
    messages
        .iter()
        .find(|message| names.iter().any(|name| message.contains(name.as_str())))
        .cloned()
}

/// What converting a system would find, by what its files are now: a file is
/// only read when it is converted, so a game counted as convertible may still
/// be skipped.
#[cfg(feature = "server")]
#[derive(async_graphql::SimpleObject)]
pub(crate) struct Plan {
    /// Where the converted files go.
    directory: String,
    /// The games' formats now.
    current: Vec<FormatCount>,
    /// The formats this system can be converted to.
    pub(super) targets: Vec<Target>,
    /// Games left out as they miss files.
    incomplete: i64,
    /// The size of the largest game's files, what one conversion at a time reads.
    largest: i64,
}

#[cfg(feature = "server")]
#[derive(async_graphql::SimpleObject)]
pub(crate) struct FormatCount {
    pub(super) format: String,
    games: i64,
}

#[cfg(feature = "server")]
#[derive(async_graphql::SimpleObject)]
pub(crate) struct Target {
    pub(super) format: String,
    /// Those that may convert, those in this format, and those it does not take.
    pub(super) convertible: i64,
    pub(super) already: i64,
    pub(super) unsupported: i64,
}

#[cfg(feature = "server")]
pub(crate) async fn plan(connection: &mut SqliteConnection, system: &System) -> Result<Plan> {
    let games = find_full_games_by_system_id(connection, system.id).await;
    let game_ids: Vec<i64> = games.iter().map(|game| game.id).collect();
    let files = files_by_game_id(connection, &game_ids).await;
    let mut roms: HashMap<i64, Vec<Rom>> = HashMap::new();
    for rom in find_original_roms_with_romfile_by_game_ids(connection, &game_ids).await {
        roms.entry(rom.game_id).or_default().push(rom);
    }
    let mut current_counts: std::collections::BTreeMap<String, i64> = Default::default();
    for files in files.values() {
        *current_counts.entry(current(files)).or_default() += 1;
    }
    let targets = ALL_FORMATS
        .iter()
        .filter(|format| format_supported_for_system(system, format))
        .map(|format| {
            let mut target = Target {
                format: format.to_string(),
                convertible: 0,
                already: 0,
                unsupported: 0,
            };
            for game in &games {
                let Some(files) = files.get(&game.id) else {
                    continue;
                };
                let roms = roms.get(&game.id).map_or(&[][..], Vec::as_slice);
                if is_in(format, game.jbfolder, files) {
                    target.already += 1;
                } else if takes(format, game, files, roms) {
                    target.convertible += 1;
                } else {
                    target.unsupported += 1;
                }
            }
            target
        })
        .collect();
    let incomplete = find_games_by_system_id(connection, system.id)
        .await
        .iter()
        .filter(|game| game.completion == Completion::Partial as i64)
        .count();
    Ok(Plan {
        directory: get_system_directory(connection, system)
            .await?
            .display()
            .to_string(),
        current: current_counts
            .into_iter()
            .map(|(format, games)| FormatCount { format, games })
            .collect(),
        targets,
        incomplete: incomplete as i64,
        largest: files
            .values()
            .map(|files| files.iter().map(|(_, size)| size).sum())
            .max()
            .unwrap_or_default(),
    })
}

/// Whether the conversion to `format` handles a game of these files and ROMs.
/// What needs a file read to tell counts as handled.
#[cfg(feature = "server")]
fn takes(format: &str, game: &Game, files: &Files, roms: &[Rom]) -> bool {
    let is = |path: &str, wanted: &[&str]| {
        wanted
            .iter()
            .any(|extension| has_extension(Path::new(path), extension))
    };
    // a hard disk or a laserdisc is told by its content: these are its usual names
    let is_raw = |path: &str| is(path, &[RDSK_EXTENSION, RIFF_EXTENSION, "avi", "hdf", "img"]);
    let has = |wanted: &[&str]| extensions(files).any(|e| wanted.contains(&e.as_str()));
    let holds = |extension: &str| {
        roms.iter()
            .any(|rom| rom.name.ends_with(&format!(".{extension}")))
    };
    let archived = has(&ARCHIVE_EXTENSIONS);
    let archives_one = |extension: &str| archived && roms.len() == 1 && holds(extension);
    match format {
        "7Z" | "ZIP" => !has(&[PSV_EXTENSION, VCI_EXTENSION]),
        "CHD" => {
            has(&[CUE_EXTENSION, ISO_EXTENSION, CSO_EXTENSION, ZSO_EXTENSION])
                || files
                    .iter()
                    .any(|(path, _)| is_raw(path) || is(path, &[GDI_EXTENSION]))
                || archived
                    && match roms {
                        [rom] => is_raw(&rom.name) || is(&rom.name, &[ISO_EXTENSION]),
                        _ => {
                            holds(CUE_EXTENSION)
                                || roms.iter().any(|rom| is(&rom.name, &[GDI_EXTENSION]))
                        }
                    }
        }
        "CSO" | "ZSO" => {
            has(&[ISO_EXTENSION, CHD_EXTENSION, CSO_EXTENSION, ZSO_EXTENSION])
                || archives_one(ISO_EXTENSION)
        }
        "JB" => game.jbfolder && files.iter().any(|(path, _)| is(path, &[ISO_EXTENSION])),
        "NSZ" => has(&[NSP_EXTENSION]) || archives_one(NSP_EXTENSION),
        "RVZ" => has(&[ISO_EXTENSION]) || archives_one(ISO_EXTENSION),
        "WUX" => has(WUD_EXTENSIONS) || has(&[WUA_EXTENSION]) || (archived && holds_one_wud(roms)),
        _ => true,
    }
}
