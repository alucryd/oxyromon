use super::common::*;
use super::config::*;
use super::database::{find_romfile_by_id, find_roms_by_game_id_no_parents, update_rom_romfile};
use super::gdi::{AsGdi, GdiRomfile, is_gdi_name, order_gdi_track_roms, parse_gdi_tracks};
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::util::*;
use anyhow::{Context, Result, bail};
use chd_rs::{Chd, VerifyOutcome};
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use strum::{Display, EnumString, IntoEnumIterator, VariantNames};

pub const CHD_HUNK_SIZE_RANGE: [usize; 2] = [16, 1048576];
const MTAG_GDROM_OLD: u32 = u32::from_be_bytes(*b"CHGT");
const MTAG_GDROM_TRACK: u32 = u32::from_be_bytes(*b"CHGD");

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
    pub is_gdrom: bool,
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
                let gdi_rom = if let Some(first) = roms.first() {
                    find_roms_by_game_id_no_parents(connection, first.game_id)
                        .await
                        .into_iter()
                        .find(|rom| is_gdi_name(&rom.name))
                } else {
                    None
                };

                if let Some(gdi_rom) = gdi_rom {
                    // none when nothing on disk tells the order of the tracks
                    let ordered_roms = if let Some(romfile_id) = gdi_rom.romfile_id {
                        let gdi_romfile = find_romfile_by_id(connection, romfile_id)
                            .await
                            .as_common(connection)
                            .await?;
                        let is_gdi_file = gdi_romfile
                            .path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .is_some_and(is_gdi_name);
                        if is_gdi_file {
                            // a sheet that no longer parses or lists other tracks fails its
                            // own check, and is not to fail the CHD with it
                            order_gdi_track_roms(roms, &gdi_romfile.path).ok()
                        } else {
                            // converting from an archive, the sheet's romfile is still the
                            // archive, as the tracks' is, and they are given in its order
                            let is_archived_alone = roms
                                .iter()
                                .any(|rom| rom.romfile_id.is_some_and(|id| id != romfile_id));
                            (!is_archived_alone).then(|| roms.to_vec())
                        }
                    } else {
                        None
                    };
                    let gdi_romfile = self
                        .to_gdi(
                            progress_bar,
                            &tmp_directory.path(),
                            None,
                            ordered_roms.as_deref().unwrap_or_default(),
                            true,
                        )
                        .await?;
                    if let Some(ordered_roms) = ordered_roms {
                        for (rom, track_romfile) in
                            ordered_roms.iter().zip(gdi_romfile.track_romfiles)
                        {
                            track_romfile
                                .check(connection, progress_bar, header, &[rom])
                                .await?;
                        }
                    } else {
                        check_unordered_tracks(
                            connection,
                            progress_bar,
                            header,
                            roms,
                            &gdi_romfile.track_romfiles,
                        )
                        .await?;
                    }
                } else {
                    let cue_bin_romfile = self
                        .to_cue_bin(progress_bar, &tmp_directory.path(), None, roms, true)
                        .await?;
                    if cue_bin_romfile.bin_romfiles.len() != roms.len() {
                        bail!(
                            "CHD track count mismatch: expected {}, got {}",
                            roms.len(),
                            cue_bin_romfile.bin_romfiles.len()
                        );
                    }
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

/// Checks that `track_romfiles` are `roms`, each of them once, in any order:
/// only its sheet tells the order of a GDI set's tracks, not their names.
async fn check_unordered_tracks(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    header: &Option<Header>,
    roms: &[&Rom],
    track_romfiles: &[CommonRomfile],
) -> Result<()> {
    if track_romfiles.len() != roms.len() {
        bail!(
            "CHD track count mismatch: expected {}, got {}",
            roms.len(),
            track_romfiles.len()
        );
    }
    let mut unmatched = roms.to_vec();
    for track_romfile in track_romfiles {
        print_action(progress_bar, &format!("Checking \"{track_romfile}\""));
        let mut matched = None;
        // hashed once per algorithm, not once per ROM
        for hash_algorithm in HashAlgorithm::iter() {
            let is_checked_with = |rom: &Rom| {
                get_hash_algorithm(rom).is_ok_and(|algorithm| algorithm == hash_algorithm)
            };
            if !unmatched.iter().any(|rom| is_checked_with(rom)) {
                continue;
            }
            let (hash, size) = match header {
                Some(header) => {
                    track_romfile
                        .get_headered_hash_and_size(
                            connection,
                            progress_bar,
                            header,
                            1,
                            1,
                            &hash_algorithm,
                        )
                        .await?
                }
                None => {
                    track_romfile
                        .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
                        .await?
                }
            };
            matched = unmatched.iter().position(|rom| {
                is_checked_with(rom)
                    && compare_hash_and_size(rom, &hash, size, &hash_algorithm).is_ok()
            });
            if matched.is_some() {
                break;
            }
        }
        let index = matched
            .with_context(|| format!("CHD track \"{track_romfile}\" is none of the ROMs left"))?;
        unmatched.remove(index);
    }
    Ok(())
}

impl ChdRomfile {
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
            None,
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
            is_gdrom: false,
        })
    }
}

