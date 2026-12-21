use super::archive::AsArchive;
use super::chd::{AsChd, ChdRomfile, ChdType};
use super::common::*;
use super::database::{find_romfile_by_id, find_roms_with_romfile_by_size_and_sha1_and_system_id};
use super::gdi::{AsGdi, GdiRomfile, is_gdi_name, parse_gdi_track_names, partition_gdi_roms};
use super::mimetype::{ARCHIVE_EXTENSIONS, CHD_EXTENSION, CUE_EXTENSION};
use super::model::{Rom, Romfile};
use super::nsz::{AsNsz, NspRomfile, ToNsp};
use super::progress::{print_warning, stop_action};
use super::rvz::AsRvz;
use super::xso::AsXso;
use anyhow::{Context, Result, bail};
use indexmap::map::IndexMap;
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// A romfile decoded to a neutral format, along with the original file it came from.
pub struct Decoded<T> {
    pub source: CommonRomfile,
    pub inner: T,
}

/// Extracts the single file contained in an archive into the tmp directory.
pub async fn archive_to_common(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    rom: &Rom,
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<Decoded<CommonRomfile>> {
    let archive_romfile = romfile
        .as_common(connection)
        .await?
        .as_archive(progress_bar, Some(rom))
        .await?
        .pop()
        .unwrap();
    let inner = archive_romfile
        .to_common(progress_bar, &tmp_directory.path())
        .await?;
    Ok(Decoded {
        source: archive_romfile.romfile,
        inner,
    })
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
                        .is_ok_and(|(.., chd_sha1, _, _, _)| chd_sha1 == *parent_sha1);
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
                if let Ok((_, _, _, chd_sha1, parent_sha1, _, _)) = common_romfile.parse_chd().await
                {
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

/// Extracts a CUE/BIN set from an archive into the tmp directory.
pub async fn archive_to_cue_bin(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    cue_rom: &Rom,
    bin_roms: &[&Rom],
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<Decoded<CueBinRomfile>> {
    let source = romfile.as_common(connection).await?;
    let cue_romfile = source
        .clone()
        .as_archive(progress_bar, Some(cue_rom))
        .await?
        .pop()
        .unwrap()
        .to_common(progress_bar, &tmp_directory.path())
        .await?;
    let mut bin_romfiles: Vec<CommonRomfile> = vec![];
    for bin_rom in bin_roms {
        bin_romfiles.push(
            source
                .clone()
                .as_archive(progress_bar, Some(bin_rom))
                .await?
                .pop()
                .unwrap()
                .to_common(progress_bar, &tmp_directory.path())
                .await?,
        );
    }
    Ok(Decoded {
        source,
        inner: cue_romfile.as_cue_bin(bin_romfiles)?,
    })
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

/// The value of `result`, or none once its error is shown as a warning: a game
/// that cannot be read is skipped rather than stopping the run.
pub fn or_skip_game<T>(progress_bar: &ProgressBar, result: Result<T>) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            // the action that failed did not stop its own spinner
            stop_action(progress_bar);
            print_warning(progress_bar, &format!("{error:#}, skipping"));
            None
        }
    }
}

/// [`or_skip_game`] for a GDI game, where the error of any other game stands.
pub fn or_skip_gdi_game<T>(
    progress_bar: &ProgressBar,
    is_gdi: bool,
    result: Result<T>,
) -> Result<Option<T>> {
    match is_gdi {
        true => Ok(or_skip_game(progress_bar, result)),
        false => result.map(Some),
    }
}

/// Whether some of a game's `romfiles` are in the trash and others are not, as
/// check-roms leaves a game with a bad file. What a conversion writes beside
/// the trashed one would be purged with it, the good files it was made of gone.
pub fn is_partly_in_trash<'a>(romfiles: impl IntoIterator<Item = &'a Romfile>) -> bool {
    let (trashed, kept): (Vec<&Romfile>, Vec<&Romfile>) =
        romfiles.into_iter().partition(|romfile| {
            Path::new(&romfile.path)
                .components()
                .any(|component| component.as_os_str() == "Trash")
        });
    !trashed.is_empty() && !kept.is_empty()
}

/// Fails when `romfile` is no longer on disk.
fn ensure_on_disk(romfile: &CommonRomfile) -> Result<()> {
    if !romfile.path.is_file() {
        bail!("\"{}\" not found", romfile.path.display());
    }
    Ok(())
}

/// The loose files of `extra_roms`, a GDI game's companions such as `IP.BIN`,
/// all of them on disk.
pub async fn companion_romfiles(
    connection: &mut SqliteConnection,
    romfiles_by_id: &HashMap<i64, Romfile>,
    extra_roms: &[&Rom],
) -> Result<Vec<CommonRomfile>> {
    let mut extra_romfiles = Vec::with_capacity(extra_roms.len());
    for extra_rom in extra_roms {
        let extra_romfile_id = extra_rom
            .romfile_id
            .with_context(|| format!("Companion ROM \"{}\" has no romfile", extra_rom.name))?;
        let extra_romfile = romfiles_by_id
            .get(&extra_romfile_id)
            .with_context(|| format!("Missing romfile {extra_romfile_id}"))?
            .as_common(connection)
            .await?;
        // taken for the companion, the game's own archive would be packed into itself
        let extension = extra_romfile.path.extension().and_then(OsStr::to_str);
        if extension.is_some_and(|extension| ARCHIVE_EXTENSIONS.contains(&extension)) {
            bail!(
                "Companion ROM \"{}\" is in an archive, \"{}\"",
                extra_rom.name,
                extra_romfile.path.display()
            );
        }
        ensure_on_disk(&extra_romfile)?;
        extra_romfiles.push(extra_romfile);
    }
    Ok(extra_romfiles)
}

/// A GDI set extracted from an archive alongside its partitioned ROM metadata.
pub struct ExtractedGdi<'a> {
    pub decoded: Decoded<GdiRomfile>,
    pub gdi_rom: &'a Rom,
    pub track_roms: Vec<&'a Rom>,
    pub extra_roms: Vec<&'a Rom>,
}

