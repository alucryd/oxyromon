//! A synthetic DS card, laid out as retail cards are: the header, the ARM9
//! binary and its footer, the overlay table and overlays, the ARM7 binary,
//! the FNT, the FAT, the banner, then the files, each region on 512 bytes,
//! `fill` between them and after, to the card's capacity. The files' data
//! goes in reverse ID order, as retail cards' needn't follow it.

/// Where the ARM9 binary starts, after the header.
pub const HEADER: usize = 0x4000;
const ALIGN: usize = 0x200;

fn put16(bytes: &mut [u8], at: usize, value: usize) {
    bytes[at..at + 2].copy_from_slice(&(value as u16).to_le_bytes());
}

fn put32(bytes: &mut [u8], at: usize, value: usize) {
    bytes[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

/// The CRC-16 of the header and banner.
pub fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFF;
    for &byte in bytes {
        crc ^= u16::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

fn key(name: &str) -> (String, String) {
    (name.to_ascii_lowercase(), name.to_string())
}

/// An FNT of `files`, paths under the root, in Nintendo's order, its files
/// numbered from `first`: each folder's files then its folders, by name,
/// letters lower-cased; folders and files numbered depth first. Returns it
/// and the paths by file ID.
fn fnt(files: &[&str], first: usize) -> (Vec<u8>, Vec<String>) {
    let mut dirs = vec![String::new()];
    for path in files {
        let mut at = String::new();
        for name in path
            .split('/')
            .rev()
            .skip(1)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            at = if at.is_empty() {
                name.to_string()
            } else {
                format!("{at}/{name}")
            };
            if !dirs.contains(&at) {
                dirs.push(at.clone());
            }
        }
    }
    let parent = |path: &str| path.rsplit_once('/').map_or("", |(p, _)| p).to_string();
    let base = |path: &str| path.rsplit_once('/').map_or(path, |(_, n)| n).to_string();
    let children = |dir: &str| {
        let mut subs: Vec<String> = dirs
            .iter()
            .filter(|d| !d.is_empty() && parent(d) == dir)
            .cloned()
            .collect();
        subs.sort_by_key(|d| key(&base(d)));
        let mut own: Vec<String> = files
            .iter()
            .filter(|f| parent(f) == dir)
            .map(|f| f.to_string())
            .collect();
        own.sort_by_key(|f| key(&base(f)));
        (own, subs)
    };
    let mut order = Vec::new();
    let mut stack = vec![String::new()];
    while let Some(dir) = stack.pop() {
        stack.extend(children(&dir).1.into_iter().rev());
        order.push(dir);
    }
    let id = |dir: &str| order.iter().position(|d| d == dir).unwrap();
    let mut ids = Vec::new();
    let mut tables = Vec::new();
    let mut firsts = Vec::new();
    for dir in &order {
        firsts.push(first + ids.len());
        let (own, subs) = children(dir);
        let mut table = Vec::new();
        for file in own {
            table.push(base(&file).len() as u8);
            table.extend_from_slice(base(&file).as_bytes());
            ids.push(file);
        }
        for sub in subs {
            table.push(0x80 | base(&sub).len() as u8);
            table.extend_from_slice(base(&sub).as_bytes());
            table.extend_from_slice(&(0xF000 | id(&sub) as u16).to_le_bytes());
        }
        table.push(0);
        tables.push(table);
    }
    let mut bytes = vec![0; 8 * order.len()];
    let mut at = bytes.len();
    for (i, dir) in order.iter().enumerate() {
        put32(&mut bytes, 8 * i, at);
        put16(&mut bytes, 8 * i + 4, firsts[i]);
        let up = if i == 0 {
            order.len()
        } else {
            0xF000 | id(&parent(dir))
        };
        put16(&mut bytes, 8 * i + 6, up);
        at += tables[i].len();
    }
    bytes.extend(tables.concat());
    (bytes, ids)
}

/// A card of `overlays` ARM9 overlays, of their file ID's byte, and `files`,
/// paths under NitroFS's root, `fill` between regions and after them; flagged
/// DSi-enhanced when `twl`, though with no DSi area.
pub fn card(overlays: usize, files: &[(&str, &[u8])], fill: u8, twl: bool) -> Vec<u8> {
    card_with(overlays, 0, 1, files, fill, twl)
}

/// [`card`], with `overlays7` ARM7 overlays too and a banner of `banner`'s
/// version.
pub fn card_with(
    overlays9: usize,
    overlays7: usize,
    banner: u16,
    files: &[(&str, &[u8])],
    fill: u8,
    twl: bool,
) -> Vec<u8> {
    let overlays = overlays9 + overlays7;
    let mut img = vec![0u8; HEADER];
    img[..12].copy_from_slice(b"ALLOY TEST  ");
    img[0xC..0x10].copy_from_slice(b"ATST");
    img[0x12] = if twl { 2 } else { 0 };
    put32(&mut img, 0x84, HEADER);
    put16(&mut img, 0x15C, 0xCF56);
    let align = |img: &mut Vec<u8>| {
        let len = img.len().next_multiple_of(ALIGN);
        img.resize(len, fill);
    };
    let region = |img: &mut Vec<u8>, bytes: &[u8]| {
        align(img);
        let at = img.len();
        img.extend_from_slice(bytes);
        at
    };

    let arm9 = region(&mut img, &[9; 0x123]);
    put32(&mut img, 0x20, arm9);
    put32(&mut img, 0x2C, 0x123);
    img.extend_from_slice(&0xDEC0_0621u32.to_le_bytes());
    img.extend_from_slice(&[0x55; 8]);
    let mut fat = vec![0; 8 * (overlays + files.len())];
    // an overlay table at `entry` of the overlays of file IDs `ids`
    let overlay_table =
        |img: &mut Vec<u8>, fat: &mut Vec<u8>, entry, ids: std::ops::Range<usize>| {
            if ids.is_empty() {
                return;
            }
            let mut table = vec![0; 32 * ids.len()];
            for (i, id) in ids.clone().enumerate() {
                put32(&mut table, 32 * i, i);
                put32(&mut table, 32 * i + 0x18, id);
            }
            let at = region(img, &table);
            put32(img, entry, at);
            put32(img, entry + 4, table.len());
            for id in ids {
                let at = region(img, &vec![id as u8; 0x80 + id]);
                put32(fat, 8 * id, at);
                put32(fat, 8 * id + 4, at + 0x80 + id);
            }
        };
    overlay_table(&mut img, &mut fat, 0x50, 0..overlays9);
    let arm7 = region(&mut img, &[7; 0x77]);
    put32(&mut img, 0x30, arm7);
    put32(&mut img, 0x3C, 0x77);
    overlay_table(&mut img, &mut fat, 0x58, overlays9..overlays);
    let paths: Vec<&str> = files.iter().map(|(path, _)| *path).collect();
    let (fnt, ids) = fnt(&paths, overlays);
    let at = region(&mut img, &fnt);
    put32(&mut img, 0x40, at);
    put32(&mut img, 0x44, fnt.len());
    let fat_at = region(&mut img, &fat);
    put32(&mut img, 0x48, fat_at);
    put32(&mut img, 0x4C, fat.len());
    let len = match banner {
        1 => 0x840,
        2 => 0x940,
        3 => 0xA40,
        0x103 => 0x23C0,
        _ => panic!("banner version {banner:#x}"),
    };
    let mut bytes = vec![0; len];
    put16(&mut bytes, 0, banner.into());
    let at = region(&mut img, &bytes);
    put32(&mut img, 0x68, at);

    // the files' data, the last ID first; an empty file points where the
    // next region starts, or at the end of the DS area
    let mut empty = Vec::new();
    for (i, path) in ids.iter().enumerate().rev() {
        let bytes = files.iter().find(|(p, _)| p == path).unwrap().1;
        let id = overlays + i;
        if bytes.is_empty() {
            empty.push(id);
            continue;
        }
        let at = region(&mut img, bytes);
        for id in empty.drain(..).chain([id]) {
            let len = if id == overlays + i { bytes.len() } else { 0 };
            put32(&mut fat, 8 * id, at);
            put32(&mut fat, 8 * id + 4, at + len);
        }
    }
    let used = img.len();
    for id in empty {
        put32(&mut fat, 8 * id, used);
        put32(&mut fat, 8 * id + 4, used);
    }
    img[fat_at..fat_at + fat.len()].copy_from_slice(&fat);
    put32(&mut img, 0x80, used);
    if twl {
        put32(&mut img, 0x210, used);
    }
    let mut capacity = 0;
    while 0x20000 << capacity < used {
        capacity += 1;
    }
    img[0x14] = capacity as u8;
    let crc = crc16(&img[..0x15E]);
    img[0x15E..0x160].copy_from_slice(&crc.to_le_bytes());
    img.resize(0x20000 << capacity, fill);
    img
}
