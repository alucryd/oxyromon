use super::common::*;
use super::config::*;
use super::database::{find_romfile_by_id, find_roms_by_game_id_no_parents, update_rom_romfile};
use super::gdi::{GdiRomfile, order_gdi_track_roms};
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::util::*;
use anyhow::{Context, Result, bail};
use chd_rs::{Chd, VerifyOutcome};
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use strum::{Display, EnumString, VariantNames};
use tempfile::TempDir;

pub const CHD_HUNK_SIZE_RANGE: [usize; 2] = [16, 1048576];

/// The sheets to extract a GDI set's CHD with until one gives the set's tracks.
/// chd-rs moves the pregaps of a GD-ROM made from a CUE/BIN, and only an
/// extraction to CUE/BIN moves them back.
pub const GDI_SET_SHEETS: [&str; 2] = [GDI_EXTENSION, CUE_EXTENSION];

#[derive(Display, PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum ChdCdCompressionAlgorithm {
    None,
    Cdfl,
    Cdlz,
    Cdzl,
    Cdzs,
}

#[derive(Display, PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum ChdDvdCompressionAlgorithm {
    None,
    Flac,
    Huff,
    Lzma,
    Zlib,
    Zstd,
}

#[derive(Display, PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum ChdHdCompressionAlgorithm {
    None,
    Flac,
    Huff,
    Lzma,
    Zlib,
    Zstd,
}

#[derive(Display, PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum ChdLdCompressionAlgorithm {
    None,
    Avhu,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChdType {
    Cd,
    Dvd,
    Hd,
    Ld,
}

pub struct RiffRomfile {
    pub romfile: CommonRomfile,
}

pub trait ToRiff {
    async fn to_riff<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<RiffRomfile>;
}

pub trait AsRiff {
    async fn as_riff(self) -> Result<RiffRomfile>;
}

impl AsRiff for CommonRomfile {
    async fn as_riff(self) -> Result<RiffRomfile> {
        let mimetype = get_mimetype(&self.path).await?;
        if mimetype.is_none() || mimetype.unwrap().extension() != RIFF_EXTENSION {
            bail!("Not a valid riff");
        }
        Ok(RiffRomfile { romfile: self })
    }
}

pub struct RdskRomfile {
    pub romfile: CommonRomfile,
}

pub trait ToRdsk {
    async fn to_rdsk<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<RdskRomfile>;
}

pub trait AsRdsk {
    async fn as_rdsk(self) -> Result<RdskRomfile>;
}

impl AsRdsk for CommonRomfile {
    async fn as_rdsk(self) -> Result<RdskRomfile> {
        let mimetype = get_mimetype(&self.path).await?;
        if mimetype.is_none() || mimetype.unwrap().extension() != RDSK_EXTENSION {
            bail!("Not a valid rdsk");
        }
        Ok(RdskRomfile { romfile: self })
    }
}

pub struct ChdRomfile {
    pub romfile: CommonRomfile,
    pub parent_romfile: Option<CommonRomfile>,
    pub chd_type: ChdType,
    pub size: u64,
    pub sha1: String,
    pub chd_sha1: String,
    /// The CHD SHA-1 of the CHD this one is a delta of, as its header names it
    pub parent_sha1: Option<String>,
    pub track_count: usize,
}

impl GetRomfile for ChdRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

impl Size for ChdRomfile {
    async fn get_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
    ) -> Result<u64> {
        if self.size > 0 {
            Ok(self.size)
        } else {
            let tmp_directory = create_tmp_directory(connection).await?;
            match self.chd_type {
                ChdType::Cd => {
                    bail!("Not possible")
                }
                ChdType::Dvd => {
                    let iso_romfile = self.to_iso(progress_bar, &tmp_directory.path()).await?;
                    Ok(iso_romfile
                        .romfile
                        .get_size(connection, progress_bar)
                        .await?)
                }
                ChdType::Hd => {
                    let rdsk_romfile = self.to_rdsk(progress_bar, &tmp_directory.path()).await?;
                    Ok(rdsk_romfile
                        .romfile
                        .get_size(connection, progress_bar)
                        .await?)
                }
                ChdType::Ld => {
                    let riff_romfile = self.to_riff(progress_bar, &tmp_directory.path()).await?;
                    Ok(riff_romfile
                        .romfile
                        .get_size(connection, progress_bar)
                        .await?)
                }
            }
        }
    }
}

