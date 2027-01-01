use super::common::*;
use super::config::*;
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::util::*;
use anyhow::{Context, Result, bail};
use digest::Digest;
use indicatif::ProgressBar;
use md5::Md5;
use sevenz_rust2::encoder_options::{Lzma2Options, ZstandardOptions};
use sevenz_rust2::{
    Archive, ArchiveEntry, ArchiveWriter, BlockDecoder, EncoderConfiguration, EncoderMethod,
    Password, SourceReader,
};
use sha1::Sha1;
use sqlx::SqliteConnection;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::iter::zip;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use strum::{Display, EnumString, VariantNames};
use tokio::task::spawn_blocking;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const SEVENZIP_COMPRESSION_LEVEL_RANGE: [usize; 2] = [1, 9];
pub const ZIP_COMPRESSION_LEVEL_RANGE: [usize; 2] = [1, 9];
pub const ZSTD_COMPRESSION_LEVEL_RANGE: [usize; 2] = [1, 22];

/// Levels used when unset; 19 for Zstandard is what RomVault writes.
const DEFAULT_COMPRESSION_LEVEL: usize = 9;
const DEFAULT_ZSTD_COMPRESSION_LEVEL: usize = 19;

#[derive(Clone, Copy, Display, EnumString, PartialEq, Eq, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum SevenzipCompressionAlgorithm {
    Lzma2,
    Zstd,
}

#[derive(Clone, Copy, Display, EnumString, PartialEq, Eq, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum ZipCompressionAlgorithm {
    Deflate,
    Zstd,
}

/// An algorithm and its level, on that algorithm's own scale.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ArchiveCompression {
    Deflate(usize),
    Lzma2(usize),
    Zstd(usize),
    /// Whatever the crate picks for itself.
    Default,
}

/// Read the configured algorithm and level; Zstandard's 1-22 level has its own key.
pub async fn get_archive_compression(
    connection: &mut SqliteConnection,
    archive_type: &ArchiveType,
    system_id: Option<i64>,
) -> ArchiveCompression {
    let (algorithm_key, zstd_level_key, level_key) = match archive_type {
        ArchiveType::Sevenzip => (
            "SEVENZIP_COMPRESSION_ALGORITHM",
            "SEVENZIP_ZSTD_COMPRESSION_LEVEL",
            "SEVENZIP_COMPRESSION_LEVEL",
        ),
        ArchiveType::Zip => (
            "ZIP_COMPRESSION_ALGORITHM",
            "ZIP_ZSTD_COMPRESSION_LEVEL",
            "ZIP_COMPRESSION_LEVEL",
        ),
    };
    let algorithm = get_string(connection, algorithm_key, system_id).await;
    match algorithm.as_deref() {
        Some("zstd") => ArchiveCompression::Zstd(
            get_integer(connection, zstd_level_key, system_id)
                .await
                .unwrap_or(DEFAULT_ZSTD_COMPRESSION_LEVEL),
        ),
        Some("lzma2") => ArchiveCompression::Lzma2(
            get_integer(connection, level_key, system_id)
                .await
                .unwrap_or(DEFAULT_COMPRESSION_LEVEL),
        ),
        Some("deflate") => ArchiveCompression::Deflate(
            get_integer(connection, level_key, system_id)
                .await
                .unwrap_or(DEFAULT_COMPRESSION_LEVEL),
        ),
        _ => ArchiveCompression::Default,
    }
}

#[derive(Clone, Copy, Display, EnumString, PartialEq, Eq)]
#[strum(serialize_all = "lowercase")]
pub enum ArchiveType {
    #[strum(serialize = "7z")]
    Sevenzip,
    Zip,
}

pub struct ArchiveRomfile {
    pub romfile: CommonRomfile,
    pub path: String,
    pub archive_type: ArchiveType,
    pub size: u64,
    pub crc: String,
}

impl GetRomfile for ArchiveRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

pub trait ArchiveFile {
    async fn rename_file(
        &self,
        progress_bar: &ProgressBar,
        new_path: &str,
    ) -> Result<ArchiveRomfile>;
    async fn delete_file(&self, progress_bar: &ProgressBar) -> Result<()>;
}

impl ArchiveFile for ArchiveRomfile {
    async fn rename_file(
        &self,
        progress_bar: &ProgressBar,
        new_path: &str,
    ) -> Result<ArchiveRomfile> {
        print_action(
            progress_bar,
            &format!("Renaming \"{}\" to \"{}\"", self.path, new_path),
        );

        rename(&self.romfile.path, &self.path, new_path, progress_bar).await?;

        Ok(ArchiveRomfile {
            romfile: self.romfile.clone(),
            path: new_path.to_string(),
            archive_type: self.archive_type,
            size: self.size,
            crc: self.crc.clone(),
        })
    }

    async fn delete_file(&self, progress_bar: &ProgressBar) -> Result<()> {
        print_action(progress_bar, &format!("Deleting \"{}\"", self.path));

        delete(&self.romfile.path, &self.path, progress_bar).await?;

        if self
            .romfile
            .as_archive(progress_bar, None)
            .await?
            .is_empty()
        {
            self.romfile.delete(progress_bar, false).await?;
        }

        Ok(())
    }
}

/// Takes `files`, all of one archive, out of it in one rewrite, as each one encodes a
/// solid block anew. The archive goes with its last entry.
pub async fn delete_files(files: &[ArchiveRomfile], progress_bar: &ProgressBar) -> Result<()> {
    let Some(first) = files.first() else {
        return Ok(());
    };
    for file in files {
        print_action(progress_bar, &format!("Deleting \"{}\"", file.path));
    }
    let names: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    rewrite(
        &first.romfile.path,
        move |entry| (!names.iter().any(|name| name == entry)).then(|| entry.to_string()),
        progress_bar,
    )
    .await
}

impl Size for ArchiveRomfile {
    async fn get_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
    ) -> Result<u64> {
        if self.size > 0 {
            Ok(self.size)
        } else {
            let tmp_directory = create_tmp_directory(connection).await?;
            let size = self
                .to_common(progress_bar, &tmp_directory)
                .await?
                .get_size(connection, progress_bar)
                .await?;
            Ok(size)
        }
    }
}

