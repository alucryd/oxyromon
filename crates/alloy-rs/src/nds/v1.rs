//! The DS card builder, version 1. Frozen from the first oxyROMon release
//! that ships it: from then, a change to what it writes is a version 2
//! beside it, never an edit here. Until then it may still change, and the
//! recipes pinned to it with it.
//!
//! Retail cards differ in their padding and alignment, so it lays the card
//! out as its base is, rather than as a tool would anew:
//!
//! - **FNT**: rebuilt. In each folder its files, then its subfolders, each
//!   by name, ASCII letters lower-cased, then as they are; folders numbered
//!   depth first from the root, files numbered folder after folder in that
//!   order, after the overlays. Every retail card's FNT is this one.
//! - **FAT**: rebuilt, one entry per overlay and file, in ID order. An empty
//!   file points where the next region after its old place now starts, or
//!   at the end of the DS area.
//! - **Regions**: the header, binaries, overlay tables, FNT, FAT, banner and
//!   file data go in the base's order. A file keeps its data's place, or
//!   takes the place of its path's old data when no file still has it.
//!   Files that have neither go last, in ID order, and files with the same
//!   data share it. A region as long as the one whose place it takes keeps
//!   the bytes that followed that one; any other follows the one before on
//!   the next 512 bytes, the card's fill byte between.
//! - **Header**: its offsets, sizes, the DS area's size and its CRC are
//!   written again, its capacity grown when the card outgrows it. The
//!   secure area's CRC is left as it is.
//! - **After the DS area**: download play's signature, or the DSi area, is
//!   kept as it is, then the fill to the card's size, unless the base was
//!   trimmed. A DSi-enhanced card is only rebuilt unchanged: its digests
//!   and signature are not written again.

use std::collections::{BTreeMap, HashMap};

use super::{
    ARM7, ARM9, BANNER, Card, DATA_DIR, FOOTER, FOOTER_LEN, HEADER_CRC, OVERLAY_DIR, OVERLAYS7,
    OVERLAYS9, ROOT, Role, crc16, name_bytes, read_card,
};
use crate::layout::{Extent, Layout, Sources};
use crate::recipe::Recipe;
use crate::tree::{Data, Tree};
use crate::{Error, Result};

pub const VERSION: u32 = 1;

/// What a region following a changed one aligns to.
const ALIGN: u64 = 0x200;

fn put32(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

/// What an FNT entry sorts by.
fn order_key(name: &[u8]) -> (Vec<u8>, Vec<u8>) {
    (name.to_ascii_lowercase(), name.to_vec())
}

#[derive(Default)]
struct Folder<'a> {
    files: Vec<(Vec<u8>, &'a str, &'a Data)>,
    dirs: Vec<(Vec<u8>, &'a str)>,
}

/// Files by path, in ID order.
type Files<'a> = Vec<(&'a str, &'a Data)>;

/// The FNT of NitroFS, `tree` under `data/`, and its files in ID order,
/// the first numbered `first_file`.
fn fnt(tree: &Tree, first_file: u64) -> Result<(Vec<u8>, Files<'_>)> {
    let mut folders: BTreeMap<&str, Folder> = tree
        .dirs
        .iter()
        .map(|dir| (dir.as_str(), Folder::default()))
        .collect();
    for dir in tree.dirs.iter().filter(|dir| *dir != DATA_DIR) {
        let (parent, name) = dir.rsplit_once('/').expect("under data");
        let bytes = name_bytes(name)?;
        folders
            .get_mut(parent)
            .expect("made")
            .dirs
            .push((bytes, dir));
    }
    for (path, data) in &tree.files {
        let (parent, name) = path.rsplit_once('/').expect("under data");
        let bytes = name_bytes(name)?;
        let folder = folders.get_mut(parent).expect("made");
        folder.files.push((bytes, path, data));
    }
    for folder in folders.values_mut() {
        folder
            .files
            .sort_by_cached_key(|(name, ..)| order_key(name));
        folder.dirs.sort_by_cached_key(|(name, _)| order_key(name));
    }
    let mut order = Vec::new();
    let mut stack = vec![DATA_DIR];
    while let Some(dir) = stack.pop() {
        order.push(dir);
        stack.extend(folders[dir].dirs.iter().rev().map(|&(_, path)| path));
    }
    if order.len() > 0x1000 {
        return Err(Error::Unsupported(format!(
            "{} folders, of 4096 an FNT numbers",
            order.len()
        )));
    }
    let ids: HashMap<&str, u64> = order
        .iter()
        .enumerate()
        .map(|(i, &d)| (d, i as u64))
        .collect();

    let mut files = Vec::new();
    let mut firsts = Vec::new();
    let mut subtables = Vec::new();
    for &dir in &order {
        firsts.push(first_file + files.len() as u64);
        let folder = &folders[dir];
        let mut table = Vec::new();
        for (name, path, data) in &folder.files {
            table.push(name.len() as u8);
            table.extend_from_slice(name);
            files.push((*path, *data));
        }
        for (name, path) in &folder.dirs {
            table.push(0x80 | name.len() as u8);
            table.extend_from_slice(name);
            table.extend_from_slice(&(ROOT | ids[path] as u16).to_le_bytes());
        }
        table.push(0);
        subtables.push(table);
    }
    if first_file + files.len() as u64 > 0x10000 {
        return Err(Error::Unsupported("more files than FAT IDs".into()));
    }
    let mut bytes = Vec::new();
    let mut at = 8 * order.len();
    for (i, &dir) in order.iter().enumerate() {
        let parent = match dir.rsplit_once('/') {
            None => order.len() as u16,
            Some((parent, _)) => ROOT | ids[parent] as u16,
        };
        bytes.extend_from_slice(&(at as u32).to_le_bytes());
        bytes.extend_from_slice(&(firsts[i] as u16).to_le_bytes());
        bytes.extend_from_slice(&parent.to_le_bytes());
        at += subtables[i].len();
    }
    bytes.extend(subtables.concat());
    Ok((bytes, files))
}

/// What a region of the new card holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Content {
    /// The base's header, written again once the rest is placed.
    Header,
    Fnt(Vec<u8>),
    /// The FAT, of this many bytes, written once the files are placed.
    Fat(u64),
    Data(Data),
}