impl HashAndSize for ChdRomfile {
    async fn get_hash_and_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        if hash_algorithm == &HashAlgorithm::Sha1 && !self.sha1.is_empty() && self.size > 0 {
            Ok((self.sha1.clone(), self.size))
        } else {
            let tmp_directory = create_tmp_directory(connection).await?;
            match self.chd_type {
                ChdType::Cd => {
                    bail!("Not possible")
                }
                ChdType::Dvd => {
                    let iso_romfile = self.to_iso(progress_bar, &tmp_directory.path()).await?;
                    Ok(iso_romfile
                        .romfile
                        .get_hash_and_size(
                            connection,
                            progress_bar,
                            position,
                            total,
                            hash_algorithm,
                        )
                        .await?)
                }
                ChdType::Hd => {
                    let rdsk_romfile = self.to_rdsk(progress_bar, &tmp_directory.path()).await?;
                    Ok(rdsk_romfile
                        .romfile
                        .get_hash_and_size(
                            connection,
                            progress_bar,
                            position,
                            total,
                            hash_algorithm,
                        )
                        .await?)
                }
                ChdType::Ld => {
                    let riff_romfile = self.to_riff(progress_bar, &tmp_directory.path()).await?;
                    Ok(riff_romfile
                        .romfile
                        .get_hash_and_size(
                            connection,
                            progress_bar,
                            position,
                            total,
                            hash_algorithm,
                        )
                        .await?)
                }
            }
        }
    }
}

impl Check for ChdRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        print_action(progress_bar, &format!("Checking \"{}\"", self.romfile));
        let tmp_directory = create_tmp_directory(connection).await?;
        match self.chd_type {
            ChdType::Cd => {
                self.check_track_count(roms)?;
                let gdi_rom = match roms.first() {
                    Some(rom) => find_gdi_rom(connection, rom.game_id).await,
                    None => None,
                };
                if let Some(gdi_rom) = gdi_rom {
                    self.extract_gdi_tracks(connection, progress_bar, header, roms, &gdi_rom)
                        .await?;
                } else {
                    let cue_bin_romfile = self
                        .to_cue_bin(progress_bar, &tmp_directory.path(), None, roms, true)
                        .await?;
                    for (rom, bin_romfile) in roms.iter().zip(cue_bin_romfile.bin_romfiles) {
                        bin_romfile
                            .check(connection, progress_bar, header, &[rom])
                            .await?;
                    }
                }
            }
            ChdType::Dvd => {
                let iso_romfile = self.to_iso(progress_bar, &tmp_directory.path()).await?;
                iso_romfile
                    .romfile
                    .check(connection, progress_bar, header, roms)
                    .await?;
            }
            ChdType::Hd => {
                let rdsk_romfile = self.to_rdsk(progress_bar, &tmp_directory.path()).await?;
                rdsk_romfile
                    .romfile
                    .check(connection, progress_bar, header, roms)
                    .await?;
            }
            ChdType::Ld => {
                let riff_romfile = self.to_riff(progress_bar, &tmp_directory.path()).await?;
                riff_romfile
                    .romfile
                    .check(connection, progress_bar, header, roms)
                    .await?;
            }
        }
        Ok(())
    }
}

/// The sheet a game's DAT lists, when the game is a GDI set.
pub async fn find_gdi_rom(connection: &mut SqliteConnection, game_id: i64) -> Option<Rom> {
    find_roms_by_game_id_no_parents(connection, game_id)
        .await
        .into_iter()
        .find(|rom| has_extension(Path::new(&rom.name), GDI_EXTENSION))
}

