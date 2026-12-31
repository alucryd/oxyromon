use super::archive::rom_matches_hashes;
use super::common::*;
use super::model::*;
use super::progress::*;
use anyhow::{Context, Result, bail};
use cia_rs::Section;
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::collections::HashSet;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, SeekFrom};

const CA_CERT_SIZE: usize = 0x400;
const CA_CERT_OFFSET: u64 = 0;
const TICKET_CERT_SIZE: usize = 0x300;
const TICKET_CERT_OFFSET: u64 = CA_CERT_OFFSET + CA_CERT_SIZE as u64;
const TMD_CERT_SIZE: usize = 0x300;
const TMD_CERT_OFFSET: u64 = TICKET_CERT_OFFSET + TICKET_CERT_SIZE as u64;

#[derive(Debug)]
pub struct ArchiveInfo {
    pub path: String,
}

pub struct CiaRomfile {
    pub romfile: CommonRomfile,
}

impl CiaRomfile {
    /// The hashes that `roms` list, of each file a DAT lists of a title, read
    /// where it lies in the CIA: its contents, and its TMD with the certificates.
    async fn hash_files(
        &self,
        progress_bar: &ProgressBar,
        roms: &[&Rom],
    ) -> Result<Vec<FileHashes>> {
        let need_crc = roms.iter().any(|rom| rom.crc.is_some());
        let need_md5 = roms.iter().any(|rom| rom.md5.is_some());
        let need_sha1 = roms.iter().any(|rom| rom.sha1.is_some());
        let path = self.romfile.path.clone();
        let (cia, _) = read_cia(progress_bar, &path).await?;
        let section = |section, name| {
            cia.section(section)
                .with_context(|| format!("CIA has no {name}"))
        };
        let (certs_offset, _) = section(Section::Certificates, "certificate chain")?;
        let tmd = section(Section::TitleMetaData, "title metadata")?;
        let contents = cia.contents().iter();
        let contents: Vec<_> = contents.map(|file| (file.offset, file.size)).collect();
        let length = tmd.1 + contents.iter().map(|(_, size)| size).sum::<u64>();
        run_blocking(progress_bar, length, move |progress| {
            let mut file = std::fs::File::open(&path)?;
            let mut certs = [0; TMD_CERT_OFFSET as usize + TMD_CERT_SIZE];
            file.seek(SeekFrom::Start(certs_offset))?;
            file.read_exact(&mut certs)?;
            let tmd_certs = [&certs[TMD_CERT_OFFSET as usize..], &certs[..CA_CERT_SIZE]].concat();

            let mut hash = |(offset, size), certs: &[u8]| {
                file.seek(SeekFrom::Start(offset))?;
                let mut reader = (&mut file).take(size).chain(certs);
                hash_reader_multi(&mut reader, progress, need_crc, need_md5, need_sha1)
            };
            let mut hashes = vec![hash(tmd, &tmd_certs)?];
            for content in contents {
                hashes.push(hash(content, &[])?);
            }
            Ok::<_, std::io::Error>(hashes)
        })
        .await
    }
}

impl Check for CiaRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        // a DAT can also list the CIA itself, alone or beside the files in it, all
        // smaller. Those are checked too: a file that one ROM matches whole can be
        // a content in the CIA's place.
        let size = self.romfile.get_size(connection, progress_bar).await?;
        let (whole, mut roms): (Vec<&Rom>, Vec<&Rom>) =
            roms.iter().partition(|rom| rom.size as u64 == size);
        for rom in whole {
            self.romfile
                .check(connection, progress_bar, header, &[rom])
                .await?;
        }
        if roms.is_empty() {
            return Ok(());
        }

        print_action(progress_bar, &format!("Checking \"{}\"", self.romfile));
        let files = self.hash_files(progress_bar, &roms).await?;
        // by hash, as they are imported: DATs can name contents otherwise than
        // by their IDs. The ROMs listed by a CRC or a size alone come last, as
        // they could take the file of another. Two ROMs with the same bytes are
        // two files.
        roms.sort_by_key(|rom| (rom.sha1.is_none(), rom.md5.is_none(), rom.crc.is_none()));
        let mut found = HashSet::new();
        for rom in roms {
            if !files.iter().enumerate().any(|(index, file)| {
                rom_matches_hashes(
                    rom,
                    file.size,
                    file.crc.as_deref().unwrap_or_default(),
                    file.md5.as_deref(),
                    file.sha1.as_deref(),
                ) && found.insert(index)
            }) {
                bail!("\"{}\" is damaged or missing", rom.name);
            }
        }
        Ok(())
    }
}

pub trait AsCia {
    fn as_cia(self) -> CiaRomfile;
}

impl AsCia for CommonRomfile {
    fn as_cia(self) -> CiaRomfile {
        CiaRomfile { romfile: self }
    }
}

pub async fn get_version() -> Result<String> {
    Ok(String::from("built-in"))
}

