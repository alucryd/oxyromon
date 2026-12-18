// SPDX-License-Identifier: MIT OR Apache-2.0
//! A PS Vita game card's dump written as an ORE, as its DAT lists it: the
//! whole card as a BlackFin dumper writes it, its image alone, or its image
//! behind a PSV or VCI header. The dump is cut by the card's exFAT, an area
//! for each extent of each file and one for each stretch between them, so
//! that a file's first chunk starts with the file, as it does in the
//! game's other copies, its NoNpDrm folder's and its package's. With the
//! PS Vita keys and a header holding the card's secret, the game's files
//! are stored decrypted, each a `vita-pfs` area; otherwise they stay as the
//! card holds them.

use std::io::{BufReader, Read};

use super::vita_pfs::{Pfs, cart_secret, data_key};
use super::*;
use crate::vita::{card, exfat};
use crate::vita_pfs::{self, SECTOR};

/// A PSV or VCI header's size.
const HEADER: u64 = 512;

/// How much of an area is read at a time.
const CARD_WINDOW: u64 = 4 << 20;

/// The card model's error: a card that is not one is corrupt.
fn card_error(error: std::io::Error) -> Error {
    match error.kind() {
        std::io::ErrorKind::InvalidData => Error::Corrupt(error.to_string()),
        _ => Error::Io(error),
    }
}

/// Where the card's image starts in `input`, if it is a PS Vita game
/// card's dump: at 0, or behind a PSV or VCI header.
pub(super) fn card_offset(input: &Path) -> Option<u64> {
    let mut first = [0; HEADER as usize + 32];
    File::open(input).ok()?.read_exact(&mut first).ok()?;
    if first.starts_with(card::MAGIC) {
        Some(0)
    } else if (first.starts_with(b"PSV\0") || first.starts_with(b"VCI\0"))
        && first[HEADER as usize..].starts_with(card::MAGIC)
    {
        Some(HEADER)
    } else {
        None
    }
}

/// An area as planned: where it starts, how long it is, whether a file's.
pub(super) struct Cut {
    pub(super) start: u64,
    pub(super) len: u64,
    file: bool,
}

/// The bytes of `file`, of the exFAT starting at `start`: its extents, then
/// zeros past its valid bytes.
fn read_file(iso: &mut Iso, start: u64, file: &exfat::File) -> Result<Vec<u8>> {
    let mut bytes = vec![0; file.size as usize];
    let mut at = 0;
    for &(offset, len) in &file.extents {
        let len = (len as usize).min(bytes.len() - at);
        iso.read_at(start + offset, &mut bytes[at..at + len])?;
        at += len;
    }
    Ok(bytes)
}

/// The most bytes a card's license or PFS database is read in.
const MAX_DB: u64 = 64 << 20;

/// Each decrypted file's mask and length, by where the file starts in the
/// dump.
type Masks = HashMap<u64, ([u8; 16], u64)>;

/// The game's data key, and each of its files' masks by where the file
/// starts in the dump, if `header`, the dump's first 512 bytes, holds the
/// card's secret, the card holds a game's PFS and its license, and the
/// keys decrypt every file of the game the PFS does not leave plain:
/// `files` are each exFAT's, with where it starts. A game is decrypted
/// whole or not at all, so that its folder reads as a decrypted game's: one
/// file taking more than an extent, or that no table matches, and none is.
fn decryption(
    iso: &mut Iso,
    keys: &VitaKeys,
    header: &[u8],
    files: &[(u64, exfat::File)],
) -> Result<Option<(Key, Masks)>> {
    let Some(secret) = cart_secret(header) else {
        return Ok(None);
    };
    let find = |path: &dyn Fn(&str) -> bool| files.iter().find(|(_, file)| path(&file.path));
    let Some((start, files_db)) = find(&|path| {
        path.starts_with("app/")
            && path.ends_with("/sce_pfs/files.db")
            && path.matches('/').count() == 3
    }) else {
        return Ok(None);
    };
    let title = &files_db.path[..files_db.path.len() - "sce_pfs/files.db".len()];
    let license = format!("license/{title}");
    let Some((rif_start, rif)) = find(&|path| path.starts_with(&license) && path.ends_with(".rif"))
    else {
        return Ok(None);
    };
    let Some((unicv_start, unicv_db)) = find(&|path| path == format!("{title}sce_pfs/unicv.db"))
    else {
        return Ok(None);
    };
    // a license or database this large is no game's, and is not read whole
    if [rif, files_db, unicv_db]
        .iter()
        .any(|file| file.size > MAX_DB)
    {
        return Ok(None);
    }
    let key = data_key(keys, &secret, &read_file(iso, *rif_start, rif)?)?;
    let files_db = read_file(iso, *start, files_db)?;
    let unicv_db = read_file(iso, *unicv_start, unicv_db)?;
    let Some(pfs) = Pfs::open(keys, key, &files_db, &unicv_db)? else {
        return Ok(None);
    };
    let mut masks = HashMap::new();
    for (start, file) in files {
        let Some(path) = file.path.strip_prefix(title) else {
            // One PFS database cannot vouch for a second title in the tree.
            if file.path.starts_with("app/") {
                return Ok(None);
            }
            continue;
        };
        if path.starts_with("sce_pfs/") || file.size == 0 || pfs.is_plain(path) {
            continue;
        }
        if file.valid != file.size || file.extents.len() != 1 {
            return Ok(None);
        }
        let mut first = vec![0; file.size.min(SECTOR) as usize];
        iso.read_at(start + file.extents[0].0, &mut first)?;
        match pfs.mask(path, file.size, &first) {
            Some(mask) => masks.insert(start + file.extents[0].0, (mask, file.size)),
            None => return Ok(None),
        };
    }
    Ok(Some((pfs.key(), masks)))
}