impl GdiRomfile {
    /// Fails unless the sheet is one chd-rs reads, and lists the set's own
    /// tracks, each beside it: chd-rs opens them there by the names listed, and
    /// takes a last track it does not find for an empty one.
    fn check_tracks(&self) -> Result<()> {
        let gdi_path = &self.gdi_romfile.path;
        let content = std::fs::read_to_string(gdi_path)
            .with_context(|| format!("Failed to read GDI \"{}\"", gdi_path.display()))?;
        let track_names = parse_gdi_tracks(&content)
            .with_context(|| format!("Failed to parse GDI \"{}\"", gdi_path.display()))?;
        if track_names.len() != self.track_romfiles.len() {
            bail!(
                "GDI \"{}\" lists {} tracks, not {}",
                gdi_path.display(),
                track_names.len(),
                self.track_romfiles.len()
            );
        }
        for (track_name, track_romfile) in track_names.iter().zip(&self.track_romfiles) {
            let listed_path = gdi_path.with_file_name(track_name);
            let listed = listed_path
                .canonicalize()
                .with_context(|| format!("GDI track \"{}\" not found", listed_path.display()))?;
            let track_path = track_romfile.path.canonicalize().with_context(|| {
                format!("GDI track \"{}\" not found", track_romfile.path.display())
            })?;
            if listed != track_path {
                bail!(
                    "GDI \"{}\" is not beside its track \"{}\"",
                    gdi_path.display(),
                    track_romfile.path.display()
                );
            }
        }
        Ok(())
    }

    pub async fn to_chd_named<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        output_stem: &str,
        compression_algorithms: &[String],
        hunk_size: &Option<usize>,
        parent_romfile: Option<CommonRomfile>,
    ) -> Result<ChdRomfile> {
        self.check_tracks()?;
        let chd_type = ChdType::Cd;
        let path = create_chd(
            progress_bar,
            &self.gdi_romfile.path,
            destination_directory,
            Some(output_stem),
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
            is_gdrom: true,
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
            None,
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
            is_gdrom: false,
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
            None,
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
            is_gdrom: false,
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
            None,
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
            is_gdrom: false,
        })
    }
}

