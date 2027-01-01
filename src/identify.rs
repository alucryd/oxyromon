use crate::archive::{ArchiveType, list_entries};
use crate::common::hash_file_multi;
use crate::database::identify_roms;
use crate::mimetype::*;
use crate::progress::*;
use anyhow::{Context, Result, ensure};
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub fn subcommand() -> Command {
    Command::new("identify")
        .about("Inspect a ROM and look it up in your DATs without importing it")
        .arg(
            Arg::new("ROM")
                .help("Path to the file to inspect")
                .required(true)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("FILES")
                .short('f')
                .long("files")
                .action(ArgAction::SetTrue)
                .help("List every file inside instead of the first ten"),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    bar: &ProgressBar,
) -> Result<()> {
    for line in report(connection, matches, bar).await? {
        print_line(bar, line);
    }
    Ok(())
}

// Only the CLI takes an arbitrary path. Remote callers choose a catalog ROM.
#[cfg(feature = "mcp")]
pub async fn stored(pool: &sqlx::SqlitePool, rom_id: i64, files: bool) -> Result<Vec<String>> {
    use crate::common::AsCommon;
    use crate::database::{find_rom_by_id_opt, find_romfile_by_id_opt};
    // A disc can take minutes to hash. Release the pool slot as soon as
    // we know its path and borrow another only for the catalog lookup.
    let path = {
        let mut connection = pool.acquire().await?;
        let id = find_rom_by_id_opt(&mut connection, rom_id)
            .await
            .context("Unknown ROM")?
            .romfile_id
            .context("ROM has no stored file")?;
        find_romfile_by_id_opt(&mut connection, id)
            .await?
            .context("Missing ROM file")?
            .as_common(&mut connection)
            .await?
            .path
    };
    let mut args = vec![std::ffi::OsString::from("identify")];
    if files {
        args.push("--files".into());
    }
    args.push("--".into());
    args.push(path.into_os_string());
    let matches = subcommand().try_get_matches_from(args)?;
    report(
        pool,
        &matches,
        &get_progress_bar(0, get_none_progress_style()),
    )
    .await
}

async fn report<'a>(
    database: impl sqlx::Acquire<'a, Database = sqlx::Sqlite>,
    matches: &ArgMatches,
    bar: &ProgressBar,
) -> Result<Vec<String>> {
    let path = matches.get_one::<PathBuf>("ROM").context("Missing ROM")?;
    let meta = tokio::fs::metadata(path)
        .await
        .with_context(|| format!("Cannot inspect {}", path.display()))?;
    ensure!(
        meta.is_file(),
        "Expected a regular file: {}",
        path.display()
    );
    let hashes = hash_file_multi(path, bar, true, true, true).await?;
    let (crc, md5, sha1) = (
        hashes.crc.unwrap(),
        hashes.md5.unwrap(),
        hashes.sha1.unwrap(),
    );
    let hits = {
        let mut connection = database.acquire().await?;
        identify_roms(&mut connection, hashes.size.try_into()?, &crc, &md5, &sha1).await?
    };
    let input = path.clone();
    let (kind, source, header) = run_blocking(bar, 0, move |_| probe(&input)).await?;
    let mut lines = vec![
        format!("File: {}", path.display()),
        format!("Format: {} ({source})", kind.to_uppercase()),
        format!("Size: {} bytes", hashes.size),
        format!("CRC32: {crc}"),
        format!("MD5: {md5}"),
        format!("SHA-1: {sha1}"),
        format!("Whole-file DAT matches: {}", hits.len()),
    ];
    for (system, game, rom) in hits {
        lines.push(format!("  {system} / {game} / {rom}"));
    }

    let input = path.clone();
    let limit = if matches.get_flag("FILES") {
        usize::MAX
    } else {
        10
    };
    let details = match kind.as_str() {
        ZIP_EXTENSION | SEVENZIP_EXTENSION => {
            let archive = if kind == ZIP_EXTENSION {
                ArchiveType::Zip
            } else {
                ArchiveType::Sevenzip
            };
            list_entries(input, archive).await.map(|entries| {
                let mut out = Vec::new();
                listing(
                    &mut out,
                    limit,
                    entries.into_iter().map(|(name, size, _)| (name, size)),
                );
                out
            })
        }
        _ => {
            run_blocking(bar, 0, move |_| {
                inspect(&input, &kind, &header, hashes.size, limit).map_err(std::io::Error::other)
            })
            .await
        }
    };
    bar.set_style(get_none_progress_style());
    match details {
        Ok(details) => lines.extend(details),
        Err(error) => lines.push(format!("Could not read format details: {error:#}")),
    }
    // A name in a ROM or DAT must not inject terminal commands or fake rows.
    for line in &mut lines {
        *line = line.replace(char::is_control, "�");
    }
    Ok(lines)
}

