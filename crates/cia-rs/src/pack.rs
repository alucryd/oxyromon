//! Packing: a title as the CDN serves it back into a CIA, the way
//! make_cdn_cia builds one. The CDN appends each file's certificates: the TMD
//! carries the CP and CA certificates, the ticket the XS and CA ones, which
//! are the CIA's chain once reordered CA, XS, CP.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::cia::{
    CONTENT_ALIGNMENT, HEADER_SIZE, SECTION_ALIGNMENT, align, copy_range, create_part,
};
use crate::error::{Error, Result};
use crate::tmd;

/// A CA certificate, signed with RSA-4096, and its type.
const CA_CERT: (usize, u32) = (0x400, 0x0001_0003);
/// An XS or CP certificate, signed with RSA-2048, and its type.
const LEAF_CERT: (usize, u32) = (0x300, 0x0001_0004);
/// The ticket's fixed part behind its signature block, up to the content
/// index, whose size sits 4 bytes into it.
const TICKET_FIXED: usize = 0x164;

/// The files of one title: its TMD, with its certificates appended as the
/// CDN serves it, its ticket, and its contents by ID.
#[derive(Debug, Clone, Default)]
pub struct Title {
    pub tmd: PathBuf,
    pub ticket: Option<Ticket>,
    pub contents: HashMap<u32, PathBuf>,
}

/// A title's ticket.
#[derive(Debug, Clone)]
pub enum Ticket {
    /// A ticket as the CDN serves it, its XS certificate appended.
    File(PathBuf),
    /// A generic ticket built for the title, unsigned, as GodMode9's
    /// "pirate legit" CIAs carry: the encrypted title key and the common
    /// key index of the title's real ticket, every content granted, and the
    /// XS certificate it claims to be signed by. It installs on a console
    /// that skips signature checks, and in emulators.
    Generic {
        title_key: [u8; 16],
        common_key_index: u8,
        xs_cert: Vec<u8>,
    },
}

impl Title {
    /// A CDN folder: `tmd` and `cetk`, or their newest `tmd.<version>` and
    /// `cetk.<version>` as No-Intro names them, the ticket left to the
    /// caller when there is none, and the contents the TMD
    /// lists. A content is the file named by its ID in hex when its size is
    /// right, else the one other file of its size: DATs may name contents
    /// otherwise. A content not found, or not told apart, is left out.
    pub fn from_cdn_folder(dir: &Path) -> Result<Title> {
        let mut title = Title::default();
        let mut versions: HashMap<&str, i32> = HashMap::new();
        let mut files: HashMap<String, (PathBuf, u64)> = HashMap::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let stem =
                ["tmd", "cetk"]
                    .into_iter()
                    .find_map(|stem| match name.strip_prefix(stem)? {
                        "" => Some((stem, -1)),
                        rest => Some((stem, rest.strip_prefix('.')?.parse::<u16>().ok()? as i32)),
                    });
            match stem {
                Some((stem, version)) => {
                    if versions.get(stem).is_none_or(|&newest| version > newest) {
                        versions.insert(stem, version);
                        match stem {
                            "tmd" => title.tmd = path,
                            _ => title.ticket = Some(Ticket::File(path)),
                        }
                    }
                }
                None if entry.file_type()?.is_file() => {
                    let size = entry.metadata()?.len();
                    files.insert(name.to_ascii_lowercase(), (path, size));
                }
                None => {}
            }
        }
        if !versions.contains_key("tmd") {
            return Err(not_found(format!("no TMD in {}", dir.display())));
        }

        let tmd_file = std::fs::read(&title.tmd)?;
        let records = tmd::parse(&tmd_file[..tmd_len(&tmd_file)?])?.records;
        let mut unnamed = Vec::new();
        for record in records {
            match files.remove_entry(&format!("{:08x}", record.id)) {
                Some((_, (path, size))) if size == record.size => {
                    title.contents.insert(record.id, path);
                }
                Some((name, file)) => {
                    files.insert(name, file);
                    unnamed.push(record);
                }
                None => unnamed.push(record),
            }
        }
        for record in unnamed {
            let mut sized = files.iter().filter(|(_, (_, size))| *size == record.size);
            if let (Some((name, _)), None) = (sized.next(), sized.next()) {
                let (path, _) = files.remove(&name.clone()).unwrap();
                title.contents.insert(record.id, path);
            }
        }
        Ok(title)
    }
}

