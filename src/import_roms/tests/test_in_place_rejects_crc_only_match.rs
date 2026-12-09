use super::merged_fixture::*;
use super::*;
use crate::test_support::{TestEnv, with_target_crc32};

/// A member whose CRC32 matches a ROM but whose MD5 and SHA1 do not is left
/// unlinked, and its game stays Partial.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0xCAFE_BABEu32;
    let expected_prog = with_target_crc32(b"expected-prog-data--", target_crc);
    let wrong_prog_same_crc = with_target_crc32(b"tampered-prog-data--", target_crc);
    assert_eq!(expected_prog.len(), wrong_prog_same_crc.len());
    assert_eq!(
        crc32fast::hash(&expected_prog),
        crc32fast::hash(&wrong_prog_same_crc)
    );
    assert_ne!(expected_prog, wrong_prog_same_crc);

    let dat_path = write_custom_merged_arcade_dat(
        &env.tmp_directory,
        "FBNeo Hash Check",
        &expected_prog,
        CLONE_SUB_PROG_ROM,
    );
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", &wrong_prog_same_crc),
        ],
    );

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let parent = games.iter().find(|g| g.name == "parent").unwrap();
    assert_eq!(parent.completion, Completion::Partial as i64);

    let own_roms = find_roms_by_game_id_no_parents(&mut env.connection, parent.id).await;
    let shared = own_roms.iter().find(|r| r.name == "shared.rom").unwrap();
    let prog = own_roms.iter().find(|r| r.name == "prog.rom").unwrap();
    assert!(shared.romfile_id.is_some());
    assert!(
        prog.romfile_id.is_none(),
        "CRC-only match with wrong SHA1/MD5 must not be linked"
    );
}
