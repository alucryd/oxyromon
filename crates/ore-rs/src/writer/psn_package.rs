// SPDX-License-Identifier: GPL-3.0-or-later
//! A PlayStation Network package written as an ORE: the PKG's header and
//! trailer raw, its data region decrypted with the retail key, a constant
//! of the format, so that what lies under the encryption compresses and
//! dedups, and encrypted back on read from wherever a read starts. The
//! license, a RAP, is a member beside it when there is one: the DAT lists
//! both, so both are hashed, matched and exported. The object carries no
//! key: its area names `ps3-pkg-retail`, which every reader resolves from
//! its built-in constants. A package of an unknown revision or type, a
//! debug one among them, is stored as served, still bit-exact, and says so
//! in `provenance.decrypt_policy`.

use super::*;
use crate::ps3::pkg::{self, Crypt};

/// How much of a region is read at a time.
const WINDOW: u64 = 4 << 20;

/// Whether `input` is a folder holding one PlayStation Network entry: a
/// single PKG, magic and all, its license beside it when it has one, and
/// nothing else.
pub fn is_psn_folder(input: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(input) else {
        return false;
    };
    let mut packages = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        if lower.ends_with(".pkg") {
            // which is the package the DAT's naming decides; that it is
            // one the magic says
            let file = match File::open(&path) {
                Ok(file) => file,
                Err(_) => return false,
            };
            let mut magic = [0; 4];
            if io::read_exact_at(&file, &mut magic, 0).is_err() || magic != pkg::MAGIC {
                return false;
            }
            packages += 1;
        } else if !lower.ends_with(".rap") {
            return false;
        }
    }
    packages == 1
}

/// The header of the package at `path`, from its first bytes: `None` when
/// they are too few or do not parse, which is an area stored raw.
fn header_of(path: &Path) -> Option<pkg::Header> {
    let file = File::open(path).ok()?;
    let mut head = [0; 0x80];
    io::read_exact_at(&file, &mut head, 0).ok()?;
    pkg::Header::parse(&head).ok()
}