/// Extracts a GDI sheet and its referenced tracks from an archive into `tmp_directory`.
pub async fn archive_to_gdi<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    roms: &'a [Rom],
    romfile: &Romfile,
    tmp_directory: &TempDir,
) -> Result<ExtractedGdi<'a>> {
    let mut gdi_roms = roms.iter().filter(|rom| is_gdi_name(&rom.name));
    let gdi_rom = gdi_roms.next().context("No GDI ROM found in game")?;
    if gdi_roms.next().is_some() {
        bail!("Multiple GDI ROMs found in game");
    }

    let source = romfile.as_common(connection).await?;
    let gdi_romfile = source
        .clone()
        .as_archive(progress_bar, Some(gdi_rom))
        .await?
        .pop()
        .with_context(|| format!("GDI ROM \"{}\" not found in archive", gdi_rom.name))?
        .to_common(progress_bar, &tmp_directory.path())
        .await?;

    let track_names = parse_gdi_track_names(&gdi_romfile.path)?;
    let rom_refs: Vec<&Rom> = roms.iter().collect();
    let partition = partition_gdi_roms(&rom_refs, &track_names)?;

    let mut track_romfiles = Vec::with_capacity(partition.track_roms.len());
    for track_rom in &partition.track_roms {
        let track_romfile = source
            .clone()
            .as_archive(progress_bar, Some(track_rom))
            .await?
            .pop()
            .with_context(|| format!("GDI track \"{}\" not found in archive", track_rom.name))?
            .to_common(progress_bar, &tmp_directory.path())
            .await?;
        track_romfiles.push(track_romfile);
    }

    Ok(ExtractedGdi {
        decoded: Decoded {
            source,
            inner: gdi_romfile.as_gdi(track_romfiles)?,
        },
        gdi_rom: partition.gdi_rom,
        track_roms: partition.track_roms,
        extra_roms: partition.extra_roms,
    })
}

/// A loose GDI set assembled from disk alongside its partitioned ROM metadata.
pub struct AssembledGdi<'a> {
    pub gdi: GdiRomfile,
    pub gdi_rom: &'a Rom,
    pub track_roms: Vec<&'a Rom>,
}

