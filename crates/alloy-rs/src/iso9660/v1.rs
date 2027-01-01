//! ISO 9660 v1. Keep file LBAs whenever their original sectors suffice.
//! Unlisted sectors may hold game data, a UDF bridge or a second layer.
//! Never use a gap as free space. Append new and relocated data instead.

use std::collections::{BTreeMap, BTreeSet};

use crate::tree::{Data, Tree};
use crate::{Error, Extent, Layout, Recipe, Result, Sources};

pub const VERSION: u32 = 1;
const BLOCK: u64 = 2048;
const PVD: u64 = 16 * BLOCK;
const MAX_METADATA: usize = 64 << 20;
const MAX_PATH: usize = 1024;

fn bad(what: &str) -> Error {
    Error::Corrupt(format!("ISO 9660: {what}"))
}

fn both(bytes: &[u8], at: usize) -> Result<u32> {
    let le = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let be = u32::from_be_bytes(bytes[at + 4..at + 8].try_into().unwrap());
    if le != be {
        return Err(bad("inconsistent little- and big-endian fields"));
    }
    Ok(le)
}

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    bytes[at + 4..at + 8].copy_from_slice(&value.to_be_bytes());
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Span {
    lba: u32,
    size: u32,
}

impl Span {
    fn start(self) -> u64 {
        u64::from(self.lba) * BLOCK
    }
    fn end(self) -> u64 {
        (self.start() + u64::from(self.size)).next_multiple_of(BLOCK)
    }
    fn write(self, record: &mut [u8]) {
        put(record, 2, self.lba);
        put(record, 10, self.size);
    }
    fn read(record: &[u8], limit: u64) -> Result<Self> {
        if record.len() < 34 || record[32] == 0 || 33 + usize::from(record[32]) > record.len() {
            return Err(bad("short directory record"));
        }
        if record[1] != 0 || record[26] != 0 || record[27] != 0 || record[25] & 0x80 != 0 {
            return Err(Error::Unsupported(
                "extended, interleaved or multi-extent ISO record".into(),
            ));
        }
        let span = Self {
            lba: both(record, 2)?,
            size: both(record, 10)?,
        };
        if span.end() > limit || (span.size > 0 && span.lba < 18) {
            return Err(bad("extent outside the data area"));
        }
        Ok(span)
    }
}

struct Directory {
    bytes: Vec<u8>,
    // Offset and target of each record, including self and parent.
    records: Vec<(usize, String)>,
}

struct Disc {
    pvd: Vec<u8>,
    spans: BTreeMap<String, Span>,
    dirs: BTreeMap<String, Directory>,
    shared: BTreeSet<String>,
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap()
}

fn path_under(dir: &str, id: &[u8], folder: bool) -> Result<String> {
    let id = std::str::from_utf8(id).map_err(|_| bad("invalid file identifier"))?;
    let name = if folder {
        id
    } else {
        id.strip_suffix(";1").unwrap_or(id)
    };
    if matches!(name, "" | "." | "..")
        || name.contains(['/', '\\', '\0'])
        || dir.len() + name.len() + 1 > MAX_PATH
    {
        return Err(bad("invalid or overlong path"));
    }
    Ok(if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    })
}