/// Pack `title` into a CIA at `output`, without a meta section.
///
/// Every content the TMD lists must be there but optional ones, which are
/// left out of the CIA. Its size must be the TMD's, a multiple of 16 as
/// encryption leaves it. The CIA is written as `<output>.part` and renamed
/// once complete. `progress` is called with the input bytes consumed since
/// the last call; the calls add up to the TMD's, the ticket file's, when it
/// is one, and the packed contents' sizes.
pub fn pack(title: &Title, output: &Path, progress: &mut dyn FnMut(u64)) -> Result<()> {
    let tmd_file = std::fs::read(&title.tmd)?;
    let tmd_len = tmd_len(&tmd_file)?;
    let parsed = tmd::parse(&tmd_file[..tmd_len])?;
    let [cp, ca] = certs(&tmd_file[tmd_len..], [LEAF_CERT, CA_CERT], "TMD")?;

    let (ticket_file, read) = match &title.ticket {
        Some(Ticket::File(path)) => {
            let file = std::fs::read(path)?;
            let read = file.len();
            (file, read)
        }
        Some(Ticket::Generic {
            title_key,
            common_key_index,
            xs_cert,
        }) => (
            [
                &generic_ticket(&parsed, title_key, *common_key_index)[..],
                xs_cert,
            ]
            .concat(),
            0,
        ),
        None => return Err(not_found("no ticket".into())),
    };
    let ticket_len = ticket_len(&ticket_file)?;
    let [xs] = certs(&ticket_file[ticket_len..], [LEAF_CERT], "ticket")?;
    progress((tmd_file.len() + read) as u64);

    let mut bitarray = [0u8; 0x2000];
    let mut contents = Vec::new();
    let mut contents_size = 0u64;
    for record in &parsed.records {
        let Some(path) = title.contents.get(&record.id) else {
            if record.optional {
                continue;
            }
            return Err(not_found(format!("no content {:08x}", record.id)));
        };
        let size = std::fs::metadata(path)?.len();
        if size != record.size || size % CONTENT_ALIGNMENT != 0 {
            return Err(Error::Corrupt(format!(
                "content {:08x} is {size} bytes, not the TMD's {}",
                record.id, record.size
            )));
        }
        bitarray[record.index as usize / 8] |= 1 << (7 - record.index as usize % 8);
        contents.push((path, size));
        contents_size += size;
    }

    let mut header = vec![0u8; HEADER_SIZE as usize];
    header[0x00..0x04].copy_from_slice(&(HEADER_SIZE as u32).to_le_bytes());
    header[0x08..0x0C].copy_from_slice(&((CA_CERT.0 + 2 * LEAF_CERT.0) as u32).to_le_bytes());
    header[0x0C..0x10].copy_from_slice(&(ticket_len as u32).to_le_bytes());
    header[0x10..0x14].copy_from_slice(&(tmd_len as u32).to_le_bytes());
    header[0x18..0x20].copy_from_slice(&contents_size.to_le_bytes());
    header[0x20..].copy_from_slice(&bitarray);

    let mut part = output.as_os_str().to_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    let result = (|| -> Result<()> {
        let mut out = create_part(&part)?;
        let mut at = 0u64;
        for section in [
            &header[..],
            &[ca, xs, cp].concat(),
            &ticket_file[..ticket_len],
            &tmd_file[..tmd_len],
        ] {
            write_padded(&mut out, &mut at, section)?;
        }
        for (path, size) in contents {
            copy_range(&mut File::open(path)?, 0, 0, size, &mut out, progress)?;
        }
        out.flush()?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&part);
        return Err(error);
    }
    std::fs::rename(&part, output)?;
    Ok(())
}

