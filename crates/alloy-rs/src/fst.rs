//! FST layout shared by GameCube and Wii v1. The FST stays where the
//! apploader expects it. Rebuild its entries even for an unmodified disc,
//! keeping the original name pool, file positions and intervening junk.

use std::collections::{BTreeMap, BTreeSet};

use encoding_rs::SHIFT_JIS;

use crate::tree::{Data, Tree};
use crate::{Error, Extent, Layout, Recipe, Result, Sources};

#[derive(Clone, Copy)]
pub(crate) enum Format {
    GameCube,
    Wii,
}

impl Format {
    fn unit(self) -> u64 {
        match self {
            Self::GameCube => 1,
            Self::Wii => 4,
        }
    }
}

const ROOT: &str = "files";
const ENTRY: usize = 12;
const DIRECTORY: u32 = 1 << 24;
const MAX_TABLE: usize = 16 << 20;
const MAX_ENTRIES: usize = 1 << 18;
const MAX_PATH: usize = 1024;

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

struct Disc {
    unit: u64,
    offset: u64,
    capacity: u32,
    fst: Vec<u8>,
    indices: BTreeMap<String, usize>,
}

fn corrupt(what: &str) -> Error {
    Error::Corrupt(format!("FST: {what}"))
}

fn read(sources: &mut Sources, input: usize, len: u64, format: Format) -> Result<(Disc, Tree)> {
    let mut header = [0; 0x440];
    sources.read_input(input, 0, &mut header)?;
    let unit = format.unit();
    let wii = word(&header, 0x18) == 0x5d1c9ea3;
    let valid = match format {
        Format::GameCube => !wii && word(&header, 0x1c) == 0xc2339f3d,
        Format::Wii => wii,
    };
    if !valid {
        return Err(Error::BadMagic {
            expected: match format {
                Format::GameCube => "GameCube disc",
                Format::Wii => "Wii data partition",
            }
            .into(),
            found: format!("{:08x} {:08x}", word(&header, 0x18), word(&header, 0x1c)),
        });
    }
    let offset = word(&header, 0x424) as u64 * unit;
    let size = usize::try_from(word(&header, 0x428) as u64 * unit)
        .map_err(|_| corrupt("table too large"))?;
    let capacity = word(&header, 0x42c);
    if !(ENTRY..=MAX_TABLE).contains(&size) || offset < 0x2460 || offset + size as u64 > len {
        return Err(corrupt("table outside the disc or too large"));
    }
    let mut fst = vec![0; size];
    sources.read_input(input, offset, &mut fst)?;
    let count = word(&fst, 8) as usize;
    if !(1..=MAX_ENTRIES).contains(&count)
        || count * ENTRY > size
        || word(&fst, 0) >> 24 != 1
        || word(&fst, 4) != 0
    {
        return Err(corrupt("invalid root"));
    }

    let names = &fst[count * ENTRY..];
    let mut tree = Tree::default();
    tree.dirs.insert(ROOT.into());
    let mut indices = BTreeMap::from([(ROOT.to_owned(), 0)]);
    // Each directory ends just before the entry at its third word.
    // A long prefix repeated by many short entries can expand far beyond
    // the table itself once every path is stored in full.
    let mut path_bytes = 0;
    let mut stack = vec![(ROOT.to_owned(), 0, count)];
    for i in 1..count {
        while stack.last().is_some_and(|d| d.2 == i) {
            stack.pop();
        }
        let (parent, id, end) = stack.last().expect("within root");
        let at = i * ENTRY;
        let tag = word(&fst, at);
        let start = (tag & 0xffffff) as usize;
        let bytes = names
            .get(start..names.len().min(start + MAX_PATH))
            .and_then(|b| b.iter().position(|&c| c == 0).map(|end| &b[..end]))
            .ok_or_else(|| corrupt("missing or unterminated name"))?;
        let name = SHIFT_JIS
            .decode_without_bom_handling_and_without_replacement(bytes)
            .ok_or_else(|| corrupt("invalid Shift JIS name"))?;
        if matches!(name.as_ref(), "" | "." | "..") || name.contains(['/', '\\']) {
            return Err(corrupt("invalid name"));
        }
        let path = format!("{parent}/{name}");
        path_bytes += path.len();
        if path.len() > MAX_PATH
            || path_bytes > MAX_TABLE
            || indices.insert(path.clone(), i).is_some()
        {
            return Err(corrupt("overlong or duplicate path"));
        }
        let a = word(&fst, at + 4);
        let b = word(&fst, at + 8);
        match tag >> 24 {
            1 if a == *id && (i + 1..=*end).contains(&(b as usize)) => {
                tree.dirs.insert(path.clone());
                stack.push((path, i as u32, b as usize));
            }
            0 if a as u64 * unit + b as u64 <= len => {
                tree.files.insert(
                    path,
                    Data::Input {
                        input,
                        offset: a as u64 * unit,
                        len: b as u64,
                    },
                );
            }
            _ => return Err(corrupt("invalid directory or file range")),
        }
    }

    // Only the space after the system files is available to the allocator.
    let dol = word(&header, 0x420) as u64 * unit;
    let mut app = [0; 0x20];
    sources.read_input(input, 0x2440, &mut app)?;
    let app_end = 0x2460 + word(&app, 0x14) as u64 + word(&app, 0x18) as u64;
    if app_end > offset || dol + 0x100 > offset {
        return Err(corrupt("system files past the FST"));
    }
    if dol != 0 {
        let mut sections = [0; 0x100];
        sources.read_input(input, dol, &mut sections)?;
        for at in (0..0x48).step_by(4) {
            let size = word(&sections, 0x90 + at) as u64;
            if size != 0 && dol + word(&sections, at) as u64 + size > offset {
                return Err(corrupt("DOL section past the FST"));
            }
        }
    }
    Ok((
        Disc {
            unit,
            offset,
            capacity,
            fst,
            indices,
        },
        tree,
    ))
}