impl ArchiveRomfile {
    async fn hash_zip_entry(
        &self,
        progress_bar: &ProgressBar,
        action: &str,
    ) -> Result<ZipEntryHash> {
        let result = hash_zip_entries(
            progress_bar,
            Some(action),
            &self.romfile.path,
            Some(&[self.path.as_str()]),
        )
        .await;
        result?.into_iter().next().with_context(|| {
            format!(
                "Failed to find \"{}\" in \"{}\"",
                self.path,
                self.romfile.path.display()
            )
        })
    }
}

impl HashAndSize for ArchiveRomfile {
    async fn get_hash_and_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        if hash_algorithm == &HashAlgorithm::Crc && !self.crc.is_empty() && self.size > 0 {
            Ok((self.crc.clone(), self.size))
        } else if self.archive_type == ArchiveType::Zip {
            let entry = self
                .hash_zip_entry(
                    progress_bar,
                    &format!("Computing {} ({}/{})", hash_algorithm, position, total),
                )
                .await?;
            let hash = match hash_algorithm {
                HashAlgorithm::Crc => entry.crc,
                HashAlgorithm::Md5 => entry.md5,
                HashAlgorithm::Sha1 => entry.sha1,
            };
            Ok((hash, entry.size))
        } else {
            let tmp_directory = create_tmp_directory(connection).await?;
            let (hash, size) = self
                .to_common(progress_bar, &tmp_directory)
                .await?
                .get_hash_and_size(connection, progress_bar, position, total, hash_algorithm)
                .await?;
            Ok((hash, size))
        }
    }
}

impl Check for ArchiveRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        print_action(
            progress_bar,
            &format!("Checking \"{}\" ({})", self.romfile, self.path),
        );
        if self.archive_type == ArchiveType::Zip && header.is_none() {
            let rom = roms.first().context("No ROM to check")?;
            get_hash_algorithm(rom)?;
            let entry = self
                .hash_zip_entry(progress_bar, "Checking archive")
                .await?;
            if rom.crc.is_some() {
                compare_hash_and_size(rom, &entry.crc, entry.size, &HashAlgorithm::Crc)?;
            }
            if rom.md5.is_some() {
                compare_hash_and_size(rom, &entry.md5, entry.size, &HashAlgorithm::Md5)?;
            }
            if rom.sha1.is_some() {
                compare_hash_and_size(rom, &entry.sha1, entry.size, &HashAlgorithm::Sha1)?;
            }
            return Ok(());
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let common_romfile = self.to_common(progress_bar, &tmp_directory).await?;
        common_romfile
            .check(connection, progress_bar, header, roms)
            .await?;
        Ok(())
    }
}

impl ToCommon for ArchiveRomfile {
    async fn to_common<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        directory: &P,
    ) -> Result<CommonRomfile> {
        print_action(progress_bar, &format!("Extracting \"{}\"", self.path));

        extract(
            &self.romfile.path,
            &self.path,
            directory.as_ref(),
            progress_bar,
        )
        .await?;

        CommonRomfile::from_path(&directory.as_ref().join(&self.path))
    }
}

#[allow(clippy::too_many_arguments)]
pub trait ToArchive {
    async fn to_archive<P: AsRef<Path>, Q: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        working_directory: &P,
        destination_directory: &Q,
        archive_name: &str,
        archive_type: &ArchiveType,
        compression: &ArchiveCompression,
        solid: bool,
    ) -> Result<ArchiveRomfile>;
}

impl ToArchive for CommonRomfile {
    async fn to_archive<P: AsRef<Path>, Q: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        working_directory: &P,
        destination_directory: &Q,
        archive_name: &str,
        archive_type: &ArchiveType,
        compression: &ArchiveCompression,
        solid: bool,
    ) -> Result<ArchiveRomfile> {
        print_action(progress_bar, &format!("Compressing \"{}\"", self));

        let archive_path = destination_directory.as_ref().join(format!(
            "{}.{}",
            archive_name,
            match archive_type {
                ArchiveType::Sevenzip => SEVENZIP_EXTENSION,
                ArchiveType::Zip => ZIP_EXTENSION,
            }
        ));
        let path = self
            .path
            .strip_prefix(working_directory.as_ref())
            .with_context(|| {
                format!(
                    "\"{}\" is not in \"{}\"",
                    self.path.display(),
                    working_directory.as_ref().display()
                )
            })?;
        let entry_name = path
            .to_str()
            .with_context(|| format!("\"{}\" is not valid UTF-8", path.display()))?
            .to_string();

        create(
            &archive_path,
            working_directory.as_ref(),
            path,
            archive_type,
            compression,
            solid,
            progress_bar,
        )
        .await?;

        Ok(ArchiveRomfile {
            romfile: CommonRomfile::from_path(&archive_path)?,
            path: entry_name,
            archive_type: *archive_type,
            size: 0,
            crc: String::new(),
        })
    }
}

impl ToArchive for ArchiveRomfile {
    async fn to_archive<P: AsRef<Path>, Q: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        source_directory: &P,
        destination_directory: &Q,
        archive_name: &str,
        archive_type: &ArchiveType,
        compression: &ArchiveCompression,
        solid: bool,
    ) -> Result<ArchiveRomfile> {
        let original_romfile = self.to_common(progress_bar, source_directory).await?;
        let archive_romfile = original_romfile
            .to_archive(
                progress_bar,
                source_directory,
                destination_directory,
                archive_name,
                archive_type,
                compression,
                solid,
            )
            .await?;
        original_romfile.delete(progress_bar, true).await?;
        Ok(archive_romfile)
    }
}

pub trait AsArchive {
    async fn parse_archive(
        &self,
        progress_bar: &ProgressBar,
        rom: Option<&Rom>,
    ) -> Result<Vec<(String, u64, String)>>;
    async fn as_archive(
        &self,
        progress_bar: &ProgressBar,
        rom: Option<&Rom>,
    ) -> Result<Vec<ArchiveRomfile>>;
}