/// The dump of `size` bytes cut at `bounds`, sorted, and around `extents`,
/// the files' as `(offset, length)` sorted by offset: an extent another
/// overlaps is cut to what it adds. More than `max` cuts, more than the
/// metadata holds, and it is cut at its bounds alone.
pub(super) fn cuts(size: u64, bounds: &[u64], extents: &[(u64, u64)], max: usize) -> Vec<Cut> {
    let cuts = cut_at(size, bounds, extents);
    match cuts.len() > max {
        true => cut_at(size, bounds, &[]),
        false => cuts,
    }
}

fn cut_at(size: u64, bounds: &[u64], extents: &[(u64, u64)]) -> Vec<Cut> {
    let mut cuts = Vec::new();
    let mut at = 0;
    // what lies between the files, cut at the bounds within it
    let between = |cuts: &mut Vec<Cut>, from: u64, to: u64| {
        let mut from = from;
        // the bounds are sorted: each one past `from` comes after the last
        for &bound in bounds.iter().filter(|&&bound| bound < to) {
            if bound <= from {
                continue;
            }
            cuts.push(Cut {
                start: from,
                len: bound - from,
                file: false,
            });
            from = bound;
        }
        if from < to {
            cuts.push(Cut {
                start: from,
                len: to - from,
                file: false,
            });
        }
    };
    for &(offset, len) in extents {
        let end = offset + len;
        if end <= at {
            continue;
        }
        let start = offset.max(at);
        between(&mut cuts, at, start);
        cuts.push(Cut {
            start,
            len: end - start,
            file: true,
        });
        at = end;
    }
    between(&mut cuts, at, size);
    cuts
}

