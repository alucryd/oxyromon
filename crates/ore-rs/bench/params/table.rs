// SPDX-License-Identifier: GPL-3.0-or-later
use crate::error::{Error, Result};
use crate::format::*;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

// Trusted benchmark objects only. Never resolve a named request into a carried key.
pub fn decode(bytes: &[u8]) -> Result<Meta> {
    let mut meta: Meta = from_cbor(bytes)?;
    let keys = std::mem::take(&mut meta.media.keys);
    for area in &mut meta.media.areas {
        if let Some(i) = area.k.take() {
            let (kind, key) = keys
                .get(i as usize)
                .ok_or_else(|| Error::Corrupt("index".into()))?;
            if !matches!(kind, AreaKind::Ctr | AreaKind::VitaPfs)
                || *kind != area.kind
                || area.title_key.is_some()
                || area.keyreq.is_some()
                || key.len() != 16
            {
                return Err(Error::Corrupt("parameter conflict".into()));
            }
            area.title_key = Some(key.to_vec());
        }
    }
    Ok(meta)
}

pub fn prepare(path: &Path, output: &Path) {
    let mut file = File::open(path).unwrap();
    let mut header = [0; HEADER_LEN];
    file.read_exact(&mut header).unwrap();
    let mut h = Header::read(&header).unwrap();
    assert!(h.flags_required & REQ_LIBRARY == 0);
    file.seek(SeekFrom::Start(h.meta_offset)).unwrap();
    assert!(h.meta_len as u64 <= META_MAX);
    let mut original = vec![0; h.meta_len as usize];
    file.read_exact(&mut original).unwrap();
    assert_eq!(h.meta_crc, crc32c::crc32c(&original));
    let mut meta: Meta = from_cbor(&original).unwrap();
    assert!(to_cbor(&meta) == original);
    assert!(matches!(meta.media.platform.as_str(), "vita" | "switch"));
    let mut names = meta.clone();
    let first = names.media.areas[0].file.clone().unwrap();
    for a in &mut names.media.areas[1..] {
        assert!(a.file.as_ref() == Some(&first));
        a.file = None;
    }
    let repeated = original.len() - to_cbor(&names).len();
    let mut counts = std::collections::HashMap::new();
    for a in &meta.media.areas {
        if let (AreaKind::Ctr | AreaKind::VitaPfs, Some(key)) = (a.kind, &a.title_key) {
            *counts.entry((a.kind as u8, key.clone())).or_insert(0) += 1;
        }
    }
    let mut refs = 0;
    let media = &mut meta.media;
    for a in &mut media.areas {
        let Some(key) = &a.title_key else { continue };
        if counts
            .get(&(a.kind as u8, key.clone()))
            .copied()
            .unwrap_or(0)
            < 2
        {
            continue;
        }
        let entry = (
            a.kind,
            serde_bytes::ByteBuf::from(a.title_key.take().unwrap()),
        );
        let index = media
            .keys
            .iter()
            .position(|k| k == &entry)
            .unwrap_or_else(|| {
                media.keys.push(entry);
                media.keys.len() - 1
            });
        a.k = Some(index as u32);
        refs += 1;
    }
    let bytes = to_cbor(&meta);
    assert!(to_cbor(&decode(&bytes).unwrap()) == original);
    println!(
        "areas={} encrypted={} keys={} shared={} refs={} repeated_name={} inline={} table={} free_inline={} free_table={}",
        meta.media.areas.len(),
        counts.values().sum::<usize>(),
        counts.len(),
        meta.media.keys.len(),
        refs,
        repeated,
        original.len(),
        bytes.len(),
        META_MAX - original.len() as u64,
        META_MAX - bytes.len() as u64
    );
    file.rewind().unwrap();
    let mut out = File::create(output).unwrap();
    h.meta_len = bytes.len() as u32;
    h.meta_crc = crc32c::crc32c(&bytes);
    std::io::copy(&mut file.take(h.meta_offset), &mut out).unwrap();
    out.write_all(&bytes).unwrap();
    out.rewind().unwrap();
    out.write_all(&h.write()).unwrap();
}
