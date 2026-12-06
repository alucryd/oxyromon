use crate::common::to_hex;
use digest::Digest;
use md5::Md5;
use sha1::Sha1;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const BIOS_ROM: &[u8] = b"synthetic-arcade-bios-rom-payload-0001";
pub const SHARED_ROM: &[u8] = b"synthetic-arcade-shared-parent-rom-payload-0002";
pub const PARENT_PROG_ROM: &[u8] = b"synthetic-arcade-parent-prog-rom-payload-0003";
pub const CLONE_SUB_PROG_ROM: &[u8] = b"synthetic-arcade-clone-sub-prog-rom-payload-0004";
pub const CLONE_ONLY_ROM: &[u8] = b"synthetic-arcade-shared-clone-only-rom-payload-0005";
pub const CLONE_SHARED_EXTRA_ROM: &[u8] = b"synthetic-arcade-clone-shared-extra-rom-payload-0006";

pub fn hash_tuple(data: &[u8]) -> (usize, String, String, String) {
    let crc = format!("{:08x}", crc32fast::hash(data));
    let md5 = to_hex(&Md5::digest(data));
    let sha1 = to_hex(&Sha1::digest(data));
    (data.len(), crc, md5, sha1)
}

fn rom_xml(name: &str, data: &[u8], merge: Option<&str>) -> String {
    let (size, crc, md5, sha1) = hash_tuple(data);
    let merge_attr = merge
        .map(|m| format!(r#" merge="{m}""#))
        .unwrap_or_default();
    format!(
        r#"		<rom name="{name}" size="{size}" crc="{crc}" md5="{md5}" sha1="{sha1}"{merge_attr} status="verified" />"#
    )
}

/// Appends 4 bytes to `prefix` so the IEEE CRC-32 of the result equals `target_crc`.
pub fn with_target_crc32(prefix: &[u8], target_crc: u32) -> Vec<u8> {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    let mut state = !target_crc;
    let mut indices = [0u8; 4];
    for slot in indices.iter_mut().rev() {
        let top = state >> 24;
        let idx = table
            .iter()
            .position(|&entry| (entry >> 24) == top)
            .unwrap();
        *slot = idx as u8;
        state = (state ^ table[idx]) << 8;
    }
    let mut s = !crc32fast::hash(prefix);
    let mut out = prefix.to_vec();
    for idx in indices {
        let byte = (s as u8) ^ idx;
        out.push(byte);
        s = (s >> 8) ^ table[idx as usize];
    }
    assert_eq!(crc32fast::hash(&out), target_crc);
    out
}

/// Generates a synthetic FBNeo-style Logiqx DAT with:
/// - `bios` (`isbios="yes"`): `bios.rom`
/// - `parent` (`romof="bios"`): inherits `bios.rom`, owns `shared.rom`, `prog.rom`
/// - `clone_sub` (`cloneof="parent"`, `romof="bios"`): inherits `bios.rom`, `shared.rom`,
///   owns `prog.rom` (different bytes) and `clone_only.rom`
/// - `clone_shared` (`cloneof="parent"`, `romof="bios"`): inherits `bios.rom`, `shared.rom`,
///   owns `clone_only.rom` (shared with `clone_sub`) and `extra.rom`
pub fn write_merged_arcade_dat(dir: &Path, system_name: &str) -> PathBuf {
    write_custom_merged_arcade_dat(dir, system_name, PARENT_PROG_ROM, CLONE_SUB_PROG_ROM)
}

pub fn write_custom_merged_arcade_dat(
    dir: &Path,
    system_name: &str,
    parent_prog: &[u8],
    clone_sub_prog: &[u8],
) -> PathBuf {
    let xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>{system_name}</name>
		<description>{system_name}</description>
		<version>20261205</version>
		<date>20261205</date>
		<author>Test</author>
	</header>
	<machine name="bios" isbios="yes">
		<description>Test BIOS</description>
{bios_rom}
	</machine>
	<machine name="parent" romof="bios">
		<description>Test Parent</description>
{bios_merge}
{shared_rom}
{parent_prog_rom}
	</machine>
	<machine name="clone_sub" cloneof="parent" romof="bios">
		<description>Test Clone Sub</description>
{bios_merge}
{shared_merge}
{clone_sub_prog_rom}
{clone_only_rom}
	</machine>
	<machine name="clone_shared" cloneof="parent" romof="bios">
		<description>Test Clone Shared</description>
{bios_merge}
{shared_merge}
{clone_only_rom}
{clone_extra_rom}
	</machine>
</datafile>
"#,
        bios_rom = rom_xml("bios.rom", BIOS_ROM, None),
        bios_merge = rom_xml("bios.rom", BIOS_ROM, Some("bios.rom")),
        shared_rom = rom_xml("shared.rom", SHARED_ROM, None),
        shared_merge = rom_xml("shared.rom", SHARED_ROM, Some("shared.rom")),
        parent_prog_rom = rom_xml("prog.rom", parent_prog, None),
        clone_sub_prog_rom = rom_xml("prog.rom", clone_sub_prog, None),
        clone_only_rom = rom_xml("clone_only.rom", CLONE_ONLY_ROM, None),
        clone_extra_rom = rom_xml("extra.rom", CLONE_SHARED_EXTRA_ROM, None),
    );
    let dat_path = dir.join(format!("{system_name}.dat"));
    fs::write(&dat_path, xml).unwrap();
    dat_path
}

pub fn write_zstd_zip(path: &Path, entries: &[(&str, &[u8])]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    let file = File::create(path).unwrap();
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Zstd);
    for (name, data) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

pub fn zip_manifest(path: &Path) -> Vec<(String, CompressionMethod)> {
    let mut archive = ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i).unwrap();
        entries.push((entry.name().unwrap().into_owned(), entry.compression()));
    }
    entries
}

/// Temporarily sets a directory tree read-only (0o555 dirs / 0o444 files) on Unix
/// and restores writable permissions on drop so `TempDir` cleanup always succeeds.
pub struct ReadOnlyGuard {
    dirs: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

impl ReadOnlyGuard {
    pub fn lock(root: &Path) -> Self {
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for entry in walkdir::WalkDir::new(root) {
            let entry = entry.unwrap();
            if entry.path().is_dir() {
                dirs.push(entry.path().to_path_buf());
            } else {
                files.push(entry.path().to_path_buf());
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for file in &files {
                fs::set_permissions(file, fs::Permissions::from_mode(0o444)).unwrap();
            }
            // Lock deepest directories first so parent dirs stay traversable while locking
            dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
            for dir in &dirs {
                fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
            }
        }
        Self { dirs, files }
    }
}

impl Drop for ReadOnlyGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Unlock shallowest directories first so children become writable
            self.dirs.sort_by_key(|p| p.components().count());
            for dir in &self.dirs {
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o755));
            }
            for file in &self.files {
                let _ = fs::set_permissions(file, fs::Permissions::from_mode(0o644));
            }
        }
    }
}
