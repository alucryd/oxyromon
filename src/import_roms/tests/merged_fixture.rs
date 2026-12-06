use crate::test_support::rom_hashes;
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

fn rom_xml(name: &str, data: &[u8], merge: Option<&str>) -> String {
    let (size, crc, md5, sha1) = rom_hashes(data);
    let merge_attr = merge
        .map(|m| format!(r#" merge="{m}""#))
        .unwrap_or_default();
    format!(
        r#"		<rom name="{name}" size="{size}" crc="{crc}" md5="{md5}" sha1="{sha1}"{merge_attr} status="verified" />"#
    )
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
		<version>20261206</version>
		<date>20261206</date>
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