impl AsArchive for CommonRomfile {
    async fn parse_archive(
        &self,
        progress_bar: &ProgressBar,
        rom: Option<&Rom>,
    ) -> Result<Vec<(String, u64, String)>> {
        start_action(progress_bar, Some("Parsing archive"));

        let entries = parse(&self.path).await?;
        let entries = match rom {
            Some(rom) => rom_entries(&entries, rom),
            None => entries,
        };

        stop_action(progress_bar);

        Ok(entries)
    }
    async fn as_archive(
        &self,
        progress_bar: &ProgressBar,
        rom: Option<&Rom>,
    ) -> Result<Vec<ArchiveRomfile>> {
        start_action(progress_bar, Some("Parsing archive"));

        let paths_sizes_crcs = self.parse_archive(progress_bar, rom).await?;

        let extension = self
            .path
            .extension()
            .unwrap()
            .to_str()
            .unwrap()
            .to_lowercase();
        let archive_type = ArchiveType::from_str(&extension).context("Not a valid archive")?;
        let archived_romfiles: Vec<ArchiveRomfile> = paths_sizes_crcs
            .into_iter()
            .map(|(path, size, crc)| ArchiveRomfile {
                romfile: self.clone(),
                path: path.to_string(),
                archive_type,
                size,
                crc,
            })
            .collect();

        stop_action(progress_bar);

        Ok(archived_romfiles)
    }
}

pub async fn copy_files_between_archives<P: AsRef<Path>, Q: AsRef<Path>>(
    progress_bar: &ProgressBar,
    source_archive_path: &P,
    destination_archive_path: &Q,
    source_names: &[&str],
    destination_names: &[&str],
) -> Result<()> {
    let source_path = source_archive_path.as_ref().to_path_buf();
    let destination_path = destination_archive_path.as_ref().to_path_buf();
    let source_names: Vec<String> = source_names.iter().map(|name| name.to_string()).collect();
    let destination_names: Vec<String> = destination_names
        .iter()
        .map(|name| name.to_string())
        .collect();
    let bar = progress_bar.clone();
    spawn_blocking(move || {
        let mut source_archive = open_zip(&source_path)?;
        let mut destination_archive = if destination_path.is_file() {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&destination_path)
                .with_context(|| format!("Failed to open \"{}\"", destination_path.display()))?;
            ZipWriter::new_append(file)
                .with_context(|| format!("Failed to open \"{}\"", destination_path.display()))?
        } else {
            let file = File::create(&destination_path)
                .with_context(|| format!("Failed to create \"{}\"", destination_path.display()))?;
            ZipWriter::new(file)
        };

        // the sizes come from the source's directory: the bytes of the
        // entries the copy moves
        let mut sizes = Vec::with_capacity(source_names.len());
        for name in &source_names {
            sizes.push(
                source_archive
                    .by_name(name)
                    .with_context(|| {
                        format!(
                            "Failed to find \"{}\" in \"{}\"",
                            name,
                            source_path.display()
                        )
                    })?
                    .size(),
            );
        }
        bytes_bar(&bar, sizes.iter().sum(), "Copying files between archives");

        for ((source_name, destination_name), size) in
            zip(zip(&source_names, &destination_names), &sizes)
        {
            let entry = source_archive.by_name(source_name).with_context(|| {
                format!(
                    "Failed to find \"{}\" in \"{}\"",
                    source_name,
                    source_path.display()
                )
            })?;
            let copied = if source_name == destination_name {
                print_action(&bar, &format!("Copying \"{}\"", source_name));
                destination_archive.raw_copy_file(entry)
            } else {
                print_action(
                    &bar,
                    &format!("Copying \"{}\" to \"{}\"", source_name, destination_name),
                );
                destination_archive.raw_copy_file_rename(entry, destination_name)
            };
            copied.with_context(|| format!("Failed to copy \"{}\"", source_name))?;
            bar.inc(*size);
        }

        // the central directory is only written here; dropping the writer would
        // swallow a failure to write it and leave a corrupt archive behind
        destination_archive
            .finish()
            .with_context(|| format!("Failed to write \"{}\"", destination_path.display()))?;

        Ok(())
    })
    .await
    .context("Archive task failed")?
}

/// Reported by `info`.
pub async fn get_version() -> Result<String> {
    Ok(String::from("built-in"))
}

pub(crate) fn type_of(path: &Path) -> Result<ArchiveType> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    ArchiveType::from_str(&extension).context("Not a valid archive")
}

/// Whether an archive entry holds a ROM of this name: either under the name
/// itself or, as merged arcade sets file a clone's ROM whose name its parent
/// already uses, under `<clone>/<name>`. Every archive lookup goes through this,
/// so in any archive `<folder>/<name>` is a candidate for a ROM named `<name>`;
/// `rom_entries` and `resolve_rom_entry` tell same-name candidates apart by
/// size, CRC32, MD5/SHA1, and game folder.
pub fn entry_matches(entry: &str, name: &str) -> bool {
    is_safe_relative_name(entry)
        && (entry == name
            || entry
                .strip_suffix(name)
                .is_some_and(|prefix| prefix.ends_with('/')))
}

/// Whether the DAT gives `rom` this CRC.
pub fn crc_matches(rom: &Rom, crc: &str) -> bool {
    rom.crc
        .as_ref()
        .is_some_and(|rom_crc| rom_crc.eq_ignore_ascii_case(crc))
}

/// Whether `rom` matches a decompressed payload's size and every hash field
/// present on `rom` (CRC32, MD5, SHA1, case-insensitive).
pub fn rom_matches_hashes(
    rom: &Rom,
    size: u64,
    crc: &str,
    md5: Option<&str>,
    sha1: Option<&str>,
) -> bool {
    if rom.size < 0 || size != rom.size as u64 {
        return false;
    }
    if let Some(expected) = rom.crc.as_deref()
        && !expected.eq_ignore_ascii_case(crc)
    {
        return false;
    }
    if let Some(expected) = rom.md5.as_deref()
        && !md5.is_some_and(|actual| expected.eq_ignore_ascii_case(actual))
    {
        return false;
    }
    if let Some(expected) = rom.sha1.as_deref()
        && !sha1.is_some_and(|actual| expected.eq_ignore_ascii_case(actual))
    {
        return false;
    }
    true
}

/// Decompressed size and hashes of a single ZIP member computed in one
/// streaming pass without extracting to disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntryHash {
    pub path: String,
    pub size: u64,
    pub crc: String,
    pub md5: String,
    pub sha1: String,
}

