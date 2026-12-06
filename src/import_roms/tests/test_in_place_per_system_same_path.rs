use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_a = write_merged_arcade_dat(&env.tmp_directory, "FBNeo");
    let dat_b = write_merged_arcade_dat(&env.tmp_directory, "NeoGeo");
    env.run(&["import-dats", "--arcade", dat_a.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["import-dats", "--arcade", dat_b.to_str().unwrap()])
        .await
        .unwrap();

    let systems = find_systems(&mut env.connection).await;
    let sys_fbneo = systems.iter().find(|s| s.name == "FBNeo").unwrap();
    let sys_neogeo = systems.iter().find(|s| s.name == "NeoGeo").unwrap();

    let dir_fbneo = env.rom_directory.join("fbneo_roms");
    let dir_neogeo = env.rom_directory.join("neogeo_roms");
    std::fs::create_dir_all(&dir_fbneo).unwrap();
    std::fs::create_dir_all(&dir_neogeo).unwrap();
    env.set_system_rom_directory(sys_fbneo, &dir_fbneo).await;
    env.set_system_rom_directory(sys_neogeo, &dir_neogeo).await;

    let bios_fbneo = dir_fbneo.join("bios.zip");
    let bios_neogeo = dir_neogeo.join("bios.zip");
    write_zstd_zip(&bios_fbneo, &[("bios.rom", BIOS_ROM)]);
    write_zstd_zip(&bios_neogeo, &[("bios.rom", BIOS_ROM)]);

    env.run(&[
        "import-roms",
        "--system",
        &sys_fbneo.name,
        "--in-place",
        bios_fbneo.to_str().unwrap(),
    ])
    .await
    .unwrap();
    env.run(&[
        "import-roms",
        "--system",
        &sys_neogeo.name,
        "--in-place",
        bios_neogeo.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let rf_fbneo = find_romfiles_by_system_id(&mut env.connection, sys_fbneo.id).await;
    let rf_neogeo = find_romfiles_by_system_id(&mut env.connection, sys_neogeo.id).await;
    assert_eq!(rf_fbneo.len(), 1);
    assert_eq!(rf_neogeo.len(), 1);
    assert_ne!(rf_fbneo[0].id, rf_neogeo[0].id);
    assert_eq!(rf_fbneo[0].path, "bios.zip");
    assert_eq!(rf_neogeo[0].path, "bios.zip");
    assert_eq!(rf_fbneo[0].system_id, Some(sys_fbneo.id));
    assert_eq!(rf_neogeo[0].system_id, Some(sys_neogeo.id));

    let games_fbneo = find_games_by_system_id(&mut env.connection, sys_fbneo.id).await;
    let games_neogeo = find_games_by_system_id(&mut env.connection, sys_neogeo.id).await;
    assert_eq!(
        games_fbneo
            .iter()
            .find(|g| g.name == "bios")
            .unwrap()
            .completion,
        Completion::Full as i64
    );
    assert_eq!(
        games_neogeo
            .iter()
            .find(|g| g.name == "bios")
            .unwrap()
            .completion,
        Completion::Full as i64
    );

    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(
        find_romfiles_by_system_id(&mut env.connection, sys_fbneo.id)
            .await
            .len(),
        1
    );
    assert_eq!(
        find_romfiles_by_system_id(&mut env.connection, sys_neogeo.id)
            .await
            .len(),
        1
    );
}