struct File<'a> {
    path: &'a str,
    data: &'a Data,
    at: usize,
}

/// Keep siblings in disc order, then new ones by path. Number them in
/// preorder so an empty directory and a whole subtree both have an end ID.
fn table<'a>(base: &Disc, tree: &'a Tree) -> Result<(Vec<u8>, Vec<File<'a>>)> {
    let count = tree.files.len() + tree.dirs.len();
    if !tree.dirs.contains(ROOT) || count > MAX_ENTRIES {
        return Err(Error::Recipe(
            "missing files/ or too many FST entries".into(),
        ));
    }
    // `read` holds a disc to the same budget: past it, the output could not be
    // the base of another recipe.
    if tree
        .dirs
        .iter()
        .chain(tree.files.keys())
        .map(String::len)
        .sum::<usize>()
        > MAX_TABLE
    {
        return Err(Error::Unsupported("FST paths too large".into()));
    }
    let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut same = count == base.indices.len();
    for path in tree
        .dirs
        .iter()
        .chain(tree.files.keys())
        .filter(|p| *p != ROOT)
    {
        if !path.starts_with("files/") || path.len() > MAX_PATH {
            return Err(Error::Recipe(format!(
                "expected a path under files/: {path}"
            )));
        }
        same &= base.indices.contains_key(path);
        children
            .entry(path.rsplit_once('/').unwrap().0)
            .or_default()
            .push(path);
    }
    for paths in children.values_mut() {
        paths.sort_by_key(|p| (base.indices.get(*p).copied().unwrap_or(usize::MAX), *p));
    }

    let mut fst = vec![0; count * ENTRY];
    let mut files = Vec::new();
    let mut stack = vec![(ROOT, 0)];
    let mut dirs = Vec::new();
    let mut i = 0;
    while let Some((path, parent)) = stack.pop() {
        let at = i * ENTRY;
        while dirs.last().is_some_and(|&id| id > parent) {
            put(&mut fst, dirs.pop().unwrap() * ENTRY + 8, i as u32);
        }
        let name = if same {
            word(&base.fst, base.indices[path] * ENTRY) & 0xffffff
        } else if path == ROOT {
            0
        } else {
            let start = fst.len() - count * ENTRY;
            let name = path.rsplit_once('/').unwrap().1;
            let (bytes, _, bad) = SHIFT_JIS.encode(name);
            if bad || name.contains('\0') || SHIFT_JIS.decode(&bytes).0 != name {
                return Err(Error::Recipe(format!("invalid Shift JIS name: {name}")));
            }
            if fst.len() + bytes.len() + 1 > MAX_TABLE {
                return Err(Error::Unsupported("FST too large".into()));
            }
            fst.extend_from_slice(&bytes);
            fst.push(0);
            start as u32
        };
        if let Some(data) = tree.files.get(path) {
            put(&mut fst, at, name);
            files.push(File { path, data, at });
        } else {
            put(&mut fst, at, DIRECTORY | name);
            put(&mut fst, at + 4, parent as u32);
            put(&mut fst, at + 8, count as u32);
            dirs.push(i);
            if let Some(paths) = children.get(path) {
                stack.extend(paths.iter().rev().map(|&p| (p, i)));
            }
        }
        i += 1;
    }
    if same {
        fst.extend_from_slice(&base.fst[count * ENTRY..]);
    } else if count == 1 {
        fst.push(0);
    }
    Ok((fst, files))
}

/// Free intervals between retained files. Several paths can still refer to
/// the same bytes, even after replacing one of them.
fn gaps(mut used: Vec<(u64, u64)>, mut start: u64, len: u64) -> BTreeMap<u64, u64> {
    let mut free = BTreeMap::new();
    used.sort_unstable();
    for (offset, end) in used {
        if start < offset {
            free.insert(start, offset);
        }
        start = start.max(end);
    }
    if start < len {
        free.insert(start, len);
    }
    free
}