/// Stream-decompress non-directory members of a ZIP archive once in memory and
/// compute their exact decompressed size, CRC32, MD5, and SHA1 without writing
/// any temporary files. Results are returned in archive entry order. When
/// `names` is `Some`, only the named members are decompressed and hashed;
/// absent names and directory entries are omitted.
///
/// The bar counts the decompressed bytes, sized from the directory before
/// anything is read, and shows `message` while it runs.
pub async fn hash_zip_entries<P: AsRef<Path>>(
    progress_bar: &ProgressBar,
    message: Option<&str>,
    path: P,
    names: Option<&[&str]>,
) -> Result<Vec<ZipEntryHash>> {
    let path = path.as_ref().to_path_buf();
    let names: Option<Vec<String>> =
        names.map(|list| list.iter().map(|s| (*s).to_string()).collect());
    let message = message.map(str::to_string);
    let bar = progress_bar.clone();
    spawn_blocking(move || {
        let mut archive = open_zip(&path)?;
        let indices: Vec<usize> = match names.as_ref() {
            Some(list) => {
                let mut found: Vec<usize> = list
                    .iter()
                    .filter_map(|name| archive.index_for_name(name))
                    .collect();
                found.sort_unstable();
                found.dedup();
                found
            }
            None => (0..archive.len()).collect(),
        };
        // what the directory says each entry will decompress to, so the
        // bar knows its length before the first byte is read
        let mut work = Vec::with_capacity(indices.len());
        for index in indices {
            let entry = archive.by_index(index)?;
            if entry.is_dir() {
                continue;
            }
            work.push((index, entry.size()));
        }
        bytes_bar(
            &bar,
            work.iter().map(|(_, size)| size).sum(),
            message.as_deref().unwrap_or_default(),
        );
        let mut results = Vec::with_capacity(work.len());
        let mut buffer = vec![0u8; 64 * 1024];

        for (index, expected_size) in work {
            let mut entry = archive.by_index(index)?;
            let entry_name = entry.name()?.into_owned();
            let expected_crc = entry.crc32();

            let mut crc_hasher = crc32fast::Hasher::new();
            let mut md5_hasher = Md5::new();
            let mut sha1_hasher = Sha1::new();
            let mut computed_size: u64 = 0;

            loop {
                let n = match entry.read(&mut buffer) {
                    Ok(n) => n,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(err) => {
                        return Err(err).with_context(|| {
                            format!(
                                "Failed to read zip entry \"{}\" in \"{}\"",
                                entry_name,
                                path.display()
                            )
                        });
                    }
                };
                if n == 0 {
                    break;
                }
                bar.inc(n as u64);
                let chunk = &buffer[..n];
                crc_hasher.update(chunk);
                md5_hasher.update(chunk);
                sha1_hasher.update(chunk);
                computed_size += n as u64;
            }

            let computed_crc = crc_hasher.finalize();
            if computed_size != expected_size || computed_crc != expected_crc {
                bail!(
                    "Corrupt zip entry \"{}\" in \"{}\": expected size {} / CRC {:08x}, got size {} / CRC {:08x}",
                    entry_name,
                    path.display(),
                    expected_size,
                    expected_crc,
                    computed_size,
                    computed_crc
                );
            }

            results.push(ZipEntryHash {
                path: entry_name,
                size: computed_size,
                crc: format!("{:08x}", computed_crc),
                md5: to_hex(&md5_hasher.finalize()),
                sha1: to_hex(&sha1_hasher.finalize()),
            });
        }

        Ok(results)
    })
    .await
    .context("Archive task failed")?
}

/// The entries holding `rom`, its exact name first. Several can match in a
/// merged set, which then tells them apart by size and CRC.
pub fn rom_entries(entries: &[(String, u64, String)], rom: &Rom) -> Vec<(String, u64, String)> {
    let mut entries: Vec<(String, u64, String)> = entries
        .iter()
        .filter(|(path, _, _)| entry_matches(path, &rom.name))
        .cloned()
        .collect();
    if entries.len() > 1
        && rom.size >= 0
        && entries.iter().any(|(_, size, _)| *size == rom.size as u64)
    {
        entries.retain(|(_, size, _)| *size == rom.size as u64);
    }
    if entries.len() > 1 && entries.iter().any(|(_, _, crc)| crc_matches(rom, crc)) {
        entries.retain(|(_, _, crc)| crc_matches(rom, crc));
    }
    entries.sort_by_key(|(path, _, _)| path != &rom.name);
    entries
}

/// List entries as `(path, size, crc)`, the CRC as eight lowercase hex digits.
pub async fn parse_archive_entries<P: AsRef<Path>>(path: P) -> Result<Vec<(String, u64, String)>> {
    parse(path).await
}

/// Per-archive cache of decompressed member hashes, avoiding repeated
/// extraction when multiple ROMs resolve or verify colliding members.
pub struct ArchiveHashCache {
    need_crc: bool,
    need_md5: bool,
    need_sha1: bool,
    hashes: HashMap<String, FileHashes>,
}

impl ArchiveHashCache {
    pub fn new(need_crc: bool, need_md5: bool, need_sha1: bool) -> Self {
        Self {
            need_crc,
            need_md5,
            need_sha1,
            hashes: HashMap::new(),
        }
    }
}