/// Returns the index of the first of `track_romfiles` that is `rom`, by its size
/// and hash.
pub async fn find_track(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    rom: &Rom,
    track_romfiles: &[CommonRomfile],
) -> Result<Option<usize>> {
    for (index, track_romfile) in track_romfiles.iter().enumerate() {
        // spares hashing every track for every ROM; the DAT's size may leave a header out
        if header.is_none()
            && rom.size > 0
            && track_romfile.get_size(connection, progress_bar).await? != rom.size as u64
        {
            continue;
        }
        if track_romfile
            .check(connection, progress_bar, header, &[rom])
            .await
            .is_ok()
        {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// Puts `roms`, those of a CHD's tracks, in the order of the game's sheet.
/// Returns none when nothing tells that order: only a loose sheet that is still
/// its own ROM, `gdi_rom`, is trusted, or a damaged one would fail a good CHD.
/// A conversion from an archive gives them in the order of the sheet it extracted.
async fn order_by_sheet<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    gdi_rom: &Rom,
    roms: &[&'a Rom],
) -> Option<Vec<&'a Rom>> {
    let gdi_romfile = find_romfile_by_id(connection, gdi_rom.romfile_id?)
        .await
        .as_common(connection)
        .await
        .ok()?;
    if !has_extension(&gdi_romfile.path, GDI_EXTENSION) {
        let is_archived_whole = roms.iter().all(|rom| rom.romfile_id == gdi_rom.romfile_id);
        return is_archived_whole.then(|| roms.to_vec());
    }
    gdi_romfile
        .check(connection, progress_bar, header, &[gdi_rom])
        .await
        .ok()?;
    let sheet = tokio::fs::read_to_string(&gdi_romfile.path).await.ok()?;
    order_gdi_track_roms(roms, &sheet)
}

/// Checks that `track_romfiles` are `roms`, each of them once, in their order when
/// `is_ordered`. Returns each ROM with its track.
async fn check_tracks<'a>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    roms: &[&'a Rom],
    is_ordered: bool,
    mut track_romfiles: Vec<CommonRomfile>,
) -> Result<Vec<(&'a Rom, CommonRomfile)>> {
    let mut tracks = Vec::with_capacity(roms.len());
    for rom in roms {
        let candidates = if is_ordered {
            track_romfiles.get(..1).unwrap_or_default()
        } else {
            &track_romfiles
        };
        let index = find_track(connection, progress_bar, header, rom, candidates)
            .await?
            .with_context(|| format!("CHD track mismatch: \"{}\"", rom.name))?;
        tracks.push((*rom, track_romfiles.remove(index)));
    }
    Ok(tracks)
}

impl ChdRomfile {
    fn check_track_count(&self, roms: &[&Rom]) -> Result<()> {
        if self.track_count != roms.len() {
            bail!(
                "CHD track count mismatch: expected {}, got {}",
                roms.len(),
                self.track_count
            );
        }
        Ok(())
    }

    /// Extracts the CHD's tracks to a temporary directory and checks that they are
    /// `roms`, each of them once, in the order of the game's sheet when it can be
    /// trusted. Returns that directory and each ROM with its track.
    pub async fn extract_gdi_tracks<'a>(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&'a Rom],
        gdi_rom: &Rom,
    ) -> Result<(TempDir, Vec<(&'a Rom, CommonRomfile)>)> {
        self.check_track_count(roms)?;
        let ordered_roms = order_by_sheet(connection, progress_bar, header, gdi_rom, roms).await;
        let mut first_error = None;
        for sheet_extension in GDI_SET_SHEETS {
            // dropped before the next extraction: a disc is large
            let tmp_directory = create_tmp_directory(connection).await?;
            let checked = match self
                .to_tracks(progress_bar, &tmp_directory.path(), sheet_extension)
                .await
            {
                Ok(track_romfiles) => {
                    check_tracks(
                        connection,
                        progress_bar,
                        header,
                        ordered_roms.as_deref().unwrap_or(roms),
                        ordered_roms.is_some(),
                        track_romfiles,
                    )
                    .await
                }
                // damage may lie in sectors the other extraction leaves out
                Err(error) => Err(error),
            };
            match checked {
                Ok(tracks) => return Ok((tmp_directory, tracks)),
                // the first error, the GDI tracks', is the one to report
                Err(error) => first_error = first_error.or(Some(error)),
            }
        }
        Err(first_error.unwrap())
    }

    /// Verifies the CHD of a disk, and returns the disks of `roms` whose SHA-1
    /// it does not have.
    pub async fn check_disk<'a>(
        &self,
        progress_bar: &ProgressBar,
        roms: &[&'a Rom],
    ) -> Result<Vec<&'a Rom>> {
        print_action(progress_bar, &format!("Checking \"{}\"", self.romfile));
        let chd_sha1 = self.verify(progress_bar).await?;
        Ok(roms
            .iter()
            .copied()
            .filter(|rom| compare_hash_and_size(rom, &chd_sha1, 0, &HashAlgorithm::Sha1).is_err())
            .collect())
    }

    /// Lets go of the disks the CHD does not hold, which then read as missing.
    /// Returns their games, which may be other systems'.
    pub async fn unlink_disks(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        roms: &[&Rom],
    ) -> Vec<i64> {
        let mut game_ids = Vec::with_capacity(roms.len());
        for rom in roms {
            print_warning(
                progress_bar,
                &format!(
                    "\"{}\" does not hold \"{}\", which is now missing",
                    self.romfile
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy(),
                    rom.name
                ),
            );
            update_rom_romfile(connection, rom.id, None).await;
            game_ids.push(rom.game_id);
        }
        game_ids
    }

    /// Verifies every hunk against the header's SHA-1s, and returns the overall one.
    pub async fn verify(&self, progress_bar: &ProgressBar) -> Result<String> {
        start_action(progress_bar, Some("Checking chd"));

        let input = self.romfile.path.clone();
        let parent_path = self
            .parent_romfile
            .as_ref()
            .map(|parent| parent.path.clone());
        let chd_result = tokio::task::spawn_blocking(move || match parent_path {
            Some(parent) => Chd::open_with_parent(&input, &parent),
            None => Chd::open(&input),
        })
        .await
        .context("Failed to read CHD");
        let mut chd = match chd_result {
            Ok(Ok(chd)) => chd,
            Ok(Err(err)) => {
                stop_action(progress_bar);
                return Err(err).with_context(|| {
                    format!("Failed to open \"{}\"", self.romfile.path.display())
                });
            }
            Err(err) => {
                stop_action(progress_bar);
                return Err(err);
            }
        };

        let info = chd.info();
        let length = info.logical_size;
        let verified_sha1 = info.sha1;
        let outcome = run_blocking(progress_bar, length, move |progress| {
            chd.verify_with(progress)
        })
        .await
        .with_context(|| format!("Failed to verify \"{}\"", self.romfile.path.display()));
        stop_action(progress_bar);

        match outcome? {
            VerifyOutcome::Ok => {}
            VerifyOutcome::RawMismatch { .. } => bail!("CHD raw SHA1 mismatch"),
            VerifyOutcome::OverallMismatch { .. } => bail!("CHD overall SHA1 mismatch"),
            VerifyOutcome::Uncompressed => bail!("Cannot verify uncompressed CHD"),
            VerifyOutcome::NoChecksum => bail!("CHD has no checksum"),
        }

        verified_sha1
            .map(|sha1| chd_rs::sha1_hex(&sha1))
            .context("CHD has no overall SHA1")
    }
}

