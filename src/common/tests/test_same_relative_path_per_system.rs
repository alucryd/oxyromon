use super::*;
use crate::model::SystemXml;
use crate::test_support::TestEnv;
use tempfile::TempDir;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let sys_a = create_system_from_xml(
        &mut env.connection,
        &SystemXml {
            name: "Arcade A".to_string(),
            description: "Arcade A".to_string(),
            version: "1".to_string(),
            date: None,
            author: None,
            clrmamepros: vec![],
            url: None,
        },
        None,
        None,
        true,
    )
    .await;
    let sys_b = create_system_from_xml(
        &mut env.connection,
        &SystemXml {
            name: "Arcade B".to_string(),
            description: "Arcade B".to_string(),
            version: "1".to_string(),
            date: None,
            author: None,
            clrmamepros: vec![],
            url: None,
        },
        None,
        None,
        true,
    )
    .await;

    let scratch = TempDir::new().unwrap();
    let dir_a = scratch.path().join("roms_a");
    let dir_b = scratch.path().join("roms_b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    set_directory(&mut env.connection, "ROM_DIRECTORY", &dir_a, Some(sys_a)).await;
    set_directory(&mut env.connection, "ROM_DIRECTORY", &dir_b, Some(sys_b)).await;

    let file_a = dir_a.join("neogeo.zip");
    let file_b = dir_b.join("neogeo.zip");
    std::fs::write(&file_a, b"aaaa").unwrap();
    std::fs::write(&file_b, b"bbbb").unwrap();

    let id_a = CommonRomfile::from_path(&file_a)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            Some(sys_a),
        )
        .await
        .unwrap();
    let id_b = CommonRomfile::from_path(&file_b)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            Some(sys_b),
        )
        .await
        .unwrap();

    assert_ne!(id_a, id_b);
    let found_a = find_romfile_by_file(&mut env.connection, Some(sys_a), &file_a)
        .await
        .unwrap()
        .unwrap();
    let found_b = find_romfile_by_file(&mut env.connection, Some(sys_b), &file_b)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found_a.id, id_a);
    assert_eq!(found_b.id, id_b);
    assert_eq!(found_a.path, "neogeo.zip");
    assert_eq!(found_b.path, "neogeo.zip");

    assert!(
        create_romfile(
            &mut env.connection,
            "neogeo.zip",
            4,
            RomfileType::Romfile,
            Some(sys_a)
        )
        .await
        .is_err()
    );

    // An untracked global file at the same relative path must NOT match sys_a's row.
    let global_neogeo = env.rom_directory.join("neogeo.zip");
    std::fs::write(&global_neogeo, b"gggg").unwrap();
    assert!(
        find_romfile_by_file(&mut env.connection, Some(sys_a), &global_neogeo)
            .await
            .unwrap()
            .is_none(),
        "untracked global file must not match sys_a's distinct file"
    );

    // Once tracked globally, exact global path resolves to the global row.
    let id_global = CommonRomfile::from_path(&global_neogeo)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            None,
        )
        .await
        .unwrap();
    let found_global = find_romfile_by_file(&mut env.connection, Some(sys_a), &global_neogeo)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found_global.id, id_global);

    // When both (path, NULL) and (path, Some(sys_c)) resolve to the exact same
    // physical path, querying with Some(sys_c) must prefer sys_c's own row even
    // when the NULL row has a lower id.
    let sys_c = create_system_from_xml(
        &mut env.connection,
        &SystemXml {
            name: "Arcade C".to_string(),
            description: "Arcade C".to_string(),
            version: "1".to_string(),
            date: None,
            author: None,
            clrmamepros: vec![],
            url: None,
        },
        None,
        None,
        true,
    )
    .await;
    let shared_file = env.rom_directory.join("shared.bin");
    std::fs::write(&shared_file, b"ssss").unwrap();
    let id_shared_null = create_romfile(
        &mut env.connection,
        "shared.bin",
        4,
        RomfileType::Romfile,
        None,
    )
    .await
    .unwrap();
    let id_shared_sys_c = create_romfile(
        &mut env.connection,
        "shared.bin",
        4,
        RomfileType::Romfile,
        Some(sys_c),
    )
    .await
    .unwrap();
    assert!(id_shared_null < id_shared_sys_c);
    let found_sys_c = find_romfile_by_file(&mut env.connection, Some(sys_c), &shared_file)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found_sys_c.id, id_shared_sys_c);
    let found_null = find_romfile_by_file(&mut env.connection, None, &shared_file)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found_null.id, id_shared_null);

    assert!(
        create_romfile(
            &mut env.connection,
            "shared.bin",
            4,
            RomfileType::Romfile,
            None
        )
        .await
        .is_err()
    );

    // Nested per-system ROM_DIRECTORY inside the global one: an exact global-relative
    // row in directories[1] must not be shadowed by an unmoved system_match in directories[0].
    let sys_nested = create_system_from_xml(
        &mut env.connection,
        &SystemXml {
            name: "Arcade Nested".to_string(),
            description: "Arcade Nested".to_string(),
            version: "1".to_string(),
            date: None,
            author: None,
            clrmamepros: vec![],
            url: None,
        },
        None,
        None,
        true,
    )
    .await;
    let nested_dir = env.rom_directory.join("nested_sys");
    std::fs::create_dir_all(&nested_dir).unwrap();
    set_directory(
        &mut env.connection,
        "ROM_DIRECTORY",
        &nested_dir,
        Some(sys_nested),
    )
    .await;
    // Unmoved legacy row of sys_nested: file exists only at global `legacy.zip`,
    // not yet inside `nested_sys/legacy.zip`.
    let unmoved_file = env.rom_directory.join("legacy.zip");
    std::fs::write(&unmoved_file, b"old").unwrap();
    create_romfile(
        &mut env.connection,
        "legacy.zip",
        3,
        RomfileType::Romfile,
        Some(sys_nested),
    )
    .await
    .unwrap();
    // Exact global-relative row pointing directly at `nested_sys/legacy.zip`
    let nested_file = nested_dir.join("legacy.zip");
    let id_nested_exact = create_romfile(
        &mut env.connection,
        "nested_sys/legacy.zip",
        3,
        RomfileType::Romfile,
        None,
    )
    .await
    .unwrap();
    let found_nested = find_romfile_by_file(&mut env.connection, Some(sys_nested), &nested_file)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found_nested.id, id_nested_exact);
}
