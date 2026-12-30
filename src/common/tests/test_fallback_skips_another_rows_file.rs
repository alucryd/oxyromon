use super::*;
use crate::model::SystemXml;
use crate::test_support::TestEnv;
use tempfile::TempDir;

#[tokio::test]
async fn test() {
    // given system A with a directory of its own, its file missing there, and
    // system B in the global directory, its file at the same relative path
    let mut env = TestEnv::new().await;
    let sys_a = create_system(&mut env.connection, "Arcade A").await;
    let sys_b = create_system(&mut env.connection, "Arcade B").await;
    let scratch = TempDir::new().unwrap();
    let dir_a = scratch.path().join("roms_a");
    std::fs::create_dir_all(&dir_a).unwrap();
    set_directory(&mut env.connection, "ROM_DIRECTORY", &dir_a, Some(sys_a)).await;
    std::fs::write(env.rom_directory.join("neogeo.zip"), b"bbbb").unwrap();
    for system_id in [sys_a, sys_b] {
        create_romfile(
            &mut env.connection,
            "neogeo.zip",
            4,
            RomfileType::Romfile,
            Some(system_id),
        )
        .await
        .unwrap();
    }
    // and a row of A alone, its file never moved out of the global directory
    std::fs::write(env.rom_directory.join("legacy.zip"), b"llll").unwrap();
    create_romfile(
        &mut env.connection,
        "legacy.zip",
        4,
        RomfileType::Romfile,
        Some(sys_a),
    )
    .await
    .unwrap();

    // then A's row stays in A's directory rather than take B's file
    assert_eq!(
        resolve_romfile_path(&mut env.connection, Some(sys_a), "neogeo.zip").await,
        dir_a.join("neogeo.zip")
    );
    // and B's row is B's file
    assert_eq!(
        resolve_romfile_path(&mut env.connection, Some(sys_b), "neogeo.zip").await,
        env.rom_directory.join("neogeo.zip")
    );
    // while a file no other row owns is still found in the global directory
    assert_eq!(
        resolve_romfile_path(&mut env.connection, Some(sys_a), "legacy.zip").await,
        env.rom_directory.join("legacy.zip")
    );

    // given system C with a directory of its own too, and a legacy file in the
    // global directory that C's row, its own file missing, may own as well
    let sys_c = create_system(&mut env.connection, "Arcade C").await;
    let dir_c = scratch.path().join("roms_c");
    std::fs::create_dir_all(&dir_c).unwrap();
    set_directory(&mut env.connection, "ROM_DIRECTORY", &dir_c, Some(sys_c)).await;
    std::fs::write(env.rom_directory.join("contested.zip"), b"cccc").unwrap();
    for system_id in [sys_a, sys_c] {
        create_romfile(
            &mut env.connection,
            "contested.zip",
            4,
            RomfileType::Romfile,
            Some(system_id),
        )
        .await
        .unwrap();
    }

    // then neither takes it
    assert_eq!(
        resolve_romfile_path(&mut env.connection, Some(sys_a), "contested.zip").await,
        dir_a.join("contested.zip")
    );
    assert_eq!(
        resolve_romfile_path(&mut env.connection, Some(sys_c), "contested.zip").await,
        dir_c.join("contested.zip")
    );

    // and once C's file is in C's directory, the legacy file is A's again
    std::fs::write(dir_c.join("contested.zip"), b"cccc").unwrap();
    assert_eq!(
        resolve_romfile_path(&mut env.connection, Some(sys_a), "contested.zip").await,
        env.rom_directory.join("contested.zip")
    );
}

/// An arcade system named `name`, by its id.
async fn create_system(connection: &mut SqliteConnection, name: &str) -> i64 {
    let xml = SystemXml {
        name: name.to_string(),
        description: name.to_string(),
        version: "1".to_string(),
        date: None,
        author: None,
        comments: vec![],
        clrmamepros: vec![],
        url: None,
    };
    create_system_from_xml(connection, &xml, None, None, true).await
}