/// Write the PlayStation Network entry in the folder `input`, a PKG and
/// its license when one is there, to `part`.
pub(super) fn encode_package(
    input: &Path,
    part: &Path,
    options: &Options,
    store: Option<&mut StoreWriter>,
    progress: &mut dyn FnMut(u64),
) -> Result<Stats> {
    // the order of the logical stream: the package first, the license
    // beside it as its second member, as 12 §Objects lays them out, and
    // any further file by its name
    let mut names = Vec::new();
    for entry in std::fs::read_dir(input)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    let package = names
        .iter()
        .position(|name| name.to_lowercase().ends_with(".pkg"))
        .ok_or_else(|| Error::Unsupported("a folder holding no package".into()))?;
    let pkg_name = names.remove(package);
    names.insert(0, pkg_name);
    let package = 0;
    let mut files = Vec::with_capacity(names.len());
    let mut size = 0;
    for name in &names {
        let file = File::open(input.join(name))?;
        let len = file.metadata()?.len();
        if len == 0 {
            return Err(Error::Unsupported(format!("an empty file: {name}")));
        }
        files.push((size, len, file));
        size += len;
    }
    let header = header_of(&input.join(&names[package]));
    if let Some(header) = &header
        && header.total_size != files[package].1
    {
        return Err(Error::Corrupt(format!(
            "a package of {} bytes, its header promising {}",
            files[package].1, header.total_size
        )));
    }
    // a package the retail key does not open, a debug one or one under
    // another key with a retail header, is stored as it is served: its
    // first item, decrypted, is what tells
    let opened = match &header {
        Some(header) if header.retail() => {
            let mut served = [0; 32];
            let served = &mut served[..header.data_size.min(32) as usize];
            io::read_exact_at(&files[package].2, served, header.data_offset)?;
            pkg::opens(header, &pkg::RETAIL_KEY, served)
        }
        _ => false,
    };
    let crypt = match &header {
        Some(header) if opened => Some(Crypt::new(&pkg::RETAIL_KEY, &header.iv)),
        _ => None,
    };

    (|| {
        let mut encoder = Encoder::new(part, options, store)?;
        encoder.set_codec(options.codec)?;
        let mut logical = Hashes::default();
        let mut areas = Vec::new();
        let mut identity = Vec::new();
        let mut decrypted = 0;
        let mut window = vec![0; WINDOW as usize];
        let mut served = vec![0; WINDOW as usize];
        let mut again = vec![0; WINDOW as usize];
        for (index, name) in names.iter().enumerate() {
            let (start, len, file) = &files[index];
            let (start, len) = (*start, *len);
            // the package is its header, its data region and its trailer;
            // the license, and a package kept as served, are one raw area
            let spans: Vec<(u64, AreaKind)> = match (&header, index == package, opened) {
                (Some(header), true, true) => vec![
                    (header.data_offset, AreaKind::Raw),
                    (header.data_size, AreaKind::Ctr),
                    (len - header.data_offset - header.data_size, AreaKind::Raw),
                ],
                _ => vec![(len, AreaKind::Raw)],
            };
            let mut fileh = Hashes::default();
            let mut at = 0;
            for (span, kind) in spans {
                if span == 0 {
                    at += span;
                    continue;
                }
                let records = encoder.records;
                let mut segmenter = Segmenter::without_padding(start + at);
                let mut done = 0;
                while done < span {
                    let length = (span - done).min(WINDOW) as usize;
                    let window = &mut window[..length];
                    // the file is read at its own offsets: `start` counts
                    // in the logical stream, `at + done` in the file
                    io::read_exact_at(file, window, at + done)?;
                    logical.update(window);
                    fileh.update(window);
                    if kind == AreaKind::Ctr {
                        // hashed as served, decrypted for storage, and
                        // encrypted back from the same offset: every round
                        // trip is checked before it is committed
                        let crypt = crypt.as_ref().unwrap();
                        served[..length].copy_from_slice(window);
                        crypt.crypt(done, window);
                        again[..length].copy_from_slice(window);
                        crypt.crypt(done, &mut again[..length]);
                        if again[..length] != served[..length] {
                            return Err(Error::Corrupt(format!(
                                "a package whose region does not survive the round trip at {}",
                                start + at + done
                            )));
                        }
                    }
                    segmenter.feed(window, done, None, &mut |run| encoder.push(run));
                    encoder.flush(false)?;
                    progress(length as u64);
                    done += length as u64;
                }
                segmenter.finish(&mut |run| encoder.push(run));
                if kind == AreaKind::Ctr {
                    decrypted += span;
                }
                areas.push(Area {
                    hash: None,
                    iv: match kind {
                        AreaKind::Ctr => Some(header.as_ref().unwrap().iv.to_vec()),
                        _ => None,
                    },
                    len: span,
                    file: Some(name.clone()),
                    kind,
                    frame: None,
                    start: start + at,
                    keyreq: match kind {
                        AreaKind::Ctr => Some(pkg::KEY_NAME.into()),
                        _ => None,
                    },
                    records: encoder.records - records,
                    sectors: None,
                    title_key: None,
                    codec: None,
                    exceptions: Vec::new(),
                    ncch: None,
                    wiiu: None,
                    period: None,
                });
                at += span;
            }
            let Hashes {
                crc32, md5, sha1, ..
            } = fileh;
            identity.extend(file_identity(name, crc32, md5, sha1));
        }

        let logical_hash: [u8; 32] = logical.blake3.finalize().into();
        identity.insert(
            0,
            Identity {
                algo: "blake3-256".into(),
                view: "logical".into(),
                value: logical_hash.to_vec(),
            },
        );
        let mut provenance = placeholder_provenance(options.codec);
        provenance.decrypt_policy = Some(match opened {
            true => DecryptPolicy::StoredDecrypted,
            false => DecryptPolicy::StoredEncrypted,
        });
        let meta = Meta {
            media: Media {
                cue: None,
                sbi: None,
                ticket: None,
                size,
                areas,
                class: MEDIA_PSN_PACKAGE,
                platform: "ps3".into(),
            },
            store: None,
            ledger: vec![
                step("psn-decrypt", Some(decrypted)),
                step("zero", Some(encoder.zeros)),
                step("mincdc-dedup", Some(encoder.deduped)),
            ],
            identity,
            provenance,
        };
        Ok(Stats {
            input_size: size,
            output_size: encoder.finish(meta, options, logical_hash)?,
        })
    })()
}
