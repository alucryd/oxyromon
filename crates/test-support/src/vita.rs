//! A small synthetic PlayStation Vita game card: its header, an exFAT game
//! partition laid out as the console's, and a raw partition after it, with
//! the bytes unique to each card filled in. No real card is needed, nor
//! shipped.
//!
//! The partition takes 32 KiB clusters, as cards do and petra requires. Its
//! directories follow the FAT but the title's, flagged contiguous as a
//! card's are, and so is `eboot.bin`; `data.bin`
//! takes three clusters apart, `empty.txt` none, and `save.dat` holds 2000
//! bytes of its 6000, its clusters garbage past them.

pub const SECTOR: usize = 512;
pub const TITLE_ID: &str = "TEST00001";
pub const MAGIC: &[u8; 32] = b"Sony Computer Entertainment Inc.";
pub const UNIQUE: (usize, usize) = (0x1C00, 0x260);
pub const BLACKFIN: (usize, usize) = (0x2000, 0x400);
pub const BLACKFIN_MAGIC: &[u8; 16] = b"BlackFin GC Dump";

const CLUSTER: usize = 32768;
const CLUSTERS: usize = 16;
const PARTITION: usize = 0x8000;
const FAT_SECTOR: usize = 24;
const HEAP_SECTOR: usize = 64;
const VOLUME: usize = HEAP_SECTOR * SECTOR + CLUSTERS * CLUSTER;
const MEDIA: usize = 8 * SECTOR;
/// The image's size, as its header gives it.
pub const IMAGE: usize = PARTITION + VOLUME + MEDIA;
/// What a dump of the whole card holds past the image.
pub const FOOTER: usize = 16 * SECTOR;

/// The card's image and its files.
pub struct Card {
    /// The image, as the card's header bounds it, with no dumper's header.
    pub img: Vec<u8>,
    /// Each file by its path in the game partition, and its contents.
    pub files: Vec<(String, Vec<u8>)>,
}