/// Hash an archive member once, streaming a ZIP member and extracting any
/// other, reusing `cache` when it already holds every requested digest.
#[allow(clippy::too_many_arguments)]
pub async fn hash_archive_entry<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    archive_path: P,
    entry: &(String, u64, String),
    need_crc: bool,
    need_md5: bool,
    need_sha1: bool,
    cache: Option<&mut ArchiveHashCache>,
) -> Result<FileHashes> {
    let (entry_path, size, crc) = entry;
    if let Some(cache) = cache.as_deref()
        && let Some(cached) = cache.hashes.get(entry_path)
        && (!need_crc || cached.crc.is_some())
        && (!need_md5 || cached.md5.is_some())
        && (!need_sha1 || cached.sha1.is_some())
    {
        return Ok(cached.clone());
    }

    let (compute_crc, compute_md5, compute_sha1) = match cache.as_deref() {
        Some(cache) => (
            need_crc || cache.need_crc,
            need_md5 || cache.need_md5,
            need_sha1 || cache.need_sha1,
        ),
        None => (need_crc, need_md5, need_sha1),
    };

    let archive_path = archive_path.as_ref();
    let archive_romfile = ArchiveRomfile {
        romfile: CommonRomfile::from_path(&archive_path)?,
        path: entry_path.clone(),
        archive_type: type_of(archive_path)?,
        size: *size,
        crc: crc.clone(),
    };
    let mut hashes = if archive_romfile.archive_type == ArchiveType::Zip {
        let streamed = archive_romfile
            .hash_zip_entry(progress_bar, "Computing hashes")
            .await?;
        FileHashes {
            size: streamed.size,
            crc: compute_crc.then_some(streamed.crc),
            md5: compute_md5.then_some(streamed.md5),
            sha1: compute_sha1.then_some(streamed.sha1),
        }
    } else {
        let tmp_directory = create_tmp_directory(connection).await?;
        let extracted = archive_romfile
            .to_common(progress_bar, &tmp_directory)
            .await?;
        hash_file_multi(
            &extracted.path,
            progress_bar,
            compute_crc,
            compute_md5,
            compute_sha1,
        )
        .await?
    };

    if let Some(cache) = cache {
        if let Some(existing) = cache.hashes.get(entry_path) {
            hashes.crc = hashes.crc.or_else(|| existing.crc.clone());
            hashes.md5 = hashes.md5.or_else(|| existing.md5.clone());
            hashes.sha1 = hashes.sha1.or_else(|| existing.sha1.clone());
        }
        cache.hashes.insert(entry_path.clone(), hashes.clone());
    }
    Ok(hashes)
}

async fn archive_entry_matches_rom_inner<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    archive_path: P,
    entry: &(String, u64, String),
    rom: &Rom,
    cache: Option<&mut ArchiveHashCache>,
) -> Result<bool> {
    let (_, size, crc) = entry;
    if rom.size < 0 || *size != rom.size as u64 {
        return Ok(false);
    }
    if rom.crc.is_some() && !crc_matches(rom, crc) {
        return Ok(false);
    }
    if rom.md5.is_none() && rom.sha1.is_none() {
        return Ok(true);
    }
    let hashes = hash_archive_entry(
        connection,
        progress_bar,
        archive_path,
        entry,
        false,
        rom.md5.is_some(),
        rom.sha1.is_some(),
        cache,
    )
    .await?;
    if hashes.size != *size {
        return Ok(false);
    }
    let actual_crc = hashes.crc.as_deref().unwrap_or(crc);
    Ok(rom_matches_hashes(
        rom,
        hashes.size,
        actual_crc,
        hashes.md5.as_deref(),
        hashes.sha1.as_deref(),
    ))
}

/// Whether an archive entry `(path, size, crc)` in `archive_path` matches
/// `rom`'s size, CRC32, and (when present on `rom`) MD5 and SHA1.
pub async fn archive_entry_matches_rom<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    archive_path: P,
    entry: &(String, u64, String),
    rom: &Rom,
) -> Result<bool> {
    archive_entry_matches_rom_inner(connection, progress_bar, archive_path, entry, rom, None).await
}

/// Resolve the exact archive entry for `rom` using size, CRC32, MD5/SHA1
/// disambiguation when multiple candidates collide, and `<game_name>/<rom.name>`
/// preference.
pub async fn resolve_rom_entry<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: P,
    entries: &[(String, u64, String)],
    rom: &Rom,
    game_name: Option<&str>,
) -> Result<(String, u64, String)> {
    resolve_rom_entry_cached(
        connection,
        progress_bar,
        path,
        entries,
        rom,
        game_name,
        None,
    )
    .await
}

/// Like [`resolve_rom_entry`], reusing `cache` to avoid re-extracting colliding
/// members across multiple ROMs in the same archive.
pub async fn resolve_rom_entry_cached<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: P,
    entries: &[(String, u64, String)],
    rom: &Rom,
    game_name: Option<&str>,
    mut cache: Option<&mut ArchiveHashCache>,
) -> Result<(String, u64, String)> {
    let path = path.as_ref();
    let mut candidates: Vec<(String, u64, String)> = entries
        .iter()
        .filter(|(entry_path, _, _)| entry_matches(entry_path, &rom.name))
        .cloned()
        .collect();
    if candidates.is_empty() {
        bail!("Failed to find \"{}\" in \"{}\"", rom.name, path.display());
    }

    if candidates.len() > 1 {
        if rom.size < 0 {
            bail!(
                "Size mismatch for \"{}\" in \"{}\"",
                rom.name,
                path.display()
            );
        }
        candidates.retain(|(_, size, _)| *size == rom.size as u64);
        if candidates.is_empty() {
            bail!(
                "Size mismatch for \"{}\" in \"{}\"",
                rom.name,
                path.display()
            );
        }
    }

    if candidates.len() > 1 && rom.crc.is_some() {
        candidates.retain(|(_, _, crc)| crc_matches(rom, crc));
        if candidates.is_empty() {
            bail!(
                "CRC mismatch for \"{}\" in \"{}\"",
                rom.name,
                path.display()
            );
        }
    }

    if candidates.len() > 1 && (rom.md5.is_some() || rom.sha1.is_some()) {
        let mut matched = Vec::new();
        for candidate in candidates {
            if archive_entry_matches_rom_inner(
                connection,
                progress_bar,
                path,
                &candidate,
                rom,
                cache.as_deref_mut(),
            )
            .await?
            {
                matched.push(candidate);
            }
        }
        candidates = matched;
        if candidates.is_empty() {
            bail!(
                "Hash mismatch for \"{}\" in \"{}\"",
                rom.name,
                path.display()
            );
        }
    }

    if candidates.len() > 1 {
        let game_scoped = game_name.map(|g| format!("{g}/{}", rom.name));
        candidates.sort_by(|(a, _, _), (b, _, _)| {
            let rank = |p: &str| {
                if game_scoped.as_deref() == Some(p) {
                    0u8
                } else if p == rom.name {
                    1u8
                } else {
                    2u8
                }
            };
            rank(a).cmp(&rank(b)).then_with(|| a.cmp(b))
        });
    }

    candidates
        .into_iter()
        .next()
        .with_context(|| format!("Failed to find \"{}\" in \"{}\"", rom.name, path.display()))
}