pub trait ToChd {
    async fn to_chd<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithms: &[String],
        hunk_size: &Option<usize>,
        parent_romfile: Option<CommonRomfile>,
    ) -> Result<ChdRomfile>;
}

impl ToChd for CueBinRomfile {
    async fn to_chd<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithms: &[String],
        hunk_size: &Option<usize>,
        parent_romfile: Option<CommonRomfile>,
    ) -> Result<ChdRomfile> {
        let chd_type = ChdType::Cd;
        let path = create_chd(
            progress_bar,
            &self.cue_romfile.path,
            destination_directory,
            &chd_type,
            hunk_size,
            compression_algorithms,
            &parent_romfile,
        )
        .await?;
        Ok(ChdRomfile {
            romfile: CommonRomfile::from_path(&path)?,
            parent_romfile,
            chd_type,
            size: 0,
            sha1: String::new(),
            chd_sha1: String::new(),
            parent_sha1: None,
            track_count: self.bin_romfiles.len(),
        })
    }
}

impl ToChd for GdiRomfile {
    async fn to_chd<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithms: &[String],
        hunk_size: &Option<usize>,
        parent_romfile: Option<CommonRomfile>,
    ) -> Result<ChdRomfile> {
        let chd_type = ChdType::Cd;
        let path = create_chd(
            progress_bar,
            &self.gdi_romfile.path,
            destination_directory,
            &chd_type,
            hunk_size,
            compression_algorithms,
            &parent_romfile,
        )
        .await?;
        Ok(ChdRomfile {
            romfile: CommonRomfile::from_path(&path)?,
            parent_romfile,
            chd_type,
            size: 0,
            sha1: String::new(),
            chd_sha1: String::new(),
            parent_sha1: None,
            track_count: self.track_romfiles.len(),
        })
    }
}

impl ToChd for IsoRomfile {
    async fn to_chd<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithms: &[String],
        hunk_size: &Option<usize>,
        parent_romfile: Option<CommonRomfile>,
    ) -> Result<ChdRomfile> {
        let chd_type = ChdType::Dvd;
        let path = create_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            &chd_type,
            hunk_size,
            compression_algorithms,
            &parent_romfile,
        )
        .await?;
        Ok(ChdRomfile {
            romfile: CommonRomfile::from_path(&path)?,
            parent_romfile,
            chd_type,
            size: 0,
            sha1: String::new(),
            chd_sha1: String::new(),
            parent_sha1: None,
            track_count: 1,
        })
    }
}

