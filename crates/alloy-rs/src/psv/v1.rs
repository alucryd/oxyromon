//! PS Vita card builder v1. Keep each file in its own exFAT clusters,
//! including fragmented chains. Never treat a PFS title as plaintext.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};

use crate::delta::Index;
use crate::tree::{Data, Tree};
use crate::vita::{card, exfat};
use crate::{Error, Extent, Layout, Op, Recipe, Result, Sources};

pub const VERSION: u32 = 1;

struct Card {
    psv: bool,
    allocations: Vec<exfat::Allocation>,
    protected: BTreeSet<String>,
}

fn invalid(error: std::io::Error) -> Error {
    match error.kind() {
        std::io::ErrorKind::InvalidData => Error::Corrupt(error.to_string()),
        _ => Error::Io(error),
    }
}

fn read(sources: &mut Sources, input: usize, len: u64) -> Result<(Card, Tree)> {
    let mut sector = [0; 512];
    sources.read_input(input, 0, &mut sector)?;
    let psv = sector.starts_with(b"PSV\0");
    let offset = if psv || sector.starts_with(b"VCI\0") {
        sources.read_input(input, card::SECTOR, &mut sector)?;
        card::SECTOR
    } else {
        0
    };
    let header = card::parse(&sector).map_err(invalid)?;
    if offset + header.size > len {
        return Err(Error::Corrupt("truncated Vita card".into()));
    }
    let partitions: Vec<_> = header.exfat_partitions().collect();
    if partitions.is_empty() {
        return Err(Error::Unsupported("Vita card without exFAT".into()));
    }
    let mut tree = Tree::default();
    let mut allocations = Vec::new();
    for (i, partition) in partitions.iter().enumerate() {
        let start = offset + partition.offset;
        // Match psvrs --extract, including its names for multiple volumes.
        let prefix = match (partitions.len(), partition.mount()) {
            (1, _) => String::new(),
            (_, Some(mount)) => format!("{mount}/"),
            (_, None) => format!("partition{i}/"),
        };
        let files = exfat::allocations(&mut sources.inputs[input], start, partition.size)
            .map_err(invalid)?;
        for mut slot in files {
            let file = &mut slot.file;
            file.path.insert_str(0, &prefix);
            let entries = &slot.entries;
            if checksum(entries) != u16::from_le_bytes([entries[2], entries[3]]) {
                return Err(Error::Corrupt(format!(
                    "invalid exFAT entry checksum for {}",
                    file.path
                )));
            }
            if tree.files.contains_key(&file.path) {
                return Err(Error::Corrupt(format!("duplicate Vita path {}", file.path)));
            }
            let mut data = Layout::default();
            for &(at, len) in &file.extents {
                data.push(Extent::Input {
                    input,
                    offset: start + at,
                    len,
                });
            }
            data.push(Extent::Fill {
                byte: 0,
                len: file.size - file.valid,
            });
            tree.insert(file.path.clone(), Data::Patched(data))?;
            if input == 0 {
                slot.primary += start;
                slot.stream += start;
                for (offset, _) in &mut slot.runs {
                    *offset += start;
                }
                allocations.push(slot);
            }
        }
    }
    // A PFS database governs its parent directory, including siblings
    // of sce_pfs. Never source ciphertext as a plain donor either.
    // Each keeps its trailing slash, so app/T/ does not match app/TEST/.
    let protected = tree
        .dirs
        .iter()
        .filter_map(|dir| {
            let start = dir.rfind('/').map_or(0, |i| i + 1);
            dir[start..]
                .eq_ignore_ascii_case("sce_pfs")
                .then(|| dir[..start].to_owned())
        })
        .collect();
    Ok((
        Card {
            psv,
            allocations,
            protected,
        },
        tree,
    ))
}

impl Card {
    fn check(&self, path: &str) -> Result<()> {
        if self
            .protected
            .iter()
            .any(|title| path.starts_with(title) || title.starts_with(path) && path.ends_with('/'))
        {
            return Err(Error::Unsupported(format!(
                "Vita PFS edits are not supported: {path}"
            )));
        }
        Ok(())
    }
}

fn checksum(entries: &[u8]) -> u16 {
    entries[..2]
        .iter()
        .chain(&entries[4..])
        .fold(0u16, |sum, &byte| {
            sum.rotate_right(1).wrapping_add(byte as u16)
        })
}

fn bytes(data: &[u8]) -> Layout {
    Layout {
        extents: vec![Extent::Bytes(data.to_vec())],
    }
}