impl ChdRomfile {
    /// Extracts the CHD's tracks as those of a GDI set, named after
    /// `track_roms` unless it is empty. A failure leaves none of them behind.
    pub async fn to_gdi<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        gdi_romfile: Option<CommonRomfile>,
        track_roms: &[&Rom],
        quiet: bool,
    ) -> Result<GdiRomfile> {
        let (_, mut outputs) = extract_chd(
            progress_bar,
            &self.romfile.path,
            destination_directory,
            BIN_EXTENSION,
            Some(GDI_EXTENSION),
            &self.chd_type,
            &self.parent_romfile,
            true,
        )
        .await?;

        let gdi_set: Result<GdiRomfile> = async {
            let (sheet_path, track_paths) = outputs
                .split_first_mut()
                .context("CHD extraction produced no GDI sheet")?;
            if !track_roms.is_empty() && track_roms.len() != track_paths.len() {
                bail!(
                    "CHD track count mismatch: expected {}, got {}",
                    track_roms.len(),
                    track_paths.len()
                );
            }
            for (track_path, track_rom) in track_paths.iter_mut().zip(track_roms) {
                let named_path = destination_directory.as_ref().join(&track_rom.name);
                rename_file(progress_bar, track_path, &named_path, quiet).await?;
                *track_path = named_path;
            }
            let track_romfiles = track_paths
                .iter()
                .map(CommonRomfile::from_path)
                .collect::<Result<Vec<CommonRomfile>>>()?;

            let sheet_romfile = CommonRomfile::from_path(sheet_path)?;
            match gdi_romfile {
                Some(gdi_romfile) => {
                    sheet_romfile.delete(progress_bar, true).await?;
                    gdi_romfile.as_gdi(track_romfiles)
                }
                None => sheet_romfile.as_gdi(track_romfiles),
            }
        }
        .await;
        if gdi_set.is_err() {
            for output in &outputs {
                remove_file(progress_bar, output, true).await.ok();
            }
        }
        gdi_set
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
        let (bin_path, outputs) = extract_chd(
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

        if split {
            for i in 0..self.track_count {
                let mut bin_romfile = CommonRomfile::from_path(
                    &destination_directory.as_ref().join(
                        bin_path
                            .file_name()
                            .unwrap()
                            .to_str()
                            .unwrap()
                            .to_owned()
                            .replace("%t", &(i + 1).to_string()),
                    ),
                )?;
                if let Some(bin_rom) = bin_roms.get(i) {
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
        } else {
            bin_romfiles.push(CommonRomfile::from_path(&bin_path)?);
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
    async fn parse_chd(
        &self,
    ) -> Result<(ChdType, u64, String, String, Option<String>, usize, bool)>;
    async fn as_chd(self) -> Result<ChdRomfile>;
    async fn as_chd_with_parent(self, parent_romfile: ChdRomfile) -> Result<ChdRomfile>;
}

impl AsChd for CommonRomfile {
    async fn parse_chd(
        &self,
    ) -> Result<(ChdType, u64, String, String, Option<String>, usize, bool)> {
        let path = self.path.clone();
        let (info, track_count, is_gdrom) = tokio::task::spawn_blocking(move || {
            let chd = Chd::open(&path)?;
            let is_gdrom = chd
                .metadata()
                .iter()
                .any(|entry| matches!(entry.tag, MTAG_GDROM_OLD | MTAG_GDROM_TRACK));
            Ok::<_, chd_rs::Error>((chd.info(), chd.track_count()?, is_gdrom))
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
                is_gdrom,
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
                false,
            ),
        })
    }
    async fn as_chd(self) -> Result<ChdRomfile> {
        let mimetype = get_mimetype(&self.path).await?;
        if mimetype.is_none() || mimetype.unwrap().extension() != CHD_EXTENSION {
            bail!("Not a valid chd");
        }
        let (chd_type, size, sha1, chd_sha1, parent_sha1, track_count, is_gdrom) =
            self.parse_chd().await?;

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
                            _is_gdrom,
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
            is_gdrom,
        })
    }
    async fn as_chd_with_parent(self, parent_romfile: ChdRomfile) -> Result<ChdRomfile> {
        let mimetype = get_mimetype(&self.path).await?;
        if mimetype.is_none() || mimetype.unwrap().extension() != CHD_EXTENSION {
            bail!("Not a valid chd");
        }
        let (chd_type, size, sha1, chd_sha1, parent_sha1, track_count, is_gdrom) =
            self.parse_chd().await?;

        // Verify that the provided parent's SHA1 matches the expected parent_sha1
        if let Some(parent_sha1) = &parent_sha1 {
            let (_chd_type, _size, _sha1, chd_sha1, _parent_sha1, _track_count, _is_gdrom) =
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
            is_gdrom,
        })
    }
}

#[allow(clippy::too_many_arguments)]
async fn create_chd<P: AsRef<Path>, Q: AsRef<Path>>(
    progress_bar: &ProgressBar,
    romfile_path: &P,
    destination_directory: &Q,
    output_stem: Option<&str>,
    chd_type: &ChdType,
    hunk_size: &Option<usize>,
    compression_algorithms: &[String],
    parent_romfile: &Option<CommonRomfile>,
) -> Result<PathBuf> {
    start_action(progress_bar, Some("Creating chd"));

    let chd_path = match output_stem {
        Some(stem) => destination_directory
            .as_ref()
            .join(format!("{stem}.{CHD_EXTENSION}")),
        None => destination_directory
            .as_ref()
            .join(
                romfile_path
                    .as_ref()
                    .file_name()
                    .context("Input path has no file name")?,
            )
            .with_extension(CHD_EXTENSION),
    };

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

    let file_name = path
        .as_ref()
        .file_name()
        .context("CHD path has no file name")?;

    let bin_path = destination_directory
        .as_ref()
        .join(file_name)
        .with_extension(if split {
            format!("%t.{}", extension)
        } else {
            extension.to_owned()
        });

    print_action(
        progress_bar,
        &format!("Extracting \"{}\"", file_name.to_string_lossy()),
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
    let sheet_path = sheet_extension.map(|sheet_ext| {
        let mut hidden = OsString::from(".");
        hidden.push(file_name);
        destination_directory
            .as_ref()
            .join(hidden)
            .with_extension(sheet_ext)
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
        let (bin, sheet) = (bin_path.clone(), sheet_path.clone());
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