fn read(sources: &mut Sources, input: usize, len: u64, platform: &str) -> Result<(Disc, Tree)> {
    if !len.is_multiple_of(BLOCK) || len / BLOCK > u32::MAX as u64 {
        return Err(bad("expected an ISO with 2048-byte sectors"));
    }
    let mut pvd = vec![0; BLOCK as usize];
    sources.read_input(input, PVD, &mut pvd)?;
    if &pvd[..7] != b"\x01CD001\x01" || pvd[128..132] != [0, 8, 8, 0] {
        return Err(bad(
            "expected a primary volume descriptor and 2048-byte blocks",
        ));
    }
    let limit = u64::from(both(&pvd, 80)?) * BLOCK;
    if limit > len || limit < 18 * BLOCK || pvd[156] != 34 || pvd[181] & 2 == 0 {
        return Err(bad("invalid volume or root"));
    }
    let root = Span::read(&pvd[156..190], limit)?;
    let mut spans = BTreeMap::from([(String::new(), root)]);
    let mut dirs = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut todo = vec![String::new()];
    let mut tree = Tree::default();
    let mut budget = MAX_METADATA;
    while let Some(path) = todo.pop() {
        let span = spans[&path];
        if span.size == 0 || !seen.insert(span.lba) {
            return Err(bad("empty or cyclic directory"));
        }
        budget = budget
            .checked_sub(span.size as usize)
            .ok_or_else(|| bad("directories too large"))?;
        let mut bytes = vec![0; span.size as usize];
        sources.read_input(input, span.start(), &mut bytes)?;
        let mut records = Vec::new();
        let mut at = 0;
        while at < bytes.len() {
            let n = bytes[at] as usize;
            if n == 0 {
                at = (at + 1).next_multiple_of(BLOCK as usize);
                continue;
            }
            if at + n > bytes.len() || at % BLOCK as usize + n > BLOCK as usize {
                return Err(bad("directory record crosses a boundary"));
            }
            let record = &bytes[at..at + n];
            let entry = Span::read(record, limit)?;
            let id = &record[33..33 + record[32] as usize];
            let folder = record[25] & 2 != 0;
            let target = match (records.len(), id) {
                (0, [0]) if folder && entry == span => path.clone(),
                (1, [1]) if folder && entry == spans[parent(&path)] => parent(&path).to_owned(),
                (0 | 1, _) | (_, [0] | [1]) => return Err(bad("invalid self or parent record")),
                _ => {
                    let child = path_under(&path, id, folder)?;
                    if spans.insert(child.clone(), entry).is_some() {
                        return Err(bad("duplicate path"));
                    }
                    if folder {
                        tree.dirs.insert(child.clone());
                        todo.push(child.clone());
                    } else {
                        tree.files.insert(
                            child.clone(),
                            Data::Input {
                                input,
                                offset: entry.start(),
                                len: entry.size.into(),
                            },
                        );
                    }
                    child
                }
            };
            budget = budget
                .checked_sub(target.len() + 64)
                .ok_or_else(|| bad("too many directory records"))?;
            records.push((at, target));
            at += n;
        }
        if records.len() < 2 || records[0].0 != 0 {
            return Err(bad("missing self or parent record"));
        }
        dirs.insert(path, Directory { bytes, records });
    }
    let file = |name: &str| tree.files.keys().find(|p| p.eq_ignore_ascii_case(name));
    match platform {
        "psp" if file("UMD_DATA.BIN").is_some() || file("PSP_GAME/PARAM.SFO").is_some() => {}
        "ps2" => {
            let path = file("SYSTEM.CNF")
                .ok_or_else(|| Error::WrongSource("expected PS2 SYSTEM.CNF".into()))?;
            let cnf = spans[path];
            let mut buf = vec![0; cnf.size.min(4096) as usize];
            sources.read_input(input, cnf.start(), &mut buf)?;
            if !buf.windows(5).any(|s| s == b"BOOT2") {
                return Err(bad("missing PS2 BOOT2 entry"));
            }
        }
        _ => return Err(Error::WrongSource(format!("expected a {platform} ISO"))),
    }

    // Reject metadata overlaps. File aliases can be read normally but
    // rewriting either one requires fresh sectors.
    let mut ranges = Vec::new();
    for (path, span) in &spans {
        if span.size != 0 {
            ranges.push((
                span.start(),
                span.end(),
                (!dirs.contains_key(path)).then_some(path),
            ));
        }
    }
    let table_size = both(&pvd, 132)? as u64;
    for at in [140, 144, 148, 152] {
        let field = pvd[at..at + 4].try_into().unwrap();
        let block = if at < 148 {
            u32::from_le_bytes(field)
        } else {
            u32::from_be_bytes(field)
        };
        if block == 0 || table_size == 0 {
            continue;
        }
        let start = block as u64 * BLOCK;
        if block < 18 || start + table_size > limit {
            return Err(bad("path table outside volume"));
        }
        ranges.push((start, (start + table_size).next_multiple_of(BLOCK), None));
    }
    ranges.sort_unstable();
    let mut shared = BTreeSet::new();
    let mut last = None;
    for (start, end, path) in ranges {
        if let Some((prev_end, prev)) = last
            && start < prev_end
        {
            let (Some(a), Some(b)) = (prev, path) else {
                return Err(bad("overlapping ISO metadata"));
            };
            shared.insert(String::clone(a));
            shared.insert(b.clone());
            if end <= prev_end {
                continue;
            }
        }
        last = Some((end, path));
    }
    Ok((
        Disc {
            pvd,
            spans,
            dirs,
            shared,
        },
        tree,
    ))
}