struct Piece {
    content: Content,
    len: u64,
    /// The base's region whose place it takes, if any.
    slot: Option<usize>,
}

/// Add a piece, in the place of the base's region `slot` if any.
fn place(
    pieces: &mut Vec<Piece>,
    by_slot: &mut HashMap<usize, usize>,
    content: Content,
    len: u64,
    slot: Option<usize>,
) -> usize {
    pieces.push(Piece { content, len, slot });
    if let Some(slot) = slot {
        by_slot.insert(slot, pieces.len() - 1);
    }
    pieces.len() - 1
}

/// Whether `data` ends with the ARM9 footer, which the header's ARM9 size
/// leaves out.
fn ends_with_footer(sources: &mut Sources, data: &Data) -> Result<bool> {
    // the ARM9 binary is small: stream it whole, whatever made it
    let mut tail = Vec::new();
    sources.stream(&data.layout().extents, |bytes| {
        tail.extend_from_slice(bytes);
        let excess = tail.len().saturating_sub(FOOTER_LEN as usize);
        tail.drain(..excess);
        Ok(())
    })?;
    Ok(tail.len() == FOOTER_LEN as usize && tail[..4] == FOOTER)
}

/// The files and overlays after the ops, their system files taken out.
struct Parts {
    system: Vec<(Role, Data)>,
    /// Each overlay and file in ID order: its data and where its path's
    /// data was on the base, if it was there.
    files: Vec<(Data, Option<(u64, u64)>)>,
    fnt: Vec<u8>,
}

fn parts(base: &Card, tree: &mut Tree) -> Result<Parts> {
    let mut system = Vec::new();
    for (role, path) in [
        (Role::Arm9, ARM9),
        (Role::Overlays9, OVERLAYS9),
        (Role::Arm7, ARM7),
        (Role::Overlays7, OVERLAYS7),
        (Role::Banner, BANNER),
    ] {
        match (base.region(role).is_some(), tree.files.remove(path)) {
            (true, Some(data)) if data.is_empty() => {
                return Err(Error::Unsupported(format!("\"{path}\": empty")));
            }
            (true, Some(data)) => system.push((role, data)),
            (true, None) => {
                return Err(Error::Unsupported(format!(
                    "\"{path}\" deleted: the card needs it"
                )));
            }
            (false, Some(_)) => {
                return Err(Error::Unsupported(format!(
                    "\"{path}\": the base card has none"
                )));
            }
            (false, None) => {}
        }
    }
    let mut files = Vec::new();
    for id in 0..base.first_file {
        let path = format!("{OVERLAY_DIR}/overlay_{id:04}.bin");
        let data = tree.files.remove(&path).ok_or_else(|| {
            Error::Unsupported(format!("\"{path}\" deleted: its overlay table names it"))
        })?;
        let (start, end) = base.fat[id as usize];
        files.push((data, Some((start, end - start))));
    }
    tree.dirs.remove(OVERLAY_DIR);
    tree.dirs.insert(DATA_DIR.into());
    let nitro = |path: &&String| path.starts_with("data/");
    if let Some(path) = (tree.files.keys().find(|path| !nitro(path))).or_else(|| {
        tree.dirs
            .iter()
            .filter(|dir| *dir != DATA_DIR)
            .find(|dir| !nitro(dir))
    }) {
        return Err(Error::Unsupported(format!(
            "\"{path}\": expected a system file, an overlay or a path under data/"
        )));
    }
    let tree: &Tree = tree;
    let (fnt, nitrofs) = fnt(tree, base.first_file)?;
    for (path, data) in nitrofs {
        let old = match base.tree.files.get(path) {
            Some(Data::Input { offset, len, .. }) => Some((*offset, *len)),
            _ => None,
        };
        files.push((data.clone(), old));
    }
    Ok(Parts { system, files, fnt })
}