/// The entry holding `rom`, failing when `archive` has none.
pub fn rom_entry(
    entries: &[(String, u64, String)],
    rom: &Rom,
    archive: &Path,
) -> Result<(String, u64, String)> {
    rom_entries(entries, rom)
        .into_iter()
        .next()
        .with_context(|| {
            format!(
                "Failed to find \"{}\" in \"{}\"",
                rom.name,
                archive.display()
            )
        })
}

/// List entries as `(path, size, crc)`, the CRC as eight lowercase hex digits.
async fn parse<P: AsRef<Path>>(path: P) -> Result<Vec<(String, u64, String)>> {
    let path = path.as_ref().to_path_buf();
    let kind = type_of(&path)?;
    list_entries(path, kind).await
}

/// A caller inspecting an unknown file may have detected the archive
/// type by signature even when its name has the wrong extension.
pub async fn list_entries(path: PathBuf, kind: ArchiveType) -> Result<Vec<(String, u64, String)>> {
    spawn_blocking(move || match kind {
        ArchiveType::Sevenzip => Ok(open_sevenzip(&path)?
            .files
            .iter()
            .filter(|entry| !entry.is_directory)
            .map(|entry| {
                (
                    entry.name.clone(),
                    entry.size,
                    format!("{:08x}", entry.crc as u32),
                )
            })
            .collect()),
        ArchiveType::Zip => {
            let mut archive = open_zip(&path)?;
            let mut entries = Vec::with_capacity(archive.len());
            for index in 0..archive.len() {
                let entry = archive.by_index(index)?;
                if entry.is_dir() {
                    continue;
                }
                entries.push((
                    entry.name()?.into_owned(),
                    entry.size(),
                    format!("{:08x}", entry.crc32()),
                ));
            }
            Ok(entries)
        }
    })
    .await
    .context("Archive task failed")?
}

async fn extract<P: AsRef<Path>, Q: AsRef<Path>>(
    path: P,
    name: &str,
    directory: Q,
    progress_bar: &ProgressBar,
) -> Result<()> {
    if !is_safe_relative_name(name) {
        bail!(
            "Unsafe archive entry path \"{}\" in \"{}\"",
            name,
            path.as_ref().display()
        );
    }
    let path = path.as_ref().to_path_buf();
    let name = name.to_string();
    let directory = directory.as_ref().to_path_buf();
    let bar = progress_bar.clone();
    spawn_blocking(move || {
        let destination = directory.join(&name);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        bytes_bar(&bar, entry_size(&path, &name)?, "Extracting file");
        copy_entry(&path, &name, || File::create(&destination), &mut |n| {
            bar.inc(n);
        })
    })
    .await
    .context("Archive task failed")?
}

/// The decompressed size the directory gives for the entry `name`.
fn entry_size(path: &Path, name: &str) -> Result<u64> {
    let missing = || format!("No \"{}\" in \"{}\"", name, path.display());
    Ok(match type_of(path)? {
        ArchiveType::Sevenzip => {
            open_sevenzip(path)?
                .files
                .iter()
                .find(|entry| entry.name == name)
                .with_context(missing)?
                .size
        }
        ArchiveType::Zip => open_zip(path)?.by_name(name).with_context(missing)?.size(),
    })
}

/// The bytes of the entry holding `rom` in the archive at `path`.
pub async fn read_rom<P: AsRef<Path>>(path: P, rom: &Rom) -> Result<Vec<u8>> {
    let path = path.as_ref().to_path_buf();
    let (name, ..) = rom_entry(&parse(&path).await?, rom, &path)?;
    spawn_blocking(move || {
        let mut bytes = Vec::new();
        copy_entry(&path, &name, || Ok(&mut bytes), &mut |_| {})?;
        Ok(bytes)
    })
    .await
    .context("Archive task failed")?
}

/// Copy the entry `name` of the archive at `path` to the writer `open` gives,
/// which it calls once the entry is found, reporting the decompressed bytes it
/// passes to `progress`.
fn copy_entry<W: io::Write>(
    path: &Path,
    name: &str,
    open: impl FnOnce() -> io::Result<W>,
    progress: &mut dyn FnMut(u64),
) -> Result<()> {
    match type_of(path)? {
        ArchiveType::Sevenzip => {
            let archive = open_sevenzip(path)?;
            let index = archive
                .files
                .iter()
                .position(|entry| entry.name == name)
                .with_context(|| format!("No \"{}\" in \"{}\"", name, path.display()))?;
            // Entries share their block's stream, so skipped ones are drained.
            match archive.stream_map.file_block_index[index] {
                Some(block) => {
                    let mut open = Some(open);
                    let mut source = File::open(path)?;
                    let password = Password::empty();
                    let mut decoder =
                        BlockDecoder::new(threads(), block, &archive, &password, &mut source);
                    decoder.set_thread_count(threads());
                    decoder.for_each_entries(&mut |entry, data| {
                        if entry.name != name {
                            io::copy(data, &mut io::sink())?;
                            return Ok(true);
                        }
                        if let Some(open) = open.take() {
                            let mut counting = Counting {
                                inner: data,
                                progress: &mut *progress,
                            };
                            io::copy(&mut counting, &mut open()?)?;
                        }
                        Ok(false)
                    })?;
                }
                None => {
                    open()?;
                }
            }
        }
        ArchiveType::Zip => {
            let mut archive = open_zip(path)?;
            let entry = archive
                .by_name(name)
                .with_context(|| format!("Failed to extract \"{}\"", name))?;
            let mut counting = Counting {
                inner: entry,
                progress,
            };
            io::copy(&mut counting, &mut open()?)?;
        }
    }
    Ok(())
}