/// Write the PS Vita game card dump at `input` to `part`.
pub(super) fn encode(
    input: &Path,
    part: &Path,
    options: &Options,
    store: Option<&mut StoreWriter>,
    progress: &mut dyn FnMut(u64),
) -> Result<Stats> {
    let offset = card_offset(input)
        .ok_or_else(|| Error::Unsupported("not a PS Vita game card's dump".into()))?;
    let mut iso = Iso::open(input)?;
    let size = iso.size();
    let mut sector = [0; 512];
    iso.read_at(offset, &mut sector)?;
    let header = card::parse(&sector).map_err(card_error)?;
    let image_end = offset + header.size;
    if image_end > size {
        return Err(Error::Corrupt(format!(
            "a dump of {size} bytes holding a card image of {}",
            header.size
        )));
    }
    let mut extents = Vec::new();
    let mut files = Vec::new();
    let mut reader = BufReader::new(File::open(input)?);
    for partition in header.exfat_partitions() {
        let start = offset + partition.offset;
        for file in exfat::files(&mut reader, start, partition.size).map_err(card_error)? {
            extents.extend(file.extents.iter().map(|&(at, len)| (start + at, len)));
            if partition.code == card::GAME_RO {
                files.push((start, file));
            }
        }
    }
    extents.sort_unstable();
    let mut first = vec![0; offset as usize];
    iso.read_at(0, &mut first)?;
    let (key, masks) = match &options.vita_keys {
        Some(keys) => match decryption(&mut iso, keys, &first, &files) {
            // PFS databases that don't parse are as good as none: stored as-is
            Err(Error::Corrupt(_)) => Default::default(),
            result => result?.unwrap_or_default(),
        },
        None => Default::default(),
    };
    let first_partition = header
        .partitions
        .iter()
        .map(|partition| offset + partition.offset)
        .min()
        .unwrap_or(image_end);
    let name = file_name(input);
    let cuts = cuts(
        size,
        &[offset, first_partition, image_end],
        &extents,
        area_budget(&name),
    );
    // each decrypted file an area of its own, from its start to its end, or
    // the game is stored as the card holds it: never in part
    let masks = match masks.iter().all(|(&start, &(_, len))| {
        cuts.iter()
            .any(|cut| cut.file && cut.start == start && cut.len == len)
    }) {
        true => masks,
        false => Masks::default(),
    };

    (|| {
        let mut encoder = Encoder::new(part, options, store)?;
        encoder.set_codec(options.codec)?;
        let mut hashes = Hashes::default();
        // a PSV or VCI dump's image, which the PSVgameSD DAT lists
        let mut image = (offset > 0).then(Hashes::default);
        let mut areas = Vec::new();
        let mut files = 0;
        let mut decrypted = 0;
        let mut buf = vec![0; CARD_WINDOW as usize];
        for cut in &cuts {
            let records = encoder.records;
            // a file only from its start: a cut of it is not decrypted
            let mask = masks
                .get(&cut.start)
                .filter(|_| cut.file)
                .map(|(mask, _)| mask);
            let mut segmenter = Segmenter::without_padding(cut.start);
            let mut at = 0;
            while at < cut.len {
                let length = (cut.len - at).min(CARD_WINDOW) as usize;
                let buf = &mut buf[..length];
                let from = cut.start + at;
                iso.read_at(from, buf)?;
                hashes.update(buf);
                if let Some(image) = &mut image {
                    let start = offset.saturating_sub(from).min(length as u64) as usize;
                    let end = image_end.saturating_sub(from).min(length as u64) as usize;
                    if start < end {
                        image.update(&buf[start..end]);
                    }
                }
                // a window is whole sectors but at the file's end: no
                // check is needed, decrypting and encrypting back being
                // one cipher's two ways
                if let Some(mask) = mask {
                    vita_pfs::decrypt(&key, mask, at / SECTOR, buf);
                }
                segmenter.feed(buf, at, None, &mut |run| encoder.push(run));
                encoder.flush(false)?;
                progress(length as u64);
                at += length as u64;
            }
            segmenter.finish(&mut |run| encoder.push(run));
            if cut.file {
                files += cut.len;
            }
            if mask.is_some() {
                decrypted += cut.len;
            }
            areas.push(Area {
                iv: mask.map(|mask| mask.to_vec()),
                len: cut.len,
                // the dump comes back under its name, a .psv, .vci or .img
                file: Some(name.clone()),
                kind: match mask {
                    Some(_) => AreaKind::VitaPfs,
                    None => AreaKind::Raw,
                },
                frame: None,
                start: cut.start,
                keyreq: None,
                records: encoder.records - records,
                sectors: None,
                title_key: mask.map(|_| key.to_vec()),
                codec: None,
                exceptions: Vec::new(),
                wiiu: None,
                period: None,
            });
        }

        let views = |view: &str, hashes: Hashes| {
            let Hashes {
                crc32,
                md5,
                sha1,
                blake3,
            } = hashes;
            let identity = |algo: &str, value: Vec<u8>| Identity {
                algo: algo.into(),
                view: view.into(),
                value,
            };
            [
                identity("blake3-256", blake3.finalize().as_bytes().to_vec()),
                identity("sha-1", sha1.finalize().to_vec()),
                identity("md5", md5.finalize().to_vec()),
                identity("crc-32", crc32.finalize().to_be_bytes().to_vec()),
            ]
        };
        let logical_hash: [u8; 32] = hashes.blake3.clone().finalize().into();
        let mut identity = views("logical", hashes).to_vec();
        if let Some(image) = image {
            identity.extend(views("image", image));
        }
        let mut ledger = vec![step("vita-files", Some(files))];
        let mut provenance = placeholder_provenance(options.codec);
        if decrypted > 0 {
            ledger.push(step("vita-decrypt", Some(decrypted)));
            provenance.decrypt_policy = Some(DecryptPolicy::StoredDecrypted);
        }
        ledger.push(step("zero", Some(encoder.zeros)));
        ledger.push(step("mincdc-dedup", Some(encoder.deduped)));
        let meta = Meta {
            media: Media {
                vita_decrypted: decrypted > 0,
                cue: None,
                sbi: None,
                ticket: None,
                size,
                areas,
                class: MEDIA_GAMECARD,
                platform: "vita".into(),
            },
            store: None,
            ledger,
            identity,
            provenance,
        };
        Ok(Stats {
            input_size: size,
            output_size: encoder.finish(meta, options, logical_hash)?,
        })
    })()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dump_is_cut_around_its_files_and_at_its_bounds() {
        let cuts: Vec<(u64, u64, bool)> = cuts(
            100,
            &[10, 20, 90],
            &[(30, 10), (35, 10), (50, 5)],
            usize::MAX,
        )
        .iter()
        .map(|cut| (cut.start, cut.len, cut.file))
        .collect();
        assert_eq!(
            cuts,
            [
                (0, 10, false),
                (10, 10, false),
                (20, 10, false),
                (30, 10, true),
                // the overlapping extent, cut to what it adds
                (40, 5, true),
                (45, 5, false),
                (50, 5, true),
                (55, 35, false),
                (90, 10, false),
            ]
        );
        // a bound at 0 or at the end cuts nothing
        assert_eq!(cuts_of(10, &[0, 10], &[]), [(0, 10, false)]);
        // more cuts than the metadata holds: the files are not cut apart
        assert_eq!(
            super::cuts(100, &[50], &[(10, 5), (30, 5)], 4)
                .iter()
                .map(|cut| (cut.start, cut.len))
                .collect::<Vec<_>>(),
            [(0, 50), (50, 50)]
        );
    }

    fn cuts_of(size: u64, bounds: &[u64], extents: &[(u64, u64)]) -> Vec<(u64, u64, bool)> {
        cuts(size, bounds, extents, usize::MAX)
            .iter()
            .map(|cut| (cut.start, cut.len, cut.file))
            .collect()
    }
}