fn new_record(template: &[u8], path: &str, folder: bool, ps2: bool) -> Result<Vec<u8>> {
    let name = basename(path);
    if name.is_empty()
        || name.contains([';', '\\'])
        || !name.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
        || path.len() + 1 > MAX_PATH
    {
        return Err(Error::Recipe(format!("invalid new ISO name: {path}")));
    }
    let mut id = name.as_bytes().to_vec();
    if ps2 && !folder {
        id.extend_from_slice(b";1");
    }
    if id.len() > 207 {
        return Err(Error::Recipe(format!("ISO name too long: {name}")));
    }
    // A standard self entry is 34 bytes. Sony's discs also use a
    // 14-byte System Use area, with the XA attributes on PSP.
    let extra = if template.len() == 48 { 14 } else { 0 };
    let size = (33 + id.len()).next_multiple_of(2) + extra;
    let mut record = vec![0; size];
    record[..33].copy_from_slice(&template[..33]);
    record[0] = size as u8;
    record[25] = if folder { 2 } else { 0 };
    record[32] = id.len() as u8;
    record[33..33 + id.len()].copy_from_slice(&id);
    if extra != 0 {
        let system = &mut record[size - extra..];
        system.copy_from_slice(&template[34..]);
        if !folder && &system[6..8] == b"XA" {
            system[4] &= 0x7f;
        }
    }
    Ok(record)
}

impl Directory {
    fn push(&mut self, path: &str, record: &[u8]) {
        let at = self.bytes.len();
        if at % BLOCK as usize + record.len() > BLOCK as usize {
            self.bytes.resize(at.next_multiple_of(BLOCK as usize), 0);
        }
        self.records.push((self.bytes.len(), path.to_owned()));
        self.bytes.extend_from_slice(record);
    }

    /// Preserve the original order and padding unless membership changes.
    /// When repacking, sort by name and reuse each surviving record.
    fn edit(
        original: Option<Self>,
        path: &str,
        children: &[&str],
        tree: &Tree,
        template: &[u8],
        ps2: bool,
    ) -> Result<Self> {
        let mut existing = BTreeMap::new();
        let mut out = Self {
            bytes: vec![],
            records: vec![],
        };
        if let Some(old) = &original {
            let keep = |(at, child): &(usize, String)| {
                let folder = old.bytes[*at + 25] & 2 != 0;
                if folder {
                    tree.dirs.contains(child)
                } else {
                    tree.files.contains_key(child)
                }
            };
            if old.records.len() == children.len() + 2 && old.records[2..].iter().all(keep) {
                return Ok(original.unwrap());
            }
            for (i, (at, child)) in old.records.iter().enumerate() {
                let record = &old.bytes[*at..*at + old.bytes[*at] as usize];
                if i < 2 {
                    out.push(child, record);
                } else if keep(&old.records[i]) {
                    existing.insert(child.as_str(), record);
                }
            }
        } else {
            out.push(path, template);
            let mut up = template.to_vec();
            up[33] = 1;
            out.push(parent(path), &up);
        }
        for &child in children {
            if let Some(record) = existing.get(child) {
                out.push(child, record);
            } else {
                let record = new_record(template, child, tree.dirs.contains(child), ps2)?;
                out.push(child, &record);
            }
        }
        if !ps2 {
            out.bytes
                .resize(out.bytes.len().next_multiple_of(BLOCK as usize), 0);
        }
        Ok(out)
    }
}