/// Add an entry to an archive, creating it if needed. `solid` is unused: entries
/// come one call at a time. The bar counts the input file's bytes as they go
/// into the encoder, and the kept entries' bytes when the archive is rewritten.
// TODO: batch `to_archive` so a game's files go into one solid block.
async fn create<P: AsRef<Path>, Q: AsRef<Path>>(
    archive_path: P,
    working_directory: Q,
    entry_path: &Path,
    archive_type: &ArchiveType,
    compression: &ArchiveCompression,
    _solid: bool,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let archive_path = archive_path.as_ref().to_path_buf();
    let source = working_directory.as_ref().join(entry_path);
    let name = entry_path.to_string_lossy().replace('\\', "/");
    let archive_type = *archive_type;
    let compression = *compression;
    let bar = progress_bar.clone();
    spawn_blocking(move || match archive_type {
        ArchiveType::Zip => {
            let (method, level) = match compression {
                ArchiveCompression::Zstd(level) => (CompressionMethod::Zstd, Some(level as i64)),
                ArchiveCompression::Deflate(level) => {
                    (CompressionMethod::Deflated, Some(level as i64))
                }
                _ => (CompressionMethod::Deflated, None),
            };
            let options = SimpleFileOptions::default()
                .compression_method(method)
                .compression_level(level)
                .large_file(true);
            let mut writer = if archive_path.is_file() {
                ZipWriter::new_append(File::options().read(true).write(true).open(&archive_path)?)?
            } else {
                ZipWriter::new(File::create(&archive_path)?)
            };
            bytes_bar(
                &bar,
                input_size(&source)?,
                &format!("Creating {}", archive_type),
            );
            writer.start_file(&name, options)?;
            let mut counting = Counting {
                inner: File::open(&source)?,
                progress: &mut |n| bar.inc(n),
            };
            io::copy(&mut counting, &mut writer)?;
            writer.finish()?;
            Ok(())
        }
        ArchiveType::Sevenzip => {
            let methods = content_methods(compression);
            let add = |writer: &mut ArchiveWriter<File>,
                       progress: &mut dyn FnMut(u64)|
             -> Result<usize> {
                writer.set_content_methods(methods.clone());
                let counting = Counting {
                    inner: File::open(&source)?,
                    progress,
                };
                writer.push_archive_entry(
                    ArchiveEntry::from_path(&source, name.clone()),
                    Some(counting),
                )?;
                Ok(1)
            };
            if archive_path.is_file() {
                rewrite_sevenzip(
                    &archive_path,
                    |entry| Some(entry.to_string()),
                    input_size(&source)?,
                    add,
                    &bar,
                )
            } else {
                bytes_bar(
                    &bar,
                    input_size(&source)?,
                    &format!("Creating {}", archive_type),
                );
                let mut writer = ArchiveWriter::create(&archive_path)
                    .with_context(|| format!("Failed to create \"{}\"", archive_path.display()))?;
                add(&mut writer, &mut |n| bar.inc(n))?;
                writer.finish()?;
                Ok(())
            }
        }
    })
    .await
    .context("Archive task failed")?
}

/// The size of the file a compression starts from.
fn input_size(path: &Path) -> Result<u64> {
    Ok(std::fs::metadata(path)
        .with_context(|| format!("Failed to read \"{}\"", path.display()))?
        .len())
}

async fn rename<P: AsRef<Path>>(
    path: P,
    from: &str,
    to: &str,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let (from, to) = (from.to_string(), to.to_string());
    rewrite(
        path,
        move |name| {
            Some(if name == from {
                to.clone()
            } else {
                name.to_string()
            })
        },
        progress_bar,
    )
    .await
}

async fn delete<P: AsRef<Path>>(path: P, name: &str, progress_bar: &ProgressBar) -> Result<()> {
    let name = name.to_string();
    rewrite(
        path,
        move |entry| (entry != name).then(|| entry.to_string()),
        progress_bar,
    )
    .await
}

/// Write an archive anew, passing entry names through `map` (`None` drops one).
/// Everything is copied raw; an archive left empty is removed. The bar counts
/// the bytes of the entries it keeps, sized from the directory before the
/// first copy; `map` must be pure, it is consulted for the size and again for
/// the copy.
async fn rewrite<P, F>(path: P, map: F, progress_bar: &ProgressBar) -> Result<()>
where
    P: AsRef<Path>,
    F: Fn(&str) -> Option<String> + Send + 'static,
{
    let path = path.as_ref().to_path_buf();
    let bar = progress_bar.clone();
    spawn_blocking(move || match type_of(&path)? {
        ArchiveType::Zip => {
            let mut archive = open_zip(&path)?;
            let mut kept_entries: Vec<(usize, String, u64)> = Vec::new();
            for index in 0..archive.len() {
                let entry = archive.by_index_raw(index)?;
                let old_name = entry.name()?.into_owned();
                let size = entry.size();
                drop(entry);
                if let Some(name) = map(&old_name) {
                    kept_entries.push((index, name, size));
                }
            }
            bytes_bar(
                &bar,
                kept_entries.iter().map(|(_, _, size)| size).sum(),
                "Rewriting archive",
            );
            let temporary = temporary_path(&path);
            let mut writer = ZipWriter::new(File::create(&temporary)?);
            let mut kept = 0;
            for (index, name, size) in kept_entries {
                let entry = archive.by_index_raw(index)?;
                if name == entry.name()? {
                    writer.raw_copy_file(entry)?
                } else {
                    writer.raw_copy_file_rename(entry, name)?
                }
                kept += 1;
                bar.inc(size);
            }
            writer.finish()?;
            replace(&path, &temporary, kept)
        }
        ArchiveType::Sevenzip => rewrite_sevenzip(&path, map, 0, |_, _| Ok(0), &bar),
    })
    .await
    .context("Archive task failed")?
}

