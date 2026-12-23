use super::*;

#[tokio::test]
async fn test() {
    // given a JB folder and its update, imported, and another game listing
    // the same update
    let mut env = TestEnv::new().await;
    let (disc, update) = setup(&mut env).await;
    import_jbfolder(&mut env, &disc).await;
    env.import_roms(&[&update]).await;
    let system = env.system().await;
    let shared = romfiles_by_rom(&mut env).await[ps3::UPDATE_PATH].clone();
    let dat = env.tmp_directory.join("PS3.dat");
    let xml = std::fs::read_to_string(&dat).unwrap();
    std::fs::write(
        &dat,
        xml.replace("20261127", "20261128").replace(
            "</datafile>",
            "<game name=\"Other Game (USA)\"><description>Other Game (USA)</description>\
             <rom name=\"Other Game (USA).iso\" size=\"1\" crc=\"00000001\"/></game></datafile>",
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let other_game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|game| game.name == "Other Game (USA)")
        .unwrap();
    let other_disc = find_roms_by_game_id_no_parents(&mut env.connection, other_game.id)
        .await
        .remove(0);
    let rom = env
        .roms_with_romfiles(&system)
        .await
        .into_iter()
        .find(|rom| rom.name == ps3::UPDATE_PATH)
        .unwrap();
    let rom_id = create_rom(
        &mut env.connection,
        &rom.name,
        rom.size,
        rom.md5.as_deref().unwrap(),
        other_game.id,
        Some(other_disc.id),
        false,
    )
    .await;

    // when the library's update is imported again
    env.run(&["import-roms", "-f", shared.to_str().unwrap()])
        .await
        .unwrap();

    // then it is both games' and still there
    let roms = env.roms_with_romfiles(&system).await;
    let other_rom = roms.iter().find(|rom| rom.id == rom_id).unwrap();
    assert_eq!(other_rom.romfile_id, rom.romfile_id);
    assert!(std::fs::read(&shared).unwrap() == disc.file(ps3::UPDATE_PATH));
}