/// Assembles a GDI set from loose `.gdi` and referenced track romfiles.
pub async fn assemble_gdi<'a>(
    connection: &mut SqliteConnection,
    romfiles_by_id: &HashMap<i64, Romfile>,
    roms: &'a [Rom],
) -> Result<AssembledGdi<'a>> {
    let mut gdi_roms = roms.iter().filter(|rom| is_gdi_name(&rom.name));
    let gdi_rom = gdi_roms.next().context("No GDI ROM found in game")?;
    if gdi_roms.next().is_some() {
        bail!("Multiple GDI ROMs found in game");
    }

    let gdi_romfile_id = gdi_rom
        .romfile_id
        .with_context(|| format!("GDI ROM \"{}\" has no romfile", gdi_rom.name))?;
    let gdi_romfile = romfiles_by_id
        .get(&gdi_romfile_id)
        .with_context(|| {
            format!(
                "Missing romfile {gdi_romfile_id} for GDI ROM \"{}\"",
                gdi_rom.name
            )
        })?
        .as_common(connection)
        .await?;

    let track_names = parse_gdi_track_names(&gdi_romfile.path)?;
    let rom_refs: Vec<&Rom> = roms.iter().collect();
    let partition = partition_gdi_roms(&rom_refs, &track_names)?;

    let mut track_romfiles = Vec::with_capacity(partition.track_roms.len());
    for track_rom in &partition.track_roms {
        let track_romfile_id = track_rom
            .romfile_id
            .with_context(|| format!("GDI track \"{}\" has no romfile", track_rom.name))?;
        let track_romfile = romfiles_by_id
            .get(&track_romfile_id)
            .with_context(|| {
                format!(
                    "Missing romfile {track_romfile_id} for GDI track \"{}\"",
                    track_rom.name
                )
            })?
            .as_common(connection)
            .await?;
        ensure_on_disk(&track_romfile)?;
        track_romfiles.push(track_romfile);
    }

    Ok(AssembledGdi {
        gdi: gdi_romfile.as_gdi(track_romfiles)?,
        gdi_rom: partition.gdi_rom,
        track_roms: partition.track_roms,
    })
}

/// A CHD game's ROMs split by romfile membership and sheet role.
pub struct ChdGameRoms<'a> {
    pub chd_romfile: &'a Romfile,
    pub cue_rom: Option<&'a Rom>,
    pub gdi_rom: Option<&'a Rom>,
    pub chd_roms: Vec<&'a Rom>,
    pub extra_roms: Vec<&'a Rom>,
}

/// Partitions a CHD-backed game's ROMs into the CHD romfile, optional sheet,
/// ROMs stored inside the CHD, and any loose companion ROMs.
pub fn partition_chd_game_roms<'a>(
    roms: &'a [Rom],
    romfiles_by_id: &'a HashMap<i64, Romfile>,
) -> Result<ChdGameRoms<'a>> {
    let mut chd_romfile: Option<&'a Romfile> = None;
    for rom in roms {
        let romfile_id = rom
            .romfile_id
            .with_context(|| format!("ROM \"{}\" has no romfile", rom.name))?;
        let romfile = romfiles_by_id
            .get(&romfile_id)
            .with_context(|| format!("Missing romfile {romfile_id} for ROM \"{}\"", rom.name))?;
        let is_chd = Path::new(&romfile.path)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(CHD_EXTENSION));
        if is_chd {
            match chd_romfile {
                Some(existing) if existing.id != romfile.id => bail!("Multiple CHDs found"),
                None => chd_romfile = Some(romfile),
                _ => {}
            }
        }
    }
    let chd_romfile = chd_romfile.context("No CHD romfile found")?;

    let mut cue_rom: Option<&'a Rom> = None;
    let mut gdi_rom: Option<&'a Rom> = None;
    let mut chd_roms = Vec::new();
    let mut extra_roms = Vec::new();

    for rom in roms {
        if rom.romfile_id == Some(chd_romfile.id) {
            chd_roms.push(rom);
        } else if is_gdi_name(&rom.name) {
            if gdi_rom.is_some() {
                bail!("Multiple GDI ROMs found in game");
            }
            gdi_rom = Some(rom);
        } else if Path::new(&rom.name)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(CUE_EXTENSION))
        {
            if cue_rom.is_some() {
                bail!("Multiple CUE ROMs found in game");
            }
            cue_rom = Some(rom);
        } else {
            extra_roms.push(rom);
        }
    }

    Ok(ChdGameRoms {
        chd_romfile,
        cue_rom,
        gdi_rom,
        chd_roms,
        extra_roms,
    })
}