/// Blocks `map` keeps whole are copied raw; a solid block it drops entries from
/// is re-encoded. `add` then writes new entries through its own progress, and
/// returns how many. The bar counts the bytes of the entries the rewrite
/// moves, at the sizes the directory gives them, plus `added` for what `add`
/// feeds the encoder; it is sized before the first block is written.
fn rewrite_sevenzip<F>(
    path: &Path,
    map: F,
    added: u64,
    add: impl FnOnce(&mut ArchiveWriter<File>, &mut dyn FnMut(u64)) -> Result<usize>,
    progress_bar: &ProgressBar,
) -> Result<()>
where
    F: Fn(&str) -> Option<String>,
{
    let archive = open_sevenzip(path)?;
    let mut source = File::open(path)?;
    // One scan decides what the rewrite keeps, block by block, and what it
    // adds up to: the bar and the writing below consume the same plan, so
    // the two cannot disagree. `add`'s bytes are counted up front.
    let mut block_entries: Vec<Vec<(&ArchiveEntry, Option<String>)>> =
        (0..archive.blocks.len()).map(|_| Vec::new()).collect();
    let mut loose: Vec<(&ArchiveEntry, String)> = Vec::new();
    let mut length = added;
    for (entry, block) in archive
        .files
        .iter()
        .zip(&archive.stream_map.file_block_index)
    {
        let name = map(&entry.name);
        match (block, name) {
            (Some(block), name) => {
                if name.is_some() {
                    length += entry.size;
                }
                block_entries[*block].push((entry, name));
            }
            (None, Some(name)) => {
                length += entry.size;
                loose.push((entry, name));
            }
            (None, None) => {}
        }
    }
    bytes_bar(progress_bar, length, "Rewriting archive");
    let temporary = temporary_path(path);
    let mut writer = ArchiveWriter::create(&temporary)
        .with_context(|| format!("Failed to create \"{}\"", temporary.display()))?;
    writer.set_content_methods(content_methods(if is_zstd(&archive) {
        ArchiveCompression::Zstd(DEFAULT_ZSTD_COMPRESSION_LEVEL)
    } else {
        ArchiveCompression::Default
    }));

    let mut kept = 0;
    for (block, entries) in block_entries.iter().enumerate() {
        let (kept_here, bytes) = entries
            .iter()
            .filter(|(_, name)| name.is_some())
            .fold((0, 0), |(count, bytes), (entry, _)| {
                (count + 1, bytes + entry.size)
            });
        kept += kept_here;
        if kept_here == entries.len() {
            writer.push_raw_block(&archive, block, &mut source, |entry| {
                map(&entry.name).unwrap_or_default()
            })?;
        } else if kept_here > 0 {
            reencode(&archive, block, &mut source, &mut writer, &map, path)?;
        }
        progress_bar.inc(bytes);
    }
    // Directories and empty files belong to no block.
    for (entry, name) in loose {
        writer.push_archive_entry::<&[u8]>(
            ArchiveEntry {
                name,
                ..entry.clone()
            },
            None,
        )?;
        kept += 1;
        progress_bar.inc(entry.size);
    }

    kept += add(&mut writer, &mut |n| progress_bar.inc(n))?;
    writer.finish()?;
    replace(path, &temporary, kept)
}

/// Re-encode what `map` keeps of a block, via a scratch directory.
fn reencode<F>(
    archive: &Archive,
    block: usize,
    source: &mut File,
    writer: &mut ArchiveWriter<File>,
    map: &F,
    path: &Path,
) -> Result<()>
where
    F: Fn(&str) -> Option<String>,
{
    let scratch = tempfile::TempDir::new_in(path.parent().unwrap_or(Path::new(".")))?;
    let mut entries = Vec::new();
    let mut files = Vec::new();
    let password = Password::empty();
    let mut decoder = BlockDecoder::new(threads(), block, archive, &password, source);
    decoder.set_thread_count(threads());
    decoder.for_each_entries(&mut |entry, data| {
        match map(&entry.name) {
            Some(name) => {
                let file = scratch.path().join(entries.len().to_string());
                io::copy(data, &mut File::create(&file)?)?;
                entries.push(ArchiveEntry {
                    name,
                    ..entry.clone()
                });
                files.push(file);
            }
            None => {
                io::copy(data, &mut io::sink())?;
            }
        }
        Ok(true)
    })?;
    let readers = files
        .iter()
        .map(|file| File::open(file).map(SourceReader::from))
        .collect::<io::Result<Vec<_>>>()?;
    writer.push_archive_entries(entries, readers)?;
    Ok(())
}

fn replace(path: &Path, temporary: &Path, kept: usize) -> Result<()> {
    if kept == 0 {
        std::fs::remove_file(temporary)?;
        std::fs::remove_file(path)?;
    } else {
        std::fs::rename(temporary, path)?;
    }
    Ok(())
}

/// Next to `path`, its whole name kept: `game.7z` and `game.zip` in one
/// directory, rewritten at once, must not share a scratch file.
fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".oxyromon-tmp");
    PathBuf::from(name)
}

fn open_sevenzip(path: &Path) -> Result<Archive> {
    let context = || format!("Failed to open \"{}\"", path.display());
    // not `Archive::open`, whose error does not have the I/O error as its
    // source, where callers look for a `NotFound`
    let mut file = File::open(path).with_context(context)?;
    Archive::read(&mut file, &Password::empty()).with_context(context)
}

/// Set `progress_bar` to a bytes bar of `length`, from the blocking thread,
/// once the helper knows what its work adds up to; `message` rides along when
/// the caller has one.
fn bytes_bar(progress_bar: &ProgressBar, length: u64, message: &str) {
    progress_bar.reset();
    progress_bar.set_style(get_bytes_progress_style());
    progress_bar.set_length(length);
    // set every time: `reset` keeps the message, which would label this
    // step with the last one's
    progress_bar.set_message(message.to_string());
}

/// A reader that reports every byte it passes on to `progress`.
struct Counting<'a, R> {
    inner: R,
    progress: &'a mut dyn FnMut(u64),
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n > 0 {
            (self.progress)(n as u64);
        }
        Ok(n)
    }
}

fn open_zip(path: &Path) -> Result<ZipArchive<File>> {
    ZipArchive::new(
        File::open(path).with_context(|| format!("Failed to open \"{}\"", path.display()))?,
    )
    .with_context(|| format!("Failed to read \"{}\"", path.display()))
}

fn threads() -> u32 {
    std::thread::available_parallelism()
        .map(|available| available.get() as u32)
        .unwrap_or(1)
}

fn is_zstd(archive: &Archive) -> bool {
    archive.blocks.iter().any(|block| {
        block
            .coders
            .iter()
            .any(|coder| coder.encoder_method_id() == EncoderMethod::ID_ZSTD)
    })
}

/// A chunk size of 1 asks LZMA2 for the finest split its dictionary allows.
fn content_methods(compression: ArchiveCompression) -> Vec<EncoderConfiguration> {
    let level = match compression {
        ArchiveCompression::Zstd(level) => {
            return vec![ZstandardOptions::from_level(level as u32).into()];
        }
        ArchiveCompression::Lzma2(level) => level,
        // 7z has no Deflate here, and LZMA2 is what it picks for itself
        _ => DEFAULT_COMPRESSION_LEVEL,
    };
    vec![Lzma2Options::from_level_mt(level as u32, threads(), 1).into()]
}

#[cfg(test)]
mod tests;