/// Place the data of `files`, and give each one's piece. Files whose data is
/// still the base's keep its place, then files whose path's data is gone take
/// that place, then the rest go last. An empty file has no piece.
fn place_files(
    base: &Card,
    files: &[(Data, Option<(u64, u64)>)],
    pieces: &mut Vec<Piece>,
    by_slot: &mut HashMap<usize, usize>,
) -> Vec<Option<usize>> {
    let file_slots: HashMap<(u64, u64), usize> = base
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.role == Role::File)
        .map(|(i, r)| ((r.start, r.len), i))
        .collect();
    let mut by_data: HashMap<&Data, usize> = HashMap::new();
    let mut of_file: Vec<Option<usize>> = vec![None; files.len()];
    for (i, (data, _)) in files.iter().enumerate() {
        if let Data::Input {
            input: 0,
            offset,
            len,
        } = *data
            && let Some(&slot) = file_slots.get(&(offset, len))
        {
            let piece = match by_data.get(data) {
                Some(&piece) => piece,
                None => place(
                    pieces,
                    by_slot,
                    Content::Data(data.clone()),
                    len,
                    Some(slot),
                ),
            };
            by_data.insert(data, piece);
            of_file[i] = Some(piece);
        }
    }
    for (i, (data, old)) in files.iter().enumerate() {
        if of_file[i].is_some() || data.is_empty() {
            continue;
        }
        let piece = match by_data.get(data) {
            Some(&piece) => piece,
            None => {
                let slot = old
                    .and_then(|old| file_slots.get(&old).copied())
                    .filter(|slot| !by_slot.contains_key(slot));
                place(
                    pieces,
                    by_slot,
                    Content::Data(data.clone()),
                    data.len(),
                    slot,
                )
            }
        };
        by_data.insert(data, piece);
        of_file[i] = Some(piece);
    }
    of_file
}

/// The FAT of `files`, whose pieces `of_file` gives: `pieces` go in `order`,
/// each from its `starts`, up to `used`.
fn new_fat(
    base: &Card,
    files: &[(Data, Option<(u64, u64)>)],
    of_file: &[Option<usize>],
    pieces: &[Piece],
    order: &[usize],
    starts: &[u64],
    used: u64,
) -> Vec<u8> {
    // an empty file points where the first region after its old place is
    let after = |at: u64| {
        order
            .iter()
            .find(|&&p| {
                pieces[p]
                    .slot
                    .is_some_and(|slot| base.regions[slot].start >= at)
            })
            .map_or(used, |&p| starts[p])
    };
    let mut fat = Vec::with_capacity(8 * files.len());
    for (i, (_, old)) in files.iter().enumerate() {
        let (start, end) = match of_file[i] {
            Some(p) => (starts[p], starts[p] + pieces[p].len),
            None => {
                let at = old.map_or(used, |(start, _)| after(start));
                (at, at)
            }
        };
        fat.extend_from_slice(&(start as u32).to_le_bytes());
        fat.extend_from_slice(&(end as u32).to_le_bytes());
    }
    fat
}

