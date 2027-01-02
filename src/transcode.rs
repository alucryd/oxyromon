use super::archive::{ArchiveRomfile, AsArchive};
use super::chd::{AsChd, ChdRomfile, ChdType};
use super::common::*;
use super::database::{find_romfile_by_id, find_roms_with_romfile_by_size_and_sha1_and_system_id};
use super::gdi::{GdiRomfile, GdiTrack, find_gdi_track_roms};
use super::mimetype::{CHD_EXTENSION, CUE_EXTENSION, GDI_EXTENSION, has_extension};
use super::model::{Header, Rom, Romfile};
use super::nsz::{AsNsz, NspRomfile, ToNsp};
use super::progress::{print_warning, stop_action};
use super::rvz::AsRvz;
use super::util::paths_refer_to_same_file;
use super::xso::AsXso;
use anyhow::{Context, Result, bail};
use indexmap::map::IndexMap;
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// A romfile decoded to a neutral format, along with the original file it came from.
pub struct Decoded<T> {
    pub source: CommonRomfile,
    pub inner: T,
}

/// The file of an archive that holds `rom`, or none once a warning is shown.
pub async fn find_archived_rom(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    rom: &Rom,
    romfile: &Romfile,
) -> Result<Option<ArchiveRomfile>> {
    let archive = romfile.as_common(connection).await?;
    let archive_romfile = archive
        .as_archive(progress_bar, Some(rom))
        .await?
        .into_iter()
        .next()
        .with_context(|| format!("Failed to find \"{}\" in \"{archive}\"", rom.name));
    Ok(or_skip_game(progress_bar, archive_romfile))
}