/// Directory numbers are breadth first, siblings by identifier. Both
/// endiannesses use the same numbering and sector addresses.
fn tables(
    dirs: &BTreeMap<String, Directory>,
    spans: &BTreeMap<String, Span>,
) -> Result<[Vec<u8>; 2]> {
    if dirs.len() > u16::MAX as usize {
        return Err(Error::Unsupported("too many ISO directories".into()));
    }
    let mut queue = vec![("", 1u16)];
    let mut little = Vec::new();
    let mut big = Vec::new();
    for i in 0..dirs.len() {
        let (path, parent_id) = queue[i];
        let name = if path.is_empty() {
            &[0][..]
        } else {
            basename(path).as_bytes()
        };
        let lba = spans[path].lba;
        for (out, block, number) in [
            (&mut little, lba.to_le_bytes(), parent_id.to_le_bytes()),
            (&mut big, lba.to_be_bytes(), parent_id.to_be_bytes()),
        ] {
            out.extend([name.len() as u8, 0]);
            out.extend(block);
            out.extend(number);
            out.extend_from_slice(name);
            if name.len() % 2 == 1 {
                out.push(0);
            }
        }
        let mut children: Vec<_> = dirs[path].records[2..]
            .iter()
            .map(|(_, child)| child.as_str())
            .filter(|p| dirs.contains_key(*p))
            .collect();
        children.sort_unstable();
        queue.extend(children.into_iter().map(|p| (p, i as u16 + 1)));
    }
    Ok([little, big])
}

struct Output {
    original: u64,
    end: u64,
    writes: Vec<(u64, Layout)>,
}

impl Output {
    fn place(&mut self, size: u64, slot: Option<Span>) -> Result<Span> {
        let size = u32::try_from(size)
            .map_err(|_| Error::Unsupported("ISO file exceeds 32-bit size".into()))?;
        if let Some(old) = slot
            && u64::from(size) <= old.end() - old.start()
        {
            return Ok(Span { size, ..old });
        }
        let span = Span {
            lba: (self.end / BLOCK) as u32,
            size,
        };
        self.end = span.end();
        if self.end / BLOCK > u32::MAX as u64 {
            return Err(Error::Unsupported("ISO exceeds 32-bit LBA range".into()));
        }
        Ok(span)
    }

    fn bytes(&mut self, at: u64, data: Vec<u8>) {
        self.writes.push((
            at,
            Layout {
                extents: vec![Extent::Bytes(data)],
            },
        ));
    }

    fn finish(mut self) -> Result<Layout> {
        self.writes.sort_unstable_by_key(|&(at, _)| at);
        let mut layout = Layout::default();
        let mut pos = 0;
        self.writes.push((self.end, Layout::default()));
        for (at, data) in self.writes {
            if at < pos {
                return Err(bad("overlapping output ranges"));
            }
            if pos < self.original {
                let stop = at.min(self.original);
                layout.push(Extent::Input {
                    input: 0,
                    offset: pos,
                    len: stop - pos,
                });
                pos = stop;
            }
            layout.push(Extent::Fill {
                byte: 0,
                len: at - pos,
            });
            pos = at + data.len();
            layout.append(data);
        }
        Ok(layout)
    }
}