/// Keep the packed contents and the full TMD together. The presence
/// bitmap can omit records from `Cia::contents()` that completion needs.
pub async fn read_cia(
    progress_bar: &ProgressBar,
    cia_path: &Path,
) -> Result<(cia_rs::Cia, Vec<u8>)> {
    let path = cia_path.to_path_buf();
    let length = path.metadata()?.len();
    let (cia, tmd) = run_blocking(progress_bar, length, move |progress| {
        cia_rs::Cia::parse_with_tmd(&path, progress)
    })
    .await
    .with_context(|| format!("Failed to parse CIA: {}", cia_path.display()))?;
    // A SimpleCIA has no title metadata and nothing a DAT could match.
    let tmd = tmd.with_context(|| format!("Not a retail CIA: {}", cia_path.display()))?;
    Ok((cia, tmd))
}

pub async fn parse_cia<P: AsRef<Path>>(
    progress_bar: &ProgressBar,
    cia_path: &P,
) -> Result<Vec<ArchiveInfo>> {
    start_action(progress_bar, Some("Parsing cia"));
    let (cia, _) = read_cia(progress_bar, cia_path.as_ref()).await?;

    // contents first, in the order unpack will write them (packed in the
    // file by offset, whatever order the TMD's records were in), then the
    // TMD with its appended certificates — the order extract_files_from_cia
    // returns, so import_cia can zip them
    let mut contents = cia.contents().to_vec();
    contents.sort_by_key(|content| content.offset);
    let mut cia_infos: Vec<ArchiveInfo> = contents
        .iter()
        .map(|content| ArchiveInfo {
            path: format!("{:08x}", content.id),
        })
        .collect();
    cia_infos.push(ArchiveInfo {
        path: format!("tmd.{}", cia.title_version()),
    });

    stop_action(progress_bar);

    Ok(cia_infos)
}

pub async fn extract_files_from_cia<P: AsRef<Path>, Q: AsRef<Path>>(
    progress_bar: &ProgressBar,
    archive_path: &P,
    directory: &Q,
) -> Result<Vec<PathBuf>> {
    extract_title(
        progress_bar,
        archive_path.as_ref(),
        directory.as_ref(),
        false,
    )
    .await
}

/// Extract the contents and the certified TMD. For CDN staging also keep
/// the ticket and name each content by its TMD ID.
pub async fn extract_title(
    progress_bar: &ProgressBar,
    archive_path: &Path,
    directory: &Path,
    cdn: bool,
) -> Result<Vec<PathBuf>> {
    start_action(progress_bar, Some("Extracting files"));

    let input = archive_path.to_path_buf();
    let output = directory.to_path_buf();
    // the TMD as the DAT records it: the metadata plus the TMD and CA
    // certificates, appended in that order
    let certs_path = output.join("certs");
    let tmd_path = output.join("tmd");
    let length = input.metadata()?.len();
    let written = run_blocking(progress_bar, length, move |progress| {
        cia_rs::unpack(
            &input,
            &output,
            &cia_rs::UnpackOptions {
                ticket: cdn,
                footer: false,
            },
            progress,
        )
    })
    .await
    .with_context(|| format!("Failed to extract CIA: {}", archive_path.display()))?;

    let mut certs = File::open(&certs_path)
        .await
        .with_context(|| format!("CIA has no certificate chain: {}", archive_path.display()))?;
    let certs_length = certs.metadata().await?.len();
    if certs_length < TMD_CERT_OFFSET + TMD_CERT_SIZE as u64 {
        bail!(
            "Certificate chain too small in CIA: {}",
            archive_path.display()
        );
    }

    let mut ca_cert = [0; CA_CERT_SIZE];
    certs.read_exact(&mut ca_cert).await?;

    let mut tmd_cert = [0; TMD_CERT_SIZE];
    certs.seek(SeekFrom::Start(TMD_CERT_OFFSET)).await?;
    certs.read_exact(&mut tmd_cert).await?;

    let mut tmd = File::options().append(true).open(&tmd_path).await?;
    tmd.write_all(&tmd_cert).await?;
    tmd.write_all(&ca_cert).await?;
    // tokio writes in the background: wait for it before the TMD is hashed
    tmd.flush().await?;

    // the ticket as the CDN serves it too, with the ticket and CA
    // certificates appended, which packing it back into a CIA needs
    if cdn {
        let mut ticket_cert = [0; TICKET_CERT_SIZE];
        certs.seek(SeekFrom::Start(TICKET_CERT_OFFSET)).await?;
        certs.read_exact(&mut ticket_cert).await?;
        let mut ticket = File::options()
            .append(true)
            .open(directory.join("tik"))
            .await?;
        ticket.write_all(&ticket_cert).await?;
        ticket.write_all(&ca_cert).await?;
        ticket.flush().await?;
    }

    let mut extracted_paths = Vec::new();
    for file in written {
        match file.part {
            cia_rs::Part::Content(content) if cdn => {
                let path = directory.join(format!("{:08x}", content.id));
                if tokio::fs::try_exists(&path).await? {
                    bail!("Duplicate CIA content ID {:08x}", content.id);
                }
                tokio::fs::rename(file.path, &path).await?;
                extracted_paths.push(path);
            }
            cia_rs::Part::Content(_) => extracted_paths.push(file.path),
            cia_rs::Part::Ticket => tokio::fs::rename(file.path, directory.join("cetk")).await?,
            _ => {}
        }
    }
    if cdn {
        drop(certs);
        tokio::fs::remove_file(certs_path).await?;
    }
    extracted_paths.push(tmd_path);
    stop_action(progress_bar);
    Ok(extracted_paths)
}