fn probe(path: &Path) -> std::io::Result<(String, &'static str, Vec<u8>)> {
    let mut header = Vec::new();
    File::open(path)?.take(0x8200).read_to_end(&mut header)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let signature = if header.starts_with(b"PFS0") {
        // Both NSP and NSZ use the same outer container.
        Some("pfs0")
    } else if nsz_rs::format::xci::is_xci(&header) {
        Some(XCI_EXTENSION)
    } else if header.starts_with(&ird_rs::pkg::MAGIC) {
        Some(PKG_EXTENSION)
    } else if header.starts_with(&wux_rs::MAGIC) {
        Some(WUX_EXTENSION)
    } else if let Some(platform) = ore_rs::detect_cartridge(path).map_err(std::io::Error::other)? {
        Some(platform)
    } else if header.get(0x8001..0x8006) == Some(b"CD001") {
        Some(ISO_EXTENSION)
    } else {
        crate::mimetype::from_bytes(&header).map(|t| t.extension())
    };
    Ok(match signature {
        Some(format) => (format.to_owned(), "signature", header),
        None if !ext.is_empty() => (ext, "extension only", header),
        None => ("unknown".into(), "no signature", header),
    })
}

fn listing(lines: &mut Vec<String>, limit: usize, files: impl Iterator<Item = (String, u64)>) {
    let index = lines.len();
    let mut total = 0u128;
    let mut count = 0;
    for (name, size) in files {
        if count < limit {
            lines.push(format!("  {size:>12}  {name}"));
        }
        count += 1;
        total += u128::from(size);
    }
    lines.insert(index, format!("Files: {count} ({total} bytes)"));
    if count > limit {
        lines.push(format!("  … {} more", count - limit));
    }
}