/// A generic ticket for the title `tmd` describes, laid out as 3dbrew
/// documents a ticket signed with RSA-2048, its signature zeros: its content
/// index grants every content, one 1024-content rights field at a time.
fn generic_ticket(tmd: &tmd::Tmd, title_key: &[u8; 16], common_key_index: u8) -> Vec<u8> {
    let fields = tmd
        .records
        .iter()
        .map(|record| record.index as usize / 1024 + 1)
        .max()
        .unwrap_or(1);
    let index_size = 0x28 + 0x84 * fields;
    let mut ticket = vec![0u8; 0x2A4 + index_size];
    ticket[0x000..0x004].copy_from_slice(&LEAF_CERT.1.to_be_bytes());
    let issuer = b"Root-CA00000003-XS0000000c";
    ticket[0x140..0x140 + issuer.len()].copy_from_slice(issuer);
    ticket[0x1BC] = 1; // format version
    ticket[0x1BF..0x1CF].copy_from_slice(title_key);
    ticket[0x1DC..0x1E4].copy_from_slice(&tmd.title_id.to_be_bytes());
    ticket[0x1E6..0x1E8].copy_from_slice(&tmd.title_version.to_be_bytes());
    ticket[0x1F1] = common_key_index;

    // The content index: its header, one data header, then the rights fields
    let index = &mut ticket[0x2A4..];
    for (at, value) in [
        (0x00, 0x0001_0014),
        (0x04, index_size as u32),
        (0x08, 0x14),
        (0x0C, 0x0001_0014),
        (0x14, 0x28),
        (0x18, fields as u32),
        (0x1C, 0x84),
        (0x20, 0x84 * fields as u32),
        (0x24, 0x0003_0000),
    ] {
        index[at..at + 4].copy_from_slice(&u32::to_be_bytes(value));
    }
    for field in 0..fields {
        let at = 0x28 + 0x84 * field;
        index[at + 2..at + 4].copy_from_slice(&((field * 1024) as u16).to_be_bytes());
        index[at + 4..at + 0x84].fill(0xFF);
    }
    ticket
}

/// Write `data` at the next section boundary, padding with zeros.
fn write_padded(out: &mut File, at: &mut u64, data: &[u8]) -> Result<()> {
    let start = align(*at, SECTION_ALIGNMENT);
    out.write_all(&vec![0; (start - *at) as usize])?;
    out.write_all(data)?;
    *at = start + data.len() as u64;
    out.write_all(&vec![0; (align(*at, SECTION_ALIGNMENT) - *at) as usize])?;
    *at = align(*at, SECTION_ALIGNMENT);
    Ok(())
}

/// The TMD's own length, through its last content record.
fn tmd_len(data: &[u8]) -> Result<usize> {
    if data.len() < 4 {
        return Err(Error::Corrupt("TMD is too small".into()));
    }
    let fixed_len = tmd::fixed_len(tmd::sig_type(data))?;
    let fixed = data
        .get(..fixed_len)
        .ok_or_else(|| Error::Corrupt("TMD is too small".into()))?;
    let len = fixed_len + tmd::record_count(fixed)? * tmd::RECORD_SIZE;
    if data.len() < len {
        return Err(Error::Corrupt("TMD is too small".into()));
    }
    Ok(len)
}

/// The ticket's own length, through its content index.
fn ticket_len(data: &[u8]) -> Result<usize> {
    if data.len() < 4 {
        return Err(Error::Corrupt("ticket is too small".into()));
    }
    // The signature block's size includes the 0x40-byte issuer, which the
    // ticket's fixed part counts from.
    let index = tmd::signature_size(tmd::sig_type(data))? - 0x40 + TICKET_FIXED;
    let size = data
        .get(index + 4..index + 8)
        .ok_or_else(|| Error::Corrupt("ticket is too small".into()))?;
    let len = index + u32::from_be_bytes(size.try_into().unwrap()) as usize;
    if data.len() < len {
        return Err(Error::Corrupt("ticket is too small".into()));
    }
    Ok(len)
}

/// The certificates of the given sizes and signature types at the start of
/// `tail`, what follows a TMD or ticket served by the CDN.
fn certs<'a, const N: usize>(
    mut tail: &'a [u8],
    kinds: [(usize, u32); N],
    what: &str,
) -> Result<[&'a [u8]; N]> {
    let mut certs = [&[][..]; N];
    for (cert, (size, sig_type)) in certs.iter_mut().zip(kinds) {
        if tail.len() < size || tmd::sig_type(tail) != sig_type {
            return Err(Error::Corrupt(format!(
                "{what} carries no certificate chain"
            )));
        }
        (*cert, tail) = tail.split_at(size);
    }
    Ok(certs)
}

fn not_found(message: String) -> Error {
    Error::Io(io::Error::new(io::ErrorKind::NotFound, message))
}