/// The base's header with its `capacity`, the DS area's end `used` and where
/// `region` says each of its regions now starts and how long it is.
fn new_header(
    base: &Card,
    capacity: u8,
    used: u64,
    arm9_footer: bool,
    region: impl Fn(Role) -> Option<(u64, u64)>,
) -> Vec<u8> {
    let mut header = base.header.clone();
    header[0x14] = capacity;
    // where each role's start and length go
    for (role, at, len_at) in [
        (Role::Arm9, 0x20, Some(0x2C)),
        (Role::Arm7, 0x30, Some(0x3C)),
        (Role::Fnt, 0x40, Some(0x44)),
        (Role::Fat, 0x48, Some(0x4C)),
        (Role::Overlays9, 0x50, Some(0x54)),
        (Role::Overlays7, 0x58, Some(0x5C)),
        (Role::Banner, 0x68, None),
    ] {
        let Some((start, mut len)) = region(role) else {
            continue;
        };
        if role == Role::Arm9 && arm9_footer {
            len -= FOOTER_LEN;
        }
        put32(&mut header, at, start);
        if let Some(len_at) = len_at {
            put32(&mut header, len_at, len);
        }
    }
    put32(&mut header, 0x80, used);
    let crc = crc16(&header[..HEADER_CRC]);
    header[HEADER_CRC..HEADER_CRC + 2].copy_from_slice(&crc.to_le_bytes());
    header
}

/// Whether `piece` is what the base has in its place, `header` and `fat`
/// being the new card's.
fn is_kept(
    base: &Card,
    sources: &mut Sources,
    piece: &Piece,
    header: &[u8],
    fat: &[u8],
) -> Result<bool> {
    let Some(slot) = piece.slot else {
        return Ok(false);
    };
    let region = &base.regions[slot];
    Ok(match &piece.content {
        Content::Header => header == base.header,
        Content::Data(data) => {
            *data
                == Data::Input {
                    input: 0,
                    offset: region.start,
                    len: region.len,
                }
        }
        Content::Fnt(bytes) => *bytes == super::read(sources, 0, region.start, region.len)?,
        Content::Fat(_) => fat == super::read(sources, 0, region.start, region.len)?,
    })
}