impl ToChd for RiffRomfile {
    async fn to_chd<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithms: &[String],
        hunk_size: &Option<usize>,
        parent_romfile: Option<CommonRomfile>,
    ) -> Result<ChdRomfile> {
        let chd_type = ChdType::Ld;
        let path = create_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            &chd_type,
            hunk_size,
            compression_algorithms,
            &parent_romfile,
        )
        .await?;
        Ok(ChdRomfile {
            romfile: CommonRomfile::from_path(&path)?,
            parent_romfile,
            chd_type,
            size: 0,
            sha1: String::new(),
            chd_sha1: String::new(),
            parent_sha1: None,
            track_count: 1,
        })
    }
}

impl ToChd for RdskRomfile {
    async fn to_chd<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithms: &[String],
        hunk_size: &Option<usize>,
        parent_romfile: Option<CommonRomfile>,
    ) -> Result<ChdRomfile> {
        let chd_type = ChdType::Hd;
        let path = create_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            &chd_type,
            hunk_size,
            compression_algorithms,
            &parent_romfile,
        )
        .await?;
        Ok(ChdRomfile {
            romfile: CommonRomfile::from_path(&path)?,
            parent_romfile,
            chd_type,
            size: 0,
            sha1: String::new(),
            chd_sha1: String::new(),
            parent_sha1: None,
            track_count: 1,
        })
    }
}

impl ChdRomfile {
    /// The files [`ToCueBin::to_cue_bin`] extracts the tracks to in `directory`,
    /// several being named after their ROMs only afterwards.
    pub fn extracted_track_paths(&self, directory: &Path) -> Vec<PathBuf> {
        let file_name = self.romfile.path.file_name().unwrap();
        let split = self.track_count > 1;
        let bin_path = extracted_path(directory, file_name, BIN_EXTENSION, split);
        if !split {
            return vec![bin_path];
        }
        let bin_name = bin_path.file_name().unwrap().to_str().unwrap();
        (1..=self.track_count)
            .map(|number| directory.join(bin_name.replace("%t", &number.to_string())))
            .collect()
    }

    /// Extracts the CHD's tracks, in the order of the disc, cut as a sheet of
    /// `sheet_extension` cuts them.
    pub async fn to_tracks<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        sheet_extension: &str,
    ) -> Result<Vec<CommonRomfile>> {
        let (_, outputs) = extract_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            BIN_EXTENSION,
            Some(sheet_extension),
            &self.chd_type,
            &self.parent_romfile,
            true,
        )
        .await?;
        // the sheet comes first
        outputs
            .iter()
            .skip(1)
            .map(CommonRomfile::from_path)
            .collect()
    }

    /// Whether the CHD holds a GD-ROM, by the tags MAME gives its tracks: the
    /// older `CHGT`, or `CHGD`.
    pub async fn is_gdrom(&self) -> Result<bool> {
        let path = self.romfile.path.clone();
        tokio::task::spawn_blocking(move || {
            let chd = Chd::open(&path)?;
            Ok::<_, chd_rs::Error>(chd.metadata().iter().any(|entry| {
                [*b"CHGT", *b"CHGD"]
                    .map(u32::from_be_bytes)
                    .contains(&entry.tag)
            }))
        })
        .await
        .context("Failed to read CHD")?
        .with_context(|| format!("Failed to open \"{}\"", self.romfile.path.display()))
    }
}

impl ToCueBin for ChdRomfile {
    async fn to_cue_bin<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        cue_romfile: Option<CommonRomfile>,
        bin_roms: &[&Rom],
        quiet: bool,
    ) -> Result<CueBinRomfile> {
        let split = self.track_count > 1;
        let (_, outputs) = extract_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            BIN_EXTENSION,
            Some(CUE_EXTENSION),
            &self.chd_type,
            &self.parent_romfile,
            split,
        )
        .await?;
        let cue_path = outputs
            .first()
            .context("CHD extraction produced no CUE sheet")?;

        let mut bin_romfiles: Vec<CommonRomfile> = vec![];

        for (i, path) in self
            .extracted_track_paths(destination_directory.as_ref())
            .iter()
            .enumerate()
        {
            let mut bin_romfile = CommonRomfile::from_path(path)?;
            if split && let Some(bin_rom) = bin_roms.get(i) {
                bin_romfile = bin_romfile
                    .rename(
                        progress_bar,
                        &destination_directory.as_ref().join(&bin_rom.name),
                        quiet,
                    )
                    .await?;
            }
            bin_romfiles.push(bin_romfile);
        }

        match cue_romfile {
            Some(cue_romfile) => {
                CommonRomfile::from_path(cue_path)?
                    .delete(progress_bar, true)
                    .await?;
                cue_romfile.as_cue_bin(bin_romfiles)
            }
            None => CommonRomfile::from_path(cue_path)?.as_cue_bin(bin_romfiles),
        }
    }
}