/// `length` bytes of noise, which neither compress nor chunk alike
/// wherever they lie, as a card's encrypted files.
fn bytes(seed: u8, length: usize) -> Vec<u8> {
    let mut x = (seed as u32 + 1).wrapping_mul(2_654_435_761);
    (0..length)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

struct Volume {
    bytes: Vec<u8>,
    fat: Vec<u32>,
}

impl Volume {
    fn cluster(&mut self, cluster: u32) -> &mut [u8] {
        let at = HEAP_SECTOR * SECTOR + (cluster as usize - 2) * CLUSTER;
        &mut self.bytes[at..at + CLUSTER]
    }

    /// Write `data` across `clusters`, chaining them in the FAT unless
    /// `contiguous`.
    fn write(&mut self, clusters: &[u32], data: &[u8], contiguous: bool) {
        for (i, &cluster) in clusters.iter().enumerate() {
            let chunk = &data[(i * CLUSTER).min(data.len())..((i + 1) * CLUSTER).min(data.len())];
            self.cluster(cluster)[..chunk.len()].copy_from_slice(chunk);
            if !contiguous {
                self.fat[cluster as usize] = clusters.get(i + 1).copied().unwrap_or(0xFFFF_FFFF);
            }
        }
    }
}

/// The entry set of a file or directory: its file entry, its stream and its
/// name, with the set's checksum.
fn entry_set(
    name: &str,
    directory: bool,
    contiguous: bool,
    valid: u64,
    first: u32,
    size: u64,
) -> Vec<u8> {
    let name: Vec<u16> = name.encode_utf16().collect();
    let names = name.len().div_ceil(15);
    let mut set = vec![0u8; 32 * (2 + names)];
    set[0] = 0x85;
    set[1] = (1 + names) as u8;
    set[4..6].copy_from_slice(&(if directory { 0x10u16 } else { 0x20 }).to_le_bytes());
    let stream = &mut set[32..64];
    stream[0] = 0xC0;
    stream[1] = 0x01 | if contiguous { 0x02 } else { 0 };
    stream[3] = name.len() as u8;
    stream[8..16].copy_from_slice(&valid.to_le_bytes());
    stream[0x14..0x18].copy_from_slice(&first.to_le_bytes());
    stream[0x18..0x20].copy_from_slice(&size.to_le_bytes());
    for (i, chunk) in name.chunks(15).enumerate() {
        let entry = &mut set[64 + 32 * i..96 + 32 * i];
        entry[0] = 0xC1;
        for (j, unit) in chunk.iter().enumerate() {
            entry[2 + 2 * j..4 + 2 * j].copy_from_slice(&unit.to_le_bytes());
        }
    }
    let mut checksum: u16 = 0;
    for (i, byte) in set.iter().enumerate() {
        if i != 2 && i != 3 {
            checksum = checksum.rotate_right(1).wrapping_add(*byte as u16);
        }
    }
    set[2..4].copy_from_slice(&checksum.to_le_bytes());
    set
}

/// The card.
pub fn card() -> Card {
    let mut volume = Volume {
        bytes: vec![0; VOLUME],
        fat: vec![0; CLUSTERS + 2],
    };
    volume.fat[0] = 0xFFFF_FFF8;
    volume.fat[1] = 0xFFFF_FFFF;
    let mut files = vec![];
    let title = format!("app/{TITLE_ID}");
    let license = format!("license/app/{TITLE_ID}");

    // the files, each in its clusters
    let eboot = bytes(1, 40000);
    volume.write(&[6, 7], &eboot, true);
    files.push((format!("{title}/eboot.bin"), eboot.clone()));
    let data = bytes(2, 70000);
    volume.write(&[9, 11, 13], &data, false);
    files.push((format!("{title}/data.bin"), data.clone()));
    files.push((format!("{title}/empty.txt"), vec![]));
    let mut save = bytes(3, 6000);
    volume.write(&[16], &save, false);
    save[2000..].fill(0);
    files.push((format!("{title}/save.dat"), save));
    let param = bytes(4, 300);
    volume.write(&[10], &param, false);
    files.push((format!("{title}/sce_sys/param.sfo"), param.clone()));
    let rif = bytes(5, 512);
    volume.write(&[15], &rif, false);
    files.push((
        format!("{license}/6488b73b912a753a492e2714e9b38bc7.rif"),
        rif.clone(),
    ));

    // the directories, each a cluster chained in the FAT
    let directories: [(u32, Vec<Vec<u8>>); 7] = [
        (
            2,
            vec![
                entry_set("app", true, false, CLUSTER as u64, 3, CLUSTER as u64),
                entry_set("license", true, false, CLUSTER as u64, 4, CLUSTER as u64),
            ],
        ),
        (
            3,
            vec![entry_set(
                TITLE_ID,
                true,
                true,
                CLUSTER as u64,
                5,
                CLUSTER as u64,
            )],
        ),
        (
            5,
            vec![
                entry_set("eboot.bin", false, true, 40000, 6, 40000),
                entry_set("sce_sys", true, false, CLUSTER as u64, 8, CLUSTER as u64),
                entry_set("data.bin", false, false, 70000, 9, 70000),
                entry_set("empty.txt", false, false, 0, 0, 0),
                entry_set("save.dat", false, false, 2000, 16, 6000),
            ],
        ),
        (8, vec![entry_set("param.sfo", false, false, 300, 10, 300)]),
        (
            4,
            vec![entry_set(
                "app",
                true,
                false,
                CLUSTER as u64,
                12,
                CLUSTER as u64,
            )],
        ),
        (
            12,
            vec![entry_set(
                TITLE_ID,
                true,
                false,
                CLUSTER as u64,
                14,
                CLUSTER as u64,
            )],
        ),
        (
            14,
            vec![entry_set(
                "6488b73b912a753a492e2714e9b38bc7.rif",
                false,
                false,
                512,
                15,
                512,
            )],
        ),
    ];
    for (cluster, entries) in directories {
        let entries = entries.concat();
        // the title's directory flagged contiguous, as a card's are, its FAT
        // entry left free
        volume.write(&[cluster], &entries, cluster == 5);
    }

    Card {
        img: image(volume, CLUSTERS),
        files,
    }
}

/// A card whose game partition holds `files` alone, each by its path, in
/// clusters of its own, contiguous, every directory a cluster: for a test
/// needing files of its own, such as a game's PFS.
pub fn game_card(files: &[(String, Vec<u8>)]) -> Card {
    // every directory by its path, the root's empty: its cluster, entries
    let mut directories: Vec<(String, u32, Vec<Vec<u8>>)> = vec![(String::new(), 2, vec![])];
    let mut data = vec![];
    let mut next = 3u32;
    for (path, bytes) in files {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut parent = String::new();
        for part in dir.split('/').filter(|part| !part.is_empty()) {
            let here = match parent.is_empty() {
                true => part.to_string(),
                false => format!("{parent}/{part}"),
            };
            if !directories.iter().any(|(path, ..)| *path == here) {
                let entry = entry_set(part, true, true, CLUSTER as u64, next, CLUSTER as u64);
                let listing = directories.iter_mut().find(|(path, ..)| *path == parent);
                listing.unwrap().2.push(entry);
                directories.push((here.clone(), next, vec![]));
                next += 1;
            }
            parent = here;
        }
        let count = bytes.len().div_ceil(CLUSTER) as u32;
        let first = if count == 0 { 0 } else { next };
        let size = bytes.len() as u64;
        let entry = entry_set(name, false, true, size, first, size);
        let listing = directories.iter_mut().find(|(path, ..)| *path == parent);
        listing.unwrap().2.push(entry);
        if count > 0 {
            data.push((first, bytes));
        }
        next += count;
    }
    let count = next as usize - 2;
    let mut volume = Volume {
        bytes: vec![0; HEAP_SECTOR * SECTOR + count * CLUSTER],
        fat: vec![0; count + 2],
    };
    volume.fat[0] = 0xFFFF_FFF8;
    volume.fat[1] = 0xFFFF_FFFF;
    for (first, bytes) in data {
        let span: Vec<u32> = (first..first + bytes.len().div_ceil(CLUSTER) as u32).collect();
        volume.write(&span, bytes, true);
    }
    // the root follows its FAT entry, the others are flagged contiguous
    for (path, cluster, entries) in &directories {
        volume.write(&[*cluster], &entries.concat(), !path.is_empty());
    }
    Card {
        img: image(volume, count),
        files: files.to_vec(),
    }
}

/// The volume's boot sector and FAT written, and the image around it: its
/// header, the bytes unique to the card, the partitions.
fn image(mut volume: Volume, clusters: usize) -> Vec<u8> {
    let volume_size = volume.bytes.len();
    let image_size = PARTITION + volume_size + MEDIA;
    let boot = &mut volume.bytes[..SECTOR];
    boot[..3].copy_from_slice(&[0xEB, 0x76, 0x90]);
    boot[3..11].copy_from_slice(b"EXFAT   ");
    boot[0x48..0x50].copy_from_slice(&((volume_size / SECTOR) as u64).to_le_bytes());
    boot[0x50..0x54].copy_from_slice(&(FAT_SECTOR as u32).to_le_bytes());
    boot[0x54..0x58].copy_from_slice(&1u32.to_le_bytes());
    boot[0x58..0x5C].copy_from_slice(&(HEAP_SECTOR as u32).to_le_bytes());
    boot[0x5C..0x60].copy_from_slice(&(clusters as u32).to_le_bytes());
    boot[0x60..0x64].copy_from_slice(&2u32.to_le_bytes());
    boot[0x68..0x6A].copy_from_slice(&0x0100u16.to_le_bytes());
    boot[0x6C] = 9;
    boot[0x6D] = 6;
    boot[0x6E] = 1;
    boot[0x1FE..].copy_from_slice(&[0x55, 0xAA]);
    let fat: Vec<u8> = volume
        .fat
        .iter()
        .flat_map(|entry| entry.to_le_bytes())
        .collect();
    volume.bytes[FAT_SECTOR * SECTOR..FAT_SECTOR * SECTOR + fat.len()].copy_from_slice(&fat);

    // the image: its header, the bytes unique to the card, the partitions
    let mut img = vec![0u8; image_size];
    img[..32].copy_from_slice(MAGIC);
    img[0x20..0x24].copy_from_slice(&3u32.to_le_bytes());
    img[0x24..0x28].copy_from_slice(&((image_size / SECTOR) as u32).to_le_bytes());
    let mut entry = |i: usize, offset: usize, size: usize, code: u8, file_system: u8| {
        let at = 0x50 + i * 0x11;
        img[at..at + 4].copy_from_slice(&((offset / SECTOR) as u32).to_le_bytes());
        img[at + 4..at + 8].copy_from_slice(&((size / SECTOR) as u32).to_le_bytes());
        img[at + 8] = code;
        img[at + 9] = file_system;
        img[at + 10] = 1;
    };
    entry(0, PARTITION, volume_size, 0x09, 0x07);
    entry(1, PARTITION + volume_size, MEDIA, 0x0D, 0xDA);
    img[0x1FE..0x200].copy_from_slice(&[0x55, 0xAA]);
    img[UNIQUE.0..UNIQUE.0 + UNIQUE.1].copy_from_slice(&bytes(6, UNIQUE.1));
    img[PARTITION..PARTITION + volume_size].copy_from_slice(&volume.bytes);
    img[PARTITION + volume_size] = 0x01;
    img
}

/// The card as a BlackFin dumper writes it: the whole card, its chip's
/// record at [`BLACKFIN`], and what lies past the image.
pub fn blackfin(img: &[u8]) -> Vec<u8> {
    let mut dump = img.to_vec();
    dump[BLACKFIN.0..BLACKFIN.0 + 16].copy_from_slice(BLACKFIN_MAGIC);
    dump[BLACKFIN.0 + 16..BLACKFIN.0 + 64].copy_from_slice(&bytes(7, 48));
    dump.extend(vec![0u8; FOOTER]);
    dump
}

/// The card behind a 512-byte dumper's header, `PSV\0` as PSVgameSD writes
/// it or `VCI\0`.
pub fn psv(img: &[u8], magic: &[u8; 4]) -> Vec<u8> {
    let mut dump = magic.to_vec();
    dump.extend(bytes(8, SECTOR - 4));
    dump.extend_from_slice(img);
    dump
}

/// The card behind a VCI header as its dumper fills it: version 1, the size
/// of what follows, then the card's 64 keys, here made up. A real dump runs
/// past the image to the card's whole size, here `tail` zeros.
pub fn vci(img: &[u8], tail: usize) -> Vec<u8> {
    let mut dump = vec![0u8; SECTOR];
    dump[..4].copy_from_slice(b"VCI\0");
    dump[4..8].copy_from_slice(&1u32.to_le_bytes());
    dump[8..12].copy_from_slice(&((img.len() + tail) as u32).to_le_bytes());
    dump[0x10..0x50].copy_from_slice(&bytes(9, 64));
    dump.extend_from_slice(img);
    dump.extend(vec![0u8; tail]);
    dump
}

/// A `param.sfo` as a card's game has it, a PSF of UTF-8 entries, `TITLE`
/// among them when `title` is given.
pub fn param_sfo(title: Option<&str>) -> Vec<u8> {
    let mut entries = vec![
        ("APP_VER", "01.00"),
        ("CATEGORY", "gd"),
        ("TITLE_ID", TITLE_ID),
    ];
    entries.extend(title.map(|title| ("TITLE", title)));
    let (mut keys, mut values, mut table) = (vec![], vec![], vec![]);
    for (key, value) in entries {
        let value = [value.as_bytes(), &[0]].concat();
        let room = value.len().next_multiple_of(4);
        table.extend((keys.len() as u16).to_le_bytes());
        table.extend(0x0204u16.to_le_bytes());
        table.extend((value.len() as u32).to_le_bytes());
        table.extend((room as u32).to_le_bytes());
        table.extend((values.len() as u32).to_le_bytes());
        keys.extend(key.as_bytes());
        keys.push(0);
        values.extend(&value);
        values.resize(values.len() + room - value.len(), 0);
    }
    keys.resize(keys.len().next_multiple_of(4), 0);
    let count = table.len() / 16;
    let key_table = 0x14 + table.len();
    let mut sfo = b"\0PSF".to_vec();
    sfo.extend(0x0101u32.to_le_bytes());
    sfo.extend((key_table as u32).to_le_bytes());
    sfo.extend(((key_table + keys.len()) as u32).to_le_bytes());
    sfo.extend((count as u32).to_le_bytes());
    sfo.extend(table);
    sfo.extend(keys);
    sfo.extend(values);
    sfo
}