fn build(base: &Disc, original: &Tree, tree: &Tree, len: u64) -> Result<Layout> {
    let (mut fst, files) = table(base, tree)?;
    fst.resize(fst.len().next_multiple_of(base.unit as usize), 0);
    let end = base.offset + fst.len() as u64;
    if end > len || len > u32::MAX as u64 * base.unit {
        return Err(Error::Unsupported("disc or table too large".into()));
    }
    let mut used = Vec::new();
    let mut changed = Vec::new();
    for file in files {
        let size = u32::try_from(file.data.len())
            .map_err(|_| Error::Unsupported(format!("{} exceeds 4 GiB", file.path)))?;
        put(&mut fst, file.at + 8, size);
        if let Data::Input {
            input: 0, offset, ..
        } = *file.data
        {
            let stop = offset + size as u64;
            if size > 0 && offset < end && stop > base.offset {
                return Err(Error::Unsupported(format!("FST overlaps {}", file.path)));
            }
            put(&mut fst, file.at + 4, (offset / base.unit) as u32);
            if size > 0 {
                used.push((offset, stop));
            }
        } else {
            changed.push(file);
        }
    }

    let mut free = gaps(used, end, len);
    let mut writes = BTreeMap::new();
    let mut pending = Vec::new();
    for file in changed {
        let size = file.data.len();
        let offset = match original.files.get(file.path) {
            Some(&Data::Input { offset, .. }) => Some(offset),
            _ => None,
        };
        if size == 0 {
            // Nothing to place, but an offset of 0 would point at the header.
            put(
                &mut fst,
                file.at + 4,
                (offset.unwrap_or(end) / base.unit) as u32,
            );
            continue;
        }
        if let Some(offset) = offset
            && let Some((&start, &stop)) = free.range(..=offset).next_back()
            && offset + size <= stop
        {
            free.remove(&start);
            if start < offset {
                free.insert(start, offset);
            }
            if offset + size < stop {
                free.insert(offset + size, stop);
            }
            put(&mut fst, file.at + 4, (offset / base.unit) as u32);
            writes.insert(offset, file.data.layout());
        } else {
            pending.push(file);
        }
    }
    // Largest first, smallest fitting hole first. Keep moved files aligned
    // to disc sectors, including audio streams.
    let mut holes = BTreeSet::new();
    let add = |holes: &mut BTreeSet<_>, start: u64, stop: u64| {
        let aligned = start.next_multiple_of(0x8000);
        if aligned < stop {
            holes.insert((stop - aligned, aligned));
        }
    };
    for (start, stop) in free {
        add(&mut holes, start, stop);
    }
    pending.sort_by_key(|file| std::cmp::Reverse(file.data.len()));
    for file in pending {
        let size = file.data.len();
        let &(space, offset) = holes.range((size, 0)..).next().ok_or_else(|| {
            Error::Unsupported(format!("no aligned space for {} on the disc", file.path))
        })?;
        holes.remove(&(space, offset));
        add(&mut holes, offset + size, offset + space);
        put(&mut fst, file.at + 4, (offset / base.unit) as u32);
        writes.insert(offset, file.data.layout());
    }

    let size = (fst.len() as u64 / base.unit) as u32;
    let capacity = if fst.len() > base.fst.len() {
        base.capacity.max(size)
    } else {
        base.capacity
    };
    let mut layout = Layout::default();
    let range = |offset, len| Extent::Input {
        input: 0,
        offset,
        len,
    };
    layout.push(range(0, 0x428));
    layout.push(Extent::Bytes(
        [size.to_be_bytes(), capacity.to_be_bytes()].concat(),
    ));
    layout.push(range(0x430, base.offset - 0x430));
    layout.push(Extent::Bytes(fst));
    let mut cursor = end;
    for (offset, data) in writes {
        layout.push(range(cursor, offset - cursor));
        cursor = offset + data.len();
        layout.append(data);
    }
    layout.push(range(cursor, len - cursor));
    Ok(layout)
}

/// Build the base disc with the recipe's changes to its files.
pub(crate) fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
    format: Format,
) -> Result<Layout> {
    let (base, tree) = read(sources, 0, lens[0], format)?;
    let mut trees = vec![tree];
    for (input, &len) in lens.iter().enumerate().skip(1) {
        trees.push(read(sources, input, len, format)?.1);
    }
    let tree = trees[0]
        .clone()
        .apply(recipe, &trees, |file, source| match source {
            Some(data) => {
                crate::delta::apply(sources, &data.layout(), file, progress).map(Data::Patched)
            }
            None => Ok(Data::Payload {
                file: file.into(),
                len: sources.payload_len(file)?,
            }),
        })?;
    build(&base, &trees[0], &tree, lens[0])
}