fn build(mut base: Disc, tree: Tree, len: u64, ps2: bool) -> Result<Layout> {
    let mut out = Output {
        original: len,
        end: len,
        writes: vec![],
    };
    let mut spans = BTreeMap::new();
    let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for path in tree.files.keys().chain(&tree.dirs) {
        children.entry(parent(path)).or_default().push(path);
    }
    for group in children.values_mut() {
        group.sort_unstable();
    }
    for (path, data) in &tree.files {
        let old = base
            .spans
            .get(path)
            .copied()
            .filter(|_| !base.dirs.contains_key(path));
        let unchanged = old.is_some_and(|s| {
            *data
                == Data::Input {
                    input: 0,
                    offset: s.start(),
                    len: s.size.into(),
                }
        });
        let span = out.place(
            data.len(),
            old.filter(|_| unchanged || !base.shared.contains(path)),
        )?;
        if !unchanged && !data.is_empty() {
            out.writes.push((span.start(), data.layout()));
        }
        spans.insert(path.clone(), span);
    }

    let root = &base.dirs[""].bytes;
    let template = root[..root[0] as usize].to_vec();
    let mut dirs = BTreeMap::new();
    let mut rebuild_tables = tree.dirs.len() + 1 != base.dirs.len();
    let mut budget = MAX_METADATA;
    for path in std::iter::once("").chain(tree.dirs.iter().map(String::as_str)) {
        let old = base.dirs.remove(path);
        let slot = old.as_ref().map(|_| base.spans[path]);
        let dir = Directory::edit(
            old,
            path,
            children.get(path).map_or(&[], Vec::as_slice),
            &tree,
            &template,
            ps2,
        )?;
        budget = budget
            .checked_sub(dir.bytes.len())
            .ok_or_else(|| bad("output directories too large"))?;
        let span = out.place(dir.bytes.len() as u64, slot)?;
        rebuild_tables |= slot.is_none_or(|s| s.lba != span.lba);
        spans.insert(path.to_owned(), span);
        dirs.insert(path.to_owned(), dir);
    }
    if rebuild_tables {
        let [little, big] = tables(&dirs, &spans)?;
        let size = little.len();
        put(&mut base.pvd, 132, size as u32);
        for at in [140, 144, 148, 152] {
            if matches!(at, 144 | 152) && base.pvd[at..at + 4] == [0; 4] {
                continue;
            }
            let span = out.place(size as u64, None)?;
            let (bytes, block) = if at < 148 {
                (&little, span.lba.to_le_bytes())
            } else {
                (&big, span.lba.to_be_bytes())
            };
            base.pvd[at..at + 4].copy_from_slice(&block);
            out.bytes(span.start(), bytes.clone());
        }
    }
    for (path, mut dir) in dirs {
        for (at, target) in dir.records {
            spans[&target].write(&mut dir.bytes[at..]);
        }
        out.bytes(spans[&path].start(), dir.bytes);
    }
    if out.end > len {
        if u64::from(both(&base.pvd, 80)?) * BLOCK != len {
            return Err(Error::Unsupported(
                "cannot grow an ISO with data beyond the primary volume".into(),
            ));
        }
        put(&mut base.pvd, 80, (out.end / BLOCK) as u32);
    }
    spans[""].write(&mut base.pvd[156..190]);
    out.bytes(PVD, base.pvd);
    out.finish()
}

/// Each input's files.
pub(crate) fn trees(sources: &mut Sources, lens: &[u64], platform: &str) -> Result<Vec<Tree>> {
    (lens.iter().enumerate())
        .map(|(i, &len)| Ok(read(sources, i, len, platform)?.1))
        .collect()
}

pub fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    let (base, tree) = read(sources, 0, lens[0], &recipe.platform)?;
    let mut trees = vec![tree];
    for (i, &len) in lens.iter().enumerate().skip(1) {
        trees.push(read(sources, i, len, &recipe.platform)?.1);
    }
    let tree = trees[0]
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
    build(base, tree, lens[0], recipe.platform == "ps2")
}