fn inspect(path: &Path, kind: &str, header: &[u8], size: u64, limit: usize) -> Result<Vec<String>> {
    let mut out = Vec::new();
    match kind {
        "gb" | "gbc" | "gba" => {
            let (start, end, revision) = match kind {
                "gba" => (0xa0, 0xac, 0xbc),
                "gbc" => (0x134, 0x13f, 0x14c),
                _ => (0x134, 0x144, 0x14c),
            };
            ensure!(header.len() > revision, "Truncated cartridge header");
            let title = String::from_utf8_lossy(&header[start..end]);
            out.push(format!(
                "Title: {} • revision {}",
                title.split('\0').next().unwrap_or_default().trim(),
                header[revision]
            ));
        }
        ORE_EXTENSION => {
            let reader = ore_rs::Reader::inspect(path)?;
            let d = reader.details();
            out.push(format!(
                "{} {} • {} bytes • {} {}",
                d.platform, d.media, d.size, d.profile, d.codec
            ));
            if let Some(name) = d.file_name {
                out.push(format!("Original: {name}"));
            }
            if let Some(store) = d.store {
                out.push(format!("Store: {store}"));
            }
            for hash in d.identity.iter().take(limit) {
                out.push(format!(
                    "Recorded {} {}: {}",
                    hash.view, hash.algo, hash.value
                ));
            }
            if let Some(tree) = reader.indexed_tree()? {
                listing(
                    &mut out,
                    limit,
                    tree.into_iter()
                        .filter(|e| !e.dir)
                        .map(|e| (e.path, e.size)),
                );
            } else if reader.is_folder() {
                listing(
                    &mut out,
                    limit,
                    reader
                        .files()?
                        .into_iter()
                        .map(|(name, _, size)| (name, size)),
                );
            }
        }
        CHD_EXTENSION => {
            let info = chd_rs::Chd::open(path)?.info();
            out.push(format!(
                "{:?} • CHD v{} • {} • {} logical bytes",
                info.chd_type, info.version, info.compression_name, info.logical_size
            ));
            if let Some(hash) = info.data_sha1 {
                out.push(format!(
                    "Recorded data SHA-1: {}",
                    crate::common::to_hex(&hash)
                ));
            }
        }
        CSO_EXTENSION | ZSO_EXTENSION => {
            let h = xso_rs::probe(path)?;
            out.push(format!(
                "{} logical bytes • {} bytes per block",
                h.uncompressed_size, h.block_size
            ));
        }
        RVZ_EXTENSION => {
            let r = rvz_rs::Reader::open(path)?;
            out.push(format!(
                "{:?} • {} logical bytes • {} bytes per chunk",
                r.compression(),
                r.size(),
                r.chunk_size()
            ));
        }
        WUX_EXTENSION | WUD_EXTENSION => {
            out.push(format!(
                "Wii U disc: {} logical bytes",
                wux_rs::Image::open(path)?.size()
            ));
        }
        ISO_EXTENSION => {
            let mut file = File::open(path)?;
            let files = ird_rs::disc::files(&mut |sector, bytes| {
                file.seek(SeekFrom::Start(u64::from(sector) * 2048))?;
                file.read_exact(bytes)
            })?;
            listing(
                &mut out,
                limit,
                files.into_iter().map(|f| (f.path.clone(), f.size())),
            );
        }
        PKG_EXTENSION => {
            let h = ird_rs::pkg::Header::parse(header)?;
            out.push(format!(
                "Content ID: {} • {} items",
                h.content_id(),
                h.item_count
            ));
        }
        PSV_EXTENSION => listing(
            &mut out,
            limit,
            psv_rs::files(path)?.into_iter().map(|f| (f.path, f.size)),
        ),
        CIA_EXTENSION => {
            let cia = cia_rs::Cia::parse(path, &mut |_| {})?;
            out.push(format!(
                "Title ID: {:016X} • version {}",
                cia.title_id(),
                cia.title_version()
            ));
            listing(
                &mut out,
                limit,
                cia.contents()
                    .iter()
                    .map(|c| (format!("{:08x}", c.id), c.size)),
            );
        }
        "nds" | "3ds" => {
            let mut sources = alloy::Sources {
                inputs: vec![Box::new(File::open(path)?)],
                payload: None,
            };
            let tree = if kind == "nds" {
                alloy::nds::read_card(&mut sources, 0, size)?.tree
            } else {
                alloy::ctr::read_card(&mut sources, 0, size)?.tree
            };
            listing(
                &mut out,
                limit,
                tree.files
                    .into_iter()
                    .map(|(name, data)| (name, data.len())),
            );
        }
        NUP_EXTENSION => {
            let nup = nup_rs::Nup::open(path)?;
            for p in nup.packages() {
                out.push(format!(
                    "{} {:016X} v{} • {} • {} files",
                    p.kind.name(),
                    p.title_id,
                    p.version,
                    p.meta.name.as_deref().unwrap_or("untitled"),
                    p.files
                ));
            }
        }
        "pfs0" | NSP_EXTENSION | NSZ_EXTENSION | XCI_EXTENSION => {
            let mut file = File::open(path)?;
            let entries = if kind == XCI_EXTENSION {
                out.push("Secure partition".into());
                nsz_rs::format::xci::secure_entries(&mut file)?
            } else {
                let entries = nsz_rs::format::pfs0::Pfs0Reader::new(file)?.entries;
                if entries
                    .iter()
                    .any(|entry| has_extension(Path::new(&entry.name), "ncz"))
                {
                    out.push("Switch NSZ (compressed content)".into());
                } else if entries
                    .iter()
                    .any(|entry| has_extension(Path::new(&entry.name), "nca"))
                {
                    out.push("Switch NSP".into());
                }
                entries
            };
            listing(
                &mut out,
                limit,
                entries.into_iter().map(|e| (e.name, e.size)),
            );
            match crate::nsz::load_keys().and_then(|keys| nsz_rs::describe::describe(path, &keys)) {
                Ok(titles) => {
                    for t in titles {
                        out.push(format!(
                            "{:?} {:016X} v{} • {}",
                            t.kind,
                            t.title_id,
                            t.version,
                            t.name().unwrap_or("untitled")
                        ));
                    }
                }
                Err(e) => out.push(format!("Title metadata unavailable: {e}")),
            }
        }
        _ => {}
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