/// Extracts the file of an archive that holds `rom` into the tmp directory, or
/// returns none once a warning is shown.
pub async fn archive_to_common(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    rom: &Rom,
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<Option<Decoded<CommonRomfile>>> {
    let Some(archive_romfile) = find_archived_rom(connection, progress_bar, rom, romfile).await?
    else {
        return Ok(None);
    };
    let inner = archive_romfile
        .to_common(progress_bar, &tmp_directory.path())
        .await?;
    Ok(Some(Decoded {
        source: archive_romfile.romfile,
        inner,
    }))
}

/// Views a plain romfile as its own source, no decoding needed.
pub async fn common_as_source(
    connection: &mut SqliteConnection,
    romfile: &Romfile,
) -> Result<Decoded<CommonRomfile>> {
    let common_romfile = romfile.as_common(connection).await?;
    Ok(Decoded {
        source: common_romfile.clone(),
        inner: common_romfile,
    })
}

/// Parses a CHD romfile, resolving its parent if any.
pub async fn romfile_as_chd(
    connection: &mut SqliteConnection,
    romfile: &Romfile,
) -> Result<ChdRomfile> {
    match romfile.parent_id {
        Some(parent_id) => {
            let parent_chd_romfile = find_romfile_by_id(connection, parent_id)
                .await
                .as_common(connection)
                .await?
                .as_chd()
                .await?;
            romfile
                .as_common(connection)
                .await?
                .as_chd_with_parent(parent_chd_romfile)
                .await
        }
        None => {
            let mut chd_romfile = romfile.as_common(connection).await?.as_chd().await?;
            // a split arcade set keeps the CHD a clone's delta reads from in its
            // parent's folder, where as_chd does not look: find it by its `<disk>`
            // row and, when several games list that disk, take the file that is that CHD
            if chd_romfile.parent_romfile.is_none()
                && let Some(system_id) = romfile.system_id
                && let Some(parent_sha1) = &chd_romfile.parent_sha1
            {
                let parent_romfile_ids = find_roms_with_romfile_by_size_and_sha1_and_system_id(
                    connection,
                    0,
                    parent_sha1,
                    system_id,
                )
                .await
                .into_iter()
                .filter_map(|rom| rom.romfile_id);
                let mut is_there = false;
                for parent_romfile_id in parent_romfile_ids {
                    let candidate = find_romfile_by_id(connection, parent_romfile_id)
                        .await
                        .as_common(connection)
                        .await?;
                    let is_parent = candidate
                        .parse_chd()
                        .await
                        .is_ok_and(|(.., chd_sha1, _, _)| chd_sha1 == *parent_sha1);
                    let candidate_is_there = candidate.path.exists();
                    if is_parent
                        || chd_romfile.parent_romfile.is_none()
                        || (candidate_is_there && !is_there)
                    {
                        chd_romfile.parent_romfile = Some(candidate);
                        is_there = candidate_is_there;
                    }
                    if is_parent {
                        break;
                    }
                }
            }
            Ok(chd_romfile)
        }
    }
}

/// The lineage-relevant part of a CHD's header.
struct ParsedChd {
    game_id: i64,
    romfile_id: i64,
    path: PathBuf,
    chd_sha1: String,
    parent_sha1: Option<String>,
}

/// How many children levels hang below `game_id`, memoized.
fn depth(
    game_id: i64,
    children_by_game: &HashMap<i64, Vec<i64>>,
    depths: &mut HashMap<i64, usize>,
) -> usize {
    if let Some(depth) = depths.get(&game_id) {
        return *depth;
    }
    // CHDs reading from each other in a cycle cannot be ordered: break the
    // cycle by treating the game as if it had no children
    depths.insert(game_id, 0);
    let mut max_depth = 0;
    for child_game_id in children_by_game
        .get(&game_id)
        .map_or(&[] as &[i64], Vec::as_slice)
    {
        max_depth = max_depth.max(depth(*child_game_id, children_by_game, depths) + 1);
    }
    depths.insert(game_id, max_depth);
    max_depth
}

/// Which CHD of a batch of games reads from which, learned from the CHDs.
///
/// A child CHD stores the SHA-1 of the parent it reads from, but the `parent_id`
/// column only records that link for the CHDs oxyromon created itself, so the
/// children of an imported set are only known through their headers. Converting
/// a CHD rewrites or removes it: children have to be converted before their
/// parents, and a parent whose children are still on disk has to be left alone.
pub struct ChdLineage {
    /// how deep each game sits in its chain, 0 for a CHD no other reads from
    depths: HashMap<i64, usize>,
    /// the paths of the children reading from each CHD, by romfile id
    children: HashMap<i64, Vec<PathBuf>>,
}

impl ChdLineage {
    /// Reads the header of every CHD of `games` to find which of them read from
    /// which.
    pub async fn load(
        connection: &mut SqliteConnection,
        games: &IndexMap<i64, Vec<Rom>>,
        romfiles_by_id: &HashMap<i64, Romfile>,
    ) -> Result<Self> {
        let mut rom_directories = RomDirectories::default();
        let mut parsed: Vec<ParsedChd> = Vec::new();
        let mut seen: HashSet<i64> = HashSet::new();
        for (game_id, roms) in games {
            for rom in roms {
                let romfile_id = rom.romfile_id.unwrap();
                // the cue sheet of a CD's CHD is a second rom on the same romfile
                if !seen.insert(romfile_id) {
                    continue;
                }
                let romfile = romfiles_by_id.get(&romfile_id).unwrap();
                if !romfile.path.ends_with(CHD_EXTENSION) {
                    continue;
                }
                let path = rom_directories
                    .resolve(connection, romfile.system_id, &romfile.path)
                    .await;
                let common_romfile = CommonRomfile {
                    path: path.clone(),
                    system_id: None,
                };
                // a CHD whose header cannot be read cannot be ordered, and the
                // conversion of that CHD is what will report it
                if let Ok((_, _, _, chd_sha1, parent_sha1, _)) = common_romfile.parse_chd().await {
                    parsed.push(ParsedChd {
                        game_id: *game_id,
                        romfile_id,
                        path,
                        chd_sha1,
                        parent_sha1,
                    });
                }
            }
        }

        let games_by_chd_sha1: HashMap<&str, (i64, i64)> = parsed
            .iter()
            .map(|chd| (chd.chd_sha1.as_str(), (chd.game_id, chd.romfile_id)))
            .collect();
        // the games holding the CHDs read by each game's CHDs, and the children
        // of each CHD
        let mut children_by_game: HashMap<i64, Vec<i64>> = HashMap::new();
        let mut children: HashMap<i64, Vec<PathBuf>> = HashMap::new();
        for chd in &parsed {
            let Some(parent_sha1) = &chd.parent_sha1 else {
                continue;
            };
            let Some((parent_game_id, parent_romfile_id)) =
                games_by_chd_sha1.get(parent_sha1.as_str())
            else {
                // the parent is not part of the conversion, it cannot be ordered either
                continue;
            };
            if *parent_game_id == chd.game_id {
                continue;
            }
            children_by_game
                .entry(*parent_game_id)
                .or_default()
                .push(chd.game_id);
            children
                .entry(*parent_romfile_id)
                .or_default()
                .push(chd.path.clone());
        }

        let mut depths: HashMap<i64, usize> = HashMap::new();
        for game_id in games.keys() {
            depth(*game_id, &children_by_game, &mut depths);
        }
        Ok(Self { depths, children })
    }

    /// Orders `games` so that children are converted before their parents, and
    /// parents whose children are still to come after them.
    pub fn sort(&self, games: &mut IndexMap<i64, Vec<Rom>>) {
        games.sort_by_key(|game_id, _| self.depths.get(game_id).copied().unwrap_or(0));
    }

    /// Whether children of the CHD are still on disk, and were therefore not
    /// converted before it.
    pub fn has_children(&self, romfile_id: i64) -> bool {
        self.children
            .get(&romfile_id)
            .is_some_and(|children| children.iter().any(|path| path.is_file()))
    }
}

/// Decodes a DVD CHD to ISO in the tmp directory, resolving its parent if any.
/// Returns None when the CHD is not a DVD.
pub async fn chd_to_iso(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<Option<Decoded<IsoRomfile>>> {
    let chd_romfile = romfile_as_chd(connection, romfile).await?;
    if chd_romfile.chd_type != ChdType::Dvd {
        return Ok(None);
    }
    let inner = chd_romfile
        .to_iso(progress_bar, &tmp_directory.path())
        .await?;
    Ok(Some(Decoded {
        source: chd_romfile.romfile,
        inner,
    }))
}

/// Decodes a CSO/ZSO to ISO in the tmp directory.
pub async fn xso_to_iso(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<Decoded<IsoRomfile>> {
    let xso_romfile = romfile.as_common(connection).await?.as_xso().await?;
    let inner = xso_romfile
        .to_iso(progress_bar, &tmp_directory.path())
        .await?;
    Ok(Decoded {
        source: xso_romfile.romfile,
        inner,
    })
}

/// Decodes an NSZ to NSP in the tmp directory.
pub async fn nsz_to_nsp(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<Decoded<NspRomfile>> {
    let nsz_romfile = romfile.as_common(connection).await?.as_nsz()?;
    let inner = nsz_romfile
        .to_nsp(progress_bar, &tmp_directory.path())
        .await?;
    Ok(Decoded {
        source: nsz_romfile.romfile,
        inner,
    })
}

/// Decodes an RVZ to ISO in the tmp directory.
pub async fn rvz_to_iso(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<Decoded<IsoRomfile>> {
    let rvz_romfile = romfile.as_common(connection).await?.as_rvz()?;
    let inner = rvz_romfile
        .to_iso(progress_bar, &tmp_directory.path())
        .await?;
    Ok(Decoded {
        source: rvz_romfile.romfile,
        inner,
    })
}

/// Extracts a CUE/BIN set from an archive into the tmp directory, or returns none
/// once a warning is shown, when one of its files is not there.
pub async fn archive_to_cue_bin(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    cue_rom: &Rom,
    bin_roms: &[&Rom],
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<Option<Decoded<CueBinRomfile>>> {
    let Some(cue) =
        archive_to_common(connection, progress_bar, cue_rom, romfile, tmp_directory).await?
    else {
        return Ok(None);
    };
    let mut bin_romfiles: Vec<CommonRomfile> = vec![];
    for bin_rom in bin_roms {
        let Some(bin) =
            archive_to_common(connection, progress_bar, bin_rom, romfile, tmp_directory).await?
        else {
            return Ok(None);
        };
        bin_romfiles.push(bin.inner);
    }
    Ok(Some(Decoded {
        source: cue.source,
        inner: cue.inner.as_cue_bin(bin_romfiles)?,
    }))
}

/// Assembles a CUE/BIN set from loose cue and bin romfiles.
pub async fn assemble_cue_bin(
    connection: &mut SqliteConnection,
    romfiles_by_id: &HashMap<i64, Romfile>,
    cue_rom: &Rom,
    bin_roms: &[&Rom],
) -> Result<CueBinRomfile> {
    let cue_romfile = romfiles_by_id
        .get(&cue_rom.romfile_id.unwrap())
        .unwrap()
        .as_common(connection)
        .await?;
    let mut bin_romfiles: Vec<CommonRomfile> = vec![];
    for bin_rom in bin_roms {
        bin_romfiles.push(
            romfiles_by_id
                .get(&bin_rom.romfile_id.unwrap())
                .unwrap()
                .as_common(connection)
                .await?,
        );
    }
    cue_romfile.as_cue_bin(bin_romfiles)
}

/// The files of `roms`, each after its ROM.
pub async fn romfiles_as_common<'a>(
    connection: &mut SqliteConnection,
    romfiles_by_id: &HashMap<i64, Romfile>,
    roms: &[&'a Rom],
) -> Result<Vec<(&'a Rom, CommonRomfile)>> {
    let mut files = Vec::with_capacity(roms.len());
    for &rom in roms {
        let romfile = &romfiles_by_id[&rom.romfile_id.unwrap()];
        files.push((rom, romfile.as_common(connection).await?));
    }
    Ok(files)
}

/// A GDI set whose files are loose, with their ROMs.
pub struct AssembledGdi<'a> {
    pub gdi: GdiRomfile,
    pub gdi_rom: &'a Rom,
    /// Those of its tracks, in the same order.
    pub track_roms: Vec<&'a Rom>,
    /// The files its sheet does not list, such as `IP.BIN`.
    pub companions: Vec<(&'a Rom, CommonRomfile)>,
}

/// The one GDI sheet of `sheets`, those of a game, and what it reads. Fails unless it is
/// good.
pub async fn read_gdi_sheet<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    mut sheets: Vec<(&'a Rom, CommonRomfile)>,
) -> Result<(&'a Rom, CommonRomfile, String)> {
    if let [(_, first), (other, _), ..] = sheets.as_slice() {
        bail!(
            "Multiple GDI sheets found, \"{}\" and \"{}\"",
            first.path.display(),
            other.name
        );
    }
    let (gdi_rom, gdi_romfile) = sheets.pop().context("No GDI sheet found")?;
    gdi_romfile
        .check(connection, progress_bar, header, &[gdi_rom])
        .await
        .with_context(|| format!("Failed to check \"{}\"", gdi_romfile.path.display()))?;
    let sheet = tokio::fs::read_to_string(&gdi_romfile.path)
        .await
        .with_context(|| format!("Failed to read \"{}\"", gdi_romfile.path.display()))?;
    Ok((gdi_rom, gdi_romfile, sheet))
}

/// Assembles a GDI set from the loose `files` of a game. Fails unless its one
/// sheet is good and has every track it lists beside it: chd-rs reads them there,
/// and takes one it does not find for an empty one. Fails too when a track starts
/// before the end of the previous one's file: chd-rs would leave sectors out.
pub async fn assemble_gdi<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    files: Vec<(&'a Rom, CommonRomfile)>,
) -> Result<AssembledGdi<'a>> {
    let (sheets, mut companions): (Vec<_>, Vec<_>) = files
        .into_iter()
        .partition(|(rom, _)| has_extension(Path::new(&rom.name), GDI_EXTENSION));
    let (gdi_rom, gdi_romfile, sheet) =
        read_gdi_sheet(connection, progress_bar, header, sheets).await?;
    let gdi_path = gdi_romfile.path.clone();
    let other_roms: Vec<&Rom> = companions.iter().map(|(rom, _)| *rom).collect();
    let (listed_roms, _) = find_gdi_track_roms(&other_roms, &sheet).with_context(|| {
        format!(
            "\"{}\" cannot be read or lists a track its game lacks",
            gdi_path.display()
        )
    })?;

    let mut track_romfiles = Vec::with_capacity(listed_roms.len());
    let mut track_roms = Vec::with_capacity(listed_roms.len());
    let mut previous: Option<(GdiTrack, u64)> = None;
    for (track, track_rom) in listed_roms {
        let index = companions
            .iter()
            .position(|(rom, _)| rom.id == track_rom.id)
            .unwrap();
        let (track_rom, track_romfile) = companions.remove(index);
        let listed_path = gdi_path.with_file_name(&track.name);
        if !listed_path.is_file() || !paths_refer_to_same_file(&listed_path, &track_romfile.path) {
            if track.name != track_rom.name && track_romfile.path.is_file() {
                bail!(
                    "\"{}\" lists \"{}\" as \"{}\", in another case",
                    gdi_path.display(),
                    track_rom.name,
                    track.name
                );
            }
            bail!(
                "\"{}\" does not have \"{}\" beside it",
                gdi_path.display(),
                track_rom.name
            );
        }
        if let Some((previous, size)) = &previous
            && track
                .first_sector
                .checked_sub(previous.first_sector)
                .is_none_or(|sectors| sectors.saturating_mul(previous.sector_size) < *size)
        {
            bail!(
                "\"{}\" has \"{}\" start before the end of \"{}\"",
                gdi_path.display(),
                track.name,
                previous.name
            );
        }
        let size = track_romfile.get_size(connection, progress_bar).await?;
        previous = Some((track, size));
        track_romfiles.push(track_romfile);
        track_roms.push(track_rom);
    }
    Ok(AssembledGdi {
        gdi: GdiRomfile {
            gdi_romfile,
            track_romfiles,
        },
        gdi_rom,
        track_roms,
        companions,
    })
}

/// The ROMs of a game that has a CHD, by where they are.
pub struct ChdGameRoms<'a> {
    pub chd_romfile: &'a Romfile,
    /// The game's first CUE sheet.
    pub cue_rom: Option<&'a Rom>,
    /// Those the CHD holds, at least one.
    pub chd_roms: Vec<&'a Rom>,
    /// Those beside the CHD and its CUE sheet, further sheets included.
    pub extra_roms: Vec<&'a Rom>,
}

impl<'a> ChdGameRoms<'a> {
    /// The sheet of a GDI set, whose CHD has its tracks. A CUE sheet goes first.
    pub fn gdi_rom(&self) -> Option<&'a Rom> {
        self.extra_roms.iter().copied().find(|rom| {
            self.cue_rom.is_none() && has_extension(Path::new(&rom.name), GDI_EXTENSION)
        })
    }

    /// Fails when the game has ROMs beside its CHD and CUE sheet, for the formats
    /// that hold a whole game: those ROMs would be left out.
    pub fn without_extra_roms(self) -> Result<Self> {
        if let Some(rom) = self.extra_roms.first() {
            bail!(
                "Other ROMs beside \"{}\", such as \"{}\"",
                self.chd_romfile.path,
                rom.name
            );
        }
        Ok(self)
    }
}

/// Finds the CHD of a game among its `roms`. Fails when the game has several.
pub fn partition_chd_game_roms<'a>(
    roms: impl IntoIterator<Item = &'a Rom>,
    romfiles_by_id: &'a HashMap<i64, Romfile>,
) -> Result<ChdGameRoms<'a>> {
    let mut chd_romfile: Option<&Romfile> = None;
    let mut cue_rom: Option<&Rom> = None;
    let mut chd_roms = vec![];
    let mut extra_roms = vec![];
    for rom in roms {
        let romfile = romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap();
        if has_extension(Path::new(&romfile.path), CHD_EXTENSION) {
            if let Some(other) = chd_romfile
                && other.id != romfile.id
            {
                bail!(
                    "Multiple CHDs found, \"{}\" and \"{}\"",
                    other.path,
                    romfile.path
                );
            }
            chd_romfile = Some(romfile);
            chd_roms.push(rom);
        } else if cue_rom.is_none() && has_extension(Path::new(&rom.name), CUE_EXTENSION) {
            cue_rom = Some(rom);
        } else {
            extra_roms.push(rom);
        }
    }
    Ok(ChdGameRoms {
        chd_romfile: chd_romfile.context("No CHD found")?,
        cue_rom,
        chd_roms,
        extra_roms,
    })
}

/// The value of `result`, or none once its error is shown as a warning, for the
/// run to go on with the next game.
pub fn or_skip_game<T>(progress_bar: &ProgressBar, result: Result<T>) -> Option<T> {
    result
        .inspect_err(|error| {
            // the action that failed did not stop its own spinner
            stop_action(progress_bar);
            print_warning(progress_bar, &format!("{error:#}, skipping"));
        })
        .ok()
}

/// The CUE sheet of a CD's CHD, or none once a warning is shown: without it,
/// the tracks cannot be told from one another.
pub fn cue_rom_or_skip<'a>(
    progress_bar: &ProgressBar,
    cue_rom: Option<&'a Rom>,
    chd_romfile: &Romfile,
) -> Option<&'a Rom> {
    or_skip_game(
        progress_bar,
        cue_rom.with_context(|| format!("No CUE file for \"{}\"", chd_romfile.path)),
    )
}