impl ToIso for ChdRomfile {
    async fn to_iso<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<IsoRomfile> {
        let (path, _) = extract_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            ISO_EXTENSION,
            None,
            &self.chd_type,
            &self.parent_romfile,
            false,
        )
        .await?;
        CommonRomfile::from_path(&path)?.as_iso()
    }
}

impl ToRiff for ChdRomfile {
    async fn to_riff<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<RiffRomfile> {
        let (path, _) = extract_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            RIFF_EXTENSION,
            None,
            &self.chd_type,
            &self.parent_romfile,
            false,
        )
        .await?;
        CommonRomfile::from_path(&path)?.as_riff().await
    }
}

impl ToRdsk for ChdRomfile {
    async fn to_rdsk<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<RdskRomfile> {
        let (path, _) = extract_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            RDSK_EXTENSION,
            None,
            &self.chd_type,
            &self.parent_romfile,
            false,
        )
        .await?;
        // Not as_rdsk: the RDSK magic is an Amiga Rigid Disk Block, which most
        // hard disks, arcade ones included, do not start with
        Ok(RdskRomfile {
            romfile: CommonRomfile::from_path(&path)?,
        })
    }
}

pub trait AsChd {
    async fn parse_chd(&self) -> Result<(ChdType, u64, String, String, Option<String>, usize)>;
    async fn as_chd(self) -> Result<ChdRomfile>;
    async fn as_chd_with_parent(self, parent_romfile: ChdRomfile) -> Result<ChdRomfile>;
}