/// Rebuild the stream lengths and set checksum. The last cluster's slack,
/// and any uninitialised tail of an unchanged file, stay as dumped.
fn place(
    mut slot: exfat::Allocation,
    replacement: Option<&Data>,
    pieces: &mut Vec<(u64, Layout)>,
) -> Result<()> {
    let entries = &mut slot.entries;
    let (size, valid) = if let Some(data) = replacement {
        let size = data.len();
        if size.div_ceil(slot.cluster) != slot.file.size.div_ceil(slot.cluster) {
            return Err(Error::Unsupported(format!(
                "{} would change its exFAT cluster count",
                slot.file.path
            )));
        }
        let layout = data.layout();
        let index = Index::new(&layout);
        let mut pos = 0;
        for (start, capacity) in slot.runs {
            let n = capacity.min(size - pos);
            let mut piece = Layout::default();
            index.copy(&mut piece, pos, n)?;
            pieces.push((start, piece));
            pos += n;
        }
        (size, size)
    } else {
        (slot.file.size, slot.file.valid)
    };
    entries[40..48].copy_from_slice(&valid.to_le_bytes());
    entries[56..64].copy_from_slice(&size.to_le_bytes());
    let sum = checksum(entries);
    entries[2..4].copy_from_slice(&sum.to_le_bytes());
    pieces.push((slot.primary, bytes(&entries[..32])));
    pieces.push((slot.stream, bytes(&entries[32..64])));
    Ok(())
}

/// Each input's files.
pub(crate) fn trees(sources: &mut Sources, lens: &[u64]) -> Result<Vec<Tree>> {
    (lens.iter().enumerate())
        .map(|(i, &len)| Ok(read(sources, i, len)?.1))
        .collect()
}

pub fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    let mut cards = Vec::new();
    let mut trees = Vec::new();
    for (i, &len) in lens.iter().enumerate() {
        let (card, tree) = read(sources, i, len)?;
        cards.push(card);
        trees.push(tree);
    }
    for op in &recipe.ops {
        match op {
            Op::Take { path, from, to } => {
                cards[*from].check(path)?;
                cards[0].check(to)?;
            }
            Op::Delta { path, .. } | Op::Replace { path, .. } => cards[0].check(path)?,
            Op::Add { .. } | Op::Delete { .. } => {
                return Err(Error::Unsupported("adding or deleting Vita files".into()));
            }
            Op::Image { .. } => {}
        }
    }
    let edited = trees[0]
        .clone()
        .apply(recipe, &trees, |file, source| match source {
            Some(data) => {
                crate::delta::apply(sources, &data.layout(), file, progress).map(Data::Patched)
            }
            None => Ok(Data::Payload {
                file: file.to_owned(),
                len: sources.payload_len(file)?,
            }),
        })?;
    if edited.files.keys().ne(trees[0].files.keys()) || edited.dirs != trees[0].dirs {
        return Err(Error::Unsupported(
            "a Vita take must target existing paths".into(),
        ));
    }
    let base = cards.remove(0);
    let mut pieces = Vec::new();
    for slot in base.allocations {
        let path = &slot.file.path;
        let data = &edited.files[path];
        let replacement = (data != &trees[0].files[path]).then_some(data);
        place(slot, replacement, &mut pieces)?;
    }
    pieces.sort_unstable_by_key(|&(offset, _)| offset);
    let rehash = base.psv && edited != trees[0];
    let mut pos = if rehash { card::SECTOR } else { 0 };
    let mut body = Layout::default();
    let original = |offset, len| Extent::Input {
        input: 0,
        offset,
        len,
    };
    for (offset, piece) in pieces {
        if offset < pos || offset + piece.len() > lens[0] {
            return Err(Error::Corrupt(
                "overlapping or out-of-range Vita allocations".into(),
            ));
        }
        body.push(original(pos, offset - pos));
        pos = offset + piece.len();
        body.append(piece);
    }
    body.push(original(pos, lens[0] - pos));
    if !rehash {
        return Ok(body);
    }
    // PSVgameSD hashes everything after the header, even past the card image.
    let mut hash = Sha256::new();
    sources.stream(&body.extents, |buf| {
        hash.update(buf);
        progress(buf.len() as u64);
        Ok(())
    })?;
    let mut out = Layout::default();
    out.push(original(0, 0x40));
    out.push(Extent::Bytes(hash.finalize().to_vec()));
    out.push(original(0x60, card::SECTOR - 0x60));
    out.append(body);
    Ok(out)
}
