use super::*;
use crate::test_support::{TestEnv, rom_hashes, write_zip};

/// A ZIP member of a system whose DAT declares a header is still checked by
/// extracting it and stripping the header.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let body = b"unheadered-rom-payload-bytes";
    let mut headered = vec![0xAA; 16];
    headered.extend_from_slice(body);

    let zip_path = env.rom_directory.join("headered.zip");
    write_zip(
        &zip_path,
        &[("game.nes", &headered)],
        CompressionMethod::Zstd,
    );

    let (hdr_size, hdr_crc, _, _) = rom_hashes(&headered);
    let archive_romfile = ArchiveRomfile {
        romfile: CommonRomfile::from_path(&zip_path).unwrap(),
        path: "game.nes".to_string(),
        archive_type: ArchiveType::Zip,
        size: hdr_size as u64,
        crc: hdr_crc,
    };
    let header = Some(Header {
        id: 1,
        name: "Test Header".to_string(),
        version: "1".to_string(),
        size: 16,
        system_id: 1,
    });
    let rom = make_rom("game.nes", body);
    archive_romfile
        .check(&mut env.connection, &env.progress_bar, &header, &[&rom])
        .await
        .unwrap();
}