impl AsChd for CommonRomfile {
    async fn parse_chd(&self) -> Result<(ChdType, u64, String, String, Option<String>, usize)> {
        let path = self.path.clone();
        let (info, track_count) = tokio::task::spawn_blocking(move || {
            let chd = Chd::open(&path)?;
            Ok::<_, chd_rs::Error>((chd.info(), chd.track_count()?))
        })
        .await
        .context("Failed to read CHD")?
        .with_context(|| format!("Failed to open \"{}\"", self.path.display()))?;
        let hex = |sha1: Option<[u8; 20]>| sha1.map(|sha1| chd_rs::sha1_hex(&sha1));
        let sha1 = hex(info.sha1).unwrap_or_default();
        let parent_sha1 = hex(info.parent_sha1);
        Ok(match info.chd_type {
            // a CD has no single size or hash, only its tracks do
            chd_rs::ChdType::Cd => (
                ChdType::Cd,
                0,
                String::new(),
                sha1,
                parent_sha1,
                track_count,
            ),
            chd_type => (
                match chd_type {
                    chd_rs::ChdType::Dvd => ChdType::Dvd,
                    chd_rs::ChdType::Ld => ChdType::Ld,
                    _ => ChdType::Hd,
                },
                info.logical_size,
                hex(info.data_sha1).unwrap_or_default(),
                sha1,
                parent_sha1,
                1,
            ),
        })
    }
    async fn as_chd(self) -> Result<ChdRomfile> {
        let mimetype = get_mimetype(&self.path).await?;
        if mimetype.is_none() || mimetype.unwrap().extension() != CHD_EXTENSION {
            bail!("Not a valid chd");
        }
        let (chd_type, size, sha1, chd_sha1, parent_sha1, track_count) = self.parse_chd().await?;

        // Look for parent CHD if parent_sha1 is not null
        let parent_romfile = if let Some(ref parent_sha1_value) = parent_sha1 {
            if let Some(parent_dir) = self.path.parent() {
                if let Ok(entries) = std::fs::read_dir(parent_dir) {
                    let mut parent_romfile = None;
                    for entry in entries.flatten() {
                        let entry_path = entry.path();
                        // Skip directories
                        if entry_path.is_dir() {
                            continue;
                        }
                        // Skip if it's the same file
                        if entry_path == self.path {
                            continue;
                        }
                        // Check if it's a CHD file, which one that can't be read,
                        // such as a dangling symlink, is not
                        let Ok(mimetype) = get_mimetype(&entry_path).await else {
                            continue;
                        };
                        if mimetype.is_none() || mimetype.unwrap().extension() != CHD_EXTENSION {
                            continue;
                        }
                        // Create a CommonRomfile and check its SHA1
                        let candidate_romfile = CommonRomfile {
                            path: entry_path.clone(),
                            system_id: None,
                        };
                        if let Ok((
                            _chd_type,
                            _size,
                            _sha1,
                            candidate_sha1,
                            _parent_sha1,
                            _track_count,
                        )) = candidate_romfile.parse_chd().await
                            && candidate_sha1 == *parent_sha1_value
                        {
                            parent_romfile = Some(candidate_romfile);
                            break;
                        }
                    }
                    parent_romfile
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        Ok(ChdRomfile {
            romfile: self,
            parent_romfile,
            chd_type,
            size,
            sha1,
            chd_sha1,
            parent_sha1,
            track_count,
        })
    }
    async fn as_chd_with_parent(self, parent_romfile: ChdRomfile) -> Result<ChdRomfile> {
        let mimetype = get_mimetype(&self.path).await?;
        if mimetype.is_none() || mimetype.unwrap().extension() != CHD_EXTENSION {
            bail!("Not a valid chd");
        }
        let (chd_type, size, sha1, chd_sha1, parent_sha1, track_count) = self.parse_chd().await?;

        // Verify that the provided parent's SHA1 matches the expected parent_sha1
        if let Some(parent_sha1) = &parent_sha1 {
            let (_chd_type, _size, _sha1, chd_sha1, _parent_sha1, _track_count) =
                parent_romfile.romfile.parse_chd().await?;
            if chd_sha1 != *parent_sha1 {
                bail!(
                    "Parent CHD SHA1 mismatch: expected {}, got {}",
                    parent_sha1,
                    chd_sha1
                );
            }
        }

        Ok(ChdRomfile {
            romfile: self,
            parent_romfile: Some(parent_romfile.romfile),
            chd_type,
            size,
            sha1,
            chd_sha1,
            parent_sha1,
            track_count,
        })
    }
}

async fn create_chd<P: AsRef<Path>, Q: AsRef<Path>>(
    progress_bar: &ProgressBar,
    romfile_path: &P,
    destination_directory: &Q,
    chd_type: &ChdType,
    hunk_size: &Option<usize>,
    compression_algorithms: &[String],
    parent_romfile: &Option<CommonRomfile>,
) -> Result<PathBuf> {
    start_action(progress_bar, Some("Creating chd"));

    let chd_path = destination_directory
        .as_ref()
        .join(romfile_path.as_ref().file_name().unwrap())
        .with_extension(CHD_EXTENSION);

    print_action(
        progress_bar,
        &format!(
            "Creating \"{}\"",
            chd_path.file_name().unwrap().to_string_lossy()
        ),
    );
    if let Some(parent_romfile) = parent_romfile {
        print_info(
            progress_bar,
            &format!(
                "Using parent \"{}\"",
                parent_romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );
    }

    {
        // chdman's defaults: its CD codecs, its LaserDisc one, or those it
        // uses for hard disks
        let names: Vec<&str> = if compression_algorithms.is_empty() {
            match chd_type {
                ChdType::Cd => vec!["cdlz", "cdzl", "cdfl"],
                ChdType::Ld => vec!["avhu"],
                _ => vec!["lzma", "zlib", "huff", "flac"],
            }
        } else {
            compression_algorithms.iter().map(String::as_str).collect()
        };
        let compression = codecs(&names)?;
        let input = romfile_path.as_ref().to_path_buf();
        let output = chd_path.clone();
        let parent_path = parent_romfile.as_ref().map(|parent| parent.path.clone());
        let chd_type = *chd_type;
        let hunk_size = hunk_size.map(|hunk_size| hunk_size as u32);
        let length = match chd_type {
            ChdType::Cd => chd_rs::cd_input_size(&input)?,
            _ => input.metadata()?.len(),
        };
        run_blocking(progress_bar, length, move |progress| {
            let mut parent = parent_path.map(Chd::open).transpose()?;
            if chd_type == ChdType::Ld {
                // one field a hunk unless told otherwise
                return chd_rs::create_ld(
                    &input,
                    &output,
                    hunk_size,
                    compression,
                    parent.as_mut(),
                    progress,
                );
            }
            // without a hunk size, chdman takes the parent's or its default
            let hunk_size = hunk_size
                .or(parent.as_ref().map(|parent| parent.info().hunk_size))
                .unwrap_or(match chd_type {
                    ChdType::Cd => 8 * chd_rs::CD_FRAME_SIZE,
                    _ => 4096,
                });
            match chd_type {
                ChdType::Cd => chd_rs::create_cd(
                    &input,
                    &output,
                    hunk_size,
                    compression,
                    parent.as_mut(),
                    progress,
                ),
                ChdType::Dvd => chd_rs::create_dvd(
                    &input,
                    &output,
                    hunk_size,
                    compression,
                    parent.as_mut(),
                    progress,
                ),
                _ => chd_rs::create_hd(
                    &input,
                    &output,
                    512,
                    hunk_size,
                    compression,
                    parent.as_mut(),
                    None,
                    progress,
                ),
            }
        })
        .await
        .with_context(|| format!("Failed to create \"{}\"", chd_path.display()))?;
    }

    stop_action(progress_bar);

    Ok(chd_path)
}

/// Where the CHD named `file_name` is extracted to in `directory`, `%t` standing
/// for the track number when it is `split` by track.
fn extracted_path(directory: &Path, file_name: &OsStr, extension: &str, split: bool) -> PathBuf {
    directory.join(file_name).with_extension(if split {
        format!("%t.{extension}")
    } else {
        extension.to_owned()
    })
}

/// Extracts a CHD in `destination_directory`, a CD with a sheet of
/// `sheet_extension`, which picks the layout of its tracks. Returns the path given
/// to chd-rs, whose name those of split tracks are made from, and the files of a
/// CD, the sheet first.
#[allow(clippy::too_many_arguments)]
async fn extract_chd<P: AsRef<Path>, Q: AsRef<Path>>(
    progress_bar: &ProgressBar,
    path: &P,
    destination_directory: &Q,
    extension: &str,
    sheet_extension: Option<&str>,
    chd_type: &ChdType,
    parent_romfile: &Option<CommonRomfile>,
    split: bool,
) -> Result<(PathBuf, Vec<PathBuf>)> {
    start_action(progress_bar, Some("Extracting chd"));

    let bin_path = extracted_path(
        destination_directory.as_ref(),
        path.as_ref().file_name().unwrap(),
        extension,
        split,
    );

    print_action(
        progress_bar,
        &format!(
            "Extracting \"{}\"",
            path.as_ref().file_name().unwrap().to_string_lossy()
        ),
    );
    if let Some(parent_romfile) = parent_romfile {
        print_info(
            progress_bar,
            &format!(
                "Using parent \"{}\"",
                parent_romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );
    }

    // the sheet is hidden: a caller keeping the original sheet deletes it.
    // the name is built from the raw bytes: a lossy stand-in would hide
    // a file under a different name than the one being cleaned up
    let sheet_path = sheet_extension.map(|sheet_extension| {
        let mut hidden = OsString::from(".");
        hidden.push(path.as_ref().file_name().unwrap());
        destination_directory
            .as_ref()
            .join(hidden)
            .with_extension(sheet_extension)
    });

    let outputs = {
        let input = path.as_ref().to_path_buf();
        let parent_path = parent_romfile.as_ref().map(|parent| parent.path.clone());
        let chd = tokio::task::spawn_blocking(move || match parent_path {
            Some(parent) => Chd::open_with_parent(&input, &parent),
            None => Chd::open(&input),
        })
        .await
        .context("Failed to read CHD")?
        .with_context(|| format!("Failed to open \"{}\"", path.as_ref().display()))?;
        let length = chd.info().logical_size;
        let (bin, sheet) = (bin_path.clone(), sheet_path);
        let chd_type = *chd_type;
        run_blocking(progress_bar, length, move |progress| {
            let mut chd = chd;
            match sheet {
                Some(sheet) => chd_rs::extract_cd(&mut chd, &sheet, Some(&bin), split, progress),
                None if chd_type == ChdType::Ld => {
                    chd_rs::extract_ld(&mut chd, &bin, progress).map(|()| Vec::new())
                }
                None => chd.extract(&bin, progress).map(|()| Vec::new()),
            }
        })
        .await
        .with_context(|| format!("Failed to extract \"{}\"", path.as_ref().display()))?
    };

    stop_action(progress_bar);

    Ok((bin_path, outputs))
}

/// The codec names, laid out in the four compression slots of a header:
/// `none` alone leaves them all empty, like chdman.
fn codecs(names: &[&str]) -> Result<[u32; 4]> {
    let mut slots = [0u32; 4];
    if names == ["none"] {
        return Ok(slots);
    }
    if names.len() > 4 {
        bail!("At most four CHD compression algorithms can be used");
    }
    for (slot, name) in slots.iter_mut().zip(names) {
        let tag: [u8; 4] = name
            .as_bytes()
            .try_into()
            .with_context(|| format!("Invalid CHD compression algorithm \"{name}\""))?;
        *slot = u32::from_be_bytes(tag);
    }
    Ok(slots)
}

pub async fn get_version() -> Result<String> {
    Ok(String::from("built-in"))
}

#[cfg(test)]
mod tests;
