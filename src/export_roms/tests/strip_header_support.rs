use super::*;
use crate::test_support::{TestEnv, rom_entry};
use std::io::Read;

pub const NES_HEADERED_DAT: &str =
    "Nintendo - Nintendo Entertainment System (20261209) (Headered).dat";
pub const HEADERED_FIXTURE: &str = "Test Game (USA, Europe) (Headered).rom";
pub const UNHEADERED_FIXTURE: &str = "Test Game (USA, Europe).rom";
pub const EXPORTED_NES_ROM: &str = "Test Game (USA, Europe).nes";
pub const EXPORTED_ZIP: &str = "Test Game (USA, Europe).zip";
pub const EXPORTED_7Z: &str = "Test Game (USA, Europe).7z";

pub const PAYLOAD_CRC: &str = "29058c73";
pub const PAYLOAD_MD5: &str = "e2c865db4162bed963bfaa9ef6ac18f0";
pub const PAYLOAD_SHA1: &str = "4916d6bdb7f78e6803698cab32d1586ea457dfc8";

pub const FULL_384_MISMATCH_CRC: &str = "4393d8a4";
pub const FULL_384_MISMATCH_MD5: &str = "56b4370d16e790616366f8a77d06bcce";
pub const FULL_384_MISMATCH_SHA1: &str = "f2c98486c114beb63f10cdb1fd5f75e033d959e7";

pub fn payload_bytes() -> Vec<u8> {
    (0u8..=255u8).collect()
}

pub fn make_header(size: i64) -> Header {
    Header {
        id: 1,
        name: "Test Header".to_owned(),
        version: "1.0".to_owned(),
        size,
        system_id: 1,
    }
}

pub fn make_rule(start_byte: i64, hex_value: &str) -> Rule {
    Rule {
        id: 1,
        start_byte,
        hex_value: hex_value.to_owned(),
        header_id: 1,
    }
}

pub fn make_rom(name: &str, size: i64, crc: &str, md5: &str, sha1: &str) -> Rom {
    Rom {
        id: 1,
        name: name.to_owned(),
        bios: false,
        disk: false,
        size,
        crc: Some(crc.to_owned()),
        md5: Some(md5.to_owned()),
        sha1: Some(sha1.to_owned()),
        rom_status: None,
        game_id: 1,
        romfile_id: Some(1),
        parent_id: None,
        original: true,
    }
}

pub fn has_part_files(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .unwrap()
        .any(|entry| entry.unwrap().path().to_string_lossy().ends_with(".part"))
}

pub fn has_staging_dirs(dir: &Path) -> bool {
    std::fs::read_dir(dir).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".oxyromon-export-")
    })
}

pub async fn import_headered_nes_rom(env: &mut TestEnv) -> System {
    let system = env.system().await;
    let romfile_path = env.fixture(HEADERED_FIXTURE).await;
    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        romfile_path.to_str().unwrap(),
    ])
    .await
    .unwrap();
    system
}

pub async fn import_multi_rom_headered_nes(env: &mut TestEnv) -> (System, Vec<u8>, Vec<u8>) {
    let payload_a: Vec<u8> = (0u8..=255u8).collect();
    let payload_b: Vec<u8> = (0u8..=255u8).rev().collect();

    let mut headered_a = vec![0u8; 16];
    headered_a[..3].copy_from_slice(b"NES");
    headered_a.extend_from_slice(&payload_a);

    let mut headered_b = vec![0u8; 16];
    headered_b[..3].copy_from_slice(b"NES");
    headered_b.extend_from_slice(&payload_b);

    let header_xml = r#"<?xml version="1.0"?>
<detector>
  <name>Multi Header</name>
  <author>Test</author>
  <version>1.0</version>
  <rule start_offset="10">
    <data offset="0" value="4E4553" />
  </rule>
</detector>
"#;
    std::fs::write(env.tmp_directory.join("multi_header.xml"), header_xml).unwrap();

    let dat_xml = format!(
        "<?xml version=\"1.0\"?>\n<datafile>\n\t<header>\n\t\t<name>Nintendo - Nintendo Entertainment System (Multi)</name>\n\t\t<description>Nintendo - Nintendo Entertainment System (Multi)</description>\n\t\t<version>20261209</version>\n\t\t<clrmamepro header=\"multi_header.xml\" />\n\t</header>\n\t<game name=\"Multi Game (USA)\">\n\t\t<description>Multi Game (USA)</description>\n{}{}\t</game>\n</datafile>\n",
        rom_entry("part1.nes", &payload_a),
        rom_entry("part2.nes", &payload_b),
    );
    let dat_path = env.tmp_directory.join("multi.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let system = env.system().await;
    let rom_a_path = env.tmp_directory.join("part1.nes");
    let rom_b_path = env.tmp_directory.join("part2.nes");
    std::fs::write(&rom_a_path, &headered_a).unwrap();
    std::fs::write(&rom_b_path, &headered_b).unwrap();
    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        rom_a_path.to_str().unwrap(),
        rom_b_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    (system, payload_a, payload_b)
}

pub fn read_zip_entries(path: &Path) -> Vec<(String, Vec<u8>)> {
    let file = std::fs::File::open(path).unwrap();
    let mut archive = zip::ZipArchive::new(file).unwrap();
    let mut entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        entries.push((entry.name().unwrap().into_owned(), bytes));
    }
    entries
}

pub async fn read_sevenzip_entries(path: &Path, scratch_dir: &Path) -> Vec<(String, Vec<u8>)> {
    let parsed = crate::archive::parse_archive_entries(path).await.unwrap();
    std::fs::create_dir_all(scratch_dir).unwrap();
    sevenz_rust2::decompress_file(path, scratch_dir).unwrap();
    parsed
        .into_iter()
        .map(|(name, _, _)| {
            let bytes = std::fs::read(scratch_dir.join(&name)).unwrap();
            (name, bytes)
        })
        .collect()
}