/// The card `recipe` makes from `sources`, whose images are `lens` long.
/// `progress` called with the bytes a delta hashes.
pub fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    let cards: Vec<Card> = (0..recipe.inputs.len())
        .map(|i| read_card(sources, i, lens[i]))
        .collect::<Result<_>>()?;
    let trees: Vec<Tree> = cards.iter().map(|card| card.tree.clone()).collect();
    let mut tree = trees[0]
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
    let base = &cards[0];
    let Parts { system, files, fnt } = parts(base, &mut tree)?;
    if files.is_empty() {
        return Err(Error::Unsupported(
            "a card without files or overlays".into(),
        ));
    }
    let fat_len = 8 * files.len() as u64;

    let mut pieces: Vec<Piece> = Vec::new();
    let mut by_slot: HashMap<usize, usize> = HashMap::new();
    let role_slot = |role: Role| base.regions.iter().position(|r| r.role == role).unwrap();
    place(
        &mut pieces,
        &mut by_slot,
        Content::Header,
        base.header.len() as u64,
        Some(0),
    );
    for (role, data) in &system {
        let len = data.len();
        place(
            &mut pieces,
            &mut by_slot,
            Content::Data(data.clone()),
            len,
            Some(role_slot(*role)),
        );
    }
    let fnt_len = fnt.len() as u64;
    place(
        &mut pieces,
        &mut by_slot,
        Content::Fnt(fnt),
        fnt_len,
        Some(role_slot(Role::Fnt)),
    );
    place(
        &mut pieces,
        &mut by_slot,
        Content::Fat(fat_len),
        fat_len,
        Some(role_slot(Role::Fat)),
    );

    let of_file = place_files(base, &files, &mut pieces, &mut by_slot);
    let mut order: Vec<usize> = (0..base.regions.len())
        .filter_map(|slot| by_slot.get(&slot).copied())
        .collect();
    order.extend((0..pieces.len()).filter(|&p| pieces[p].slot.is_none()));

    // a region keeps the bytes after the one whose place it takes when it is
    // as long; the base's last is followed by the end of the DS area
    let last = base.regions.len() - 1;
    let kept_gap = |piece: &Piece| {
        piece
            .slot
            .map(|slot| &base.regions[slot])
            .filter(|region| region.len == piece.len)
            .map(|region| (region.start + region.len, region.gap))
    };
    let gap = |piece: &Piece, cursor: u64| match kept_gap(piece) {
        Some((at, len)) if piece.slot != Some(last) => Extent::Input {
            input: 0,
            offset: at,
            len,
        },
        _ => Extent::Fill {
            byte: base.fill,
            len: cursor.next_multiple_of(ALIGN) - cursor,
        },
    };
    let mut starts = vec![0; pieces.len()];
    let mut cursor = 0;
    for (n, &p) in order.iter().enumerate() {
        if n > 0 {
            cursor += gap(&pieces[order[n - 1]], cursor).len();
        }
        starts[p] = cursor;
        cursor += pieces[p].len;
    }
    let final_gap = order
        .last()
        .map(|&p| &pieces[p])
        .filter(|piece| piece.slot == Some(last))
        .and_then(kept_gap);
    if let Some((_, len)) = final_gap {
        cursor += len;
    }
    let used = cursor;

    let fat = new_fat(base, &files, &of_file, &pieces, &order, &starts, used);
    let tail = base.keep - base.used;
    let end = used + tail;
    if end > u32::MAX.into() {
        return Err(Error::Unsupported(format!(
            "{end} bytes, past what a DS header counts"
        )));
    }
    // the footer as the new ARM9 binary has it, not as the base's did
    let arm9_footer = match system.iter().find(|(role, _)| *role == Role::Arm9) {
        Some((_, data)) => ends_with_footer(sources, data)?,
        None => false,
    };
    let mut capacity = base.header[0x14];
    while 0x20000u64 << capacity < end {
        capacity += 1;
    }
    let header = new_header(base, capacity, used, arm9_footer, |role| {
        let slot = base.regions.iter().position(|r| r.role == role)?;
        let &p = by_slot.get(&slot)?;
        Some((starts[p], pieces[p].len))
    });

    if base.twl {
        let mut unchanged = order.len() == base.regions.len();
        for &p in &order {
            unchanged = unchanged && is_kept(base, sources, &pieces[p], &header, &fat)?;
        }
        if !unchanged {
            return Err(Error::Unsupported(
                "a DSi-enhanced card changed: its digests and signature are not rebuilt".into(),
            ));
        }
    }

    let mut layout = Layout::default();
    for (n, &p) in order.iter().enumerate() {
        if n > 0 {
            let cursor = layout.len();
            layout.push(gap(&pieces[order[n - 1]], cursor));
        }
        match &pieces[p].content {
            Content::Header => layout.push(Extent::Bytes(header.clone())),
            Content::Fnt(bytes) => layout.push(Extent::Bytes(bytes.clone())),
            Content::Fat(_) => layout.push(Extent::Bytes(fat.clone())),
            Content::Data(data) => layout.append(data.layout()),
        }
    }
    if let Some((at, len)) = final_gap {
        layout.push(Extent::Input {
            input: 0,
            offset: at,
            len,
        });
    }
    layout.push(Extent::Input {
        input: 0,
        offset: base.used,
        len: tail,
    });
    if base.len > base.keep {
        let size = if end <= base.len {
            base.len
        } else {
            0x20000 << capacity
        };
        layout.push(Extent::Fill {
            byte: base.fill,
            len: size - end,
        });
    }
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_with_letters_folded_to_lower_case() {
        let mut names = [
            b"b".to_vec(),
            b"A_1".to_vec(),
            b"a1".to_vec(),
            b"_z".to_vec(),
            b"B".to_vec(),
        ];
        names.sort_by_cached_key(|name| order_key(name));
        // `_` before the letters, an upper-case letter before its lower case
        assert_eq!(
            names,
            [
                b"_z".to_vec(),
                b"a1".to_vec(),
                b"A_1".to_vec(),
                b"B".to_vec(),
                b"b".to_vec()
            ]
        );
    }

    #[test]
    fn the_fnt_matches_one_written_by_hand() {
        let data = |offset| Data::Input {
            input: 0,
            offset,
            len: 1,
        };
        let tree = Tree {
            files: [
                ("data/b", data(0)),
                ("data/A", data(1)),
                ("data/d/x", data(2)),
            ]
            .into_iter()
            .map(|(path, data)| (path.to_string(), data))
            .collect(),
            dirs: ["data", "data/c", "data/d"].map(String::from).into(),
        };
        let (bytes, files) = fnt(&tree, 2).unwrap();
        #[rustfmt::skip]
        let want: &[u8] = &[
            // root: subtable at 24, first file 2, 3 folders
            24, 0, 0, 0, 2, 0, 3, 0,
            // c: subtable at 37, first file 4, parent the root
            37, 0, 0, 0, 4, 0, 0x00, 0xF0,
            // d: subtable at 38, first file 4, parent the root
            38, 0, 0, 0, 4, 0, 0x00, 0xF0,
            // root: its files, then its folders, `A` before `b`
            1, b'A', 1, b'b', 0x81, b'c', 0x01, 0xF0, 0x81, b'd', 0x02, 0xF0, 0,
            // c: empty
            0,
            // d
            1, b'x', 0,
        ];
        assert_eq!(bytes, want);
        let paths: Vec<&str> = files.iter().map(|(path, _)| *path).collect();
        assert_eq!(paths, ["data/A", "data/b", "data/d/x"]);
    }
}
