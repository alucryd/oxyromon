use super::*;
use crate::create_dats::create_dat;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use test_support::switch::{self, APPLICATION, nsp};

#[tokio::test]
async fn test() {
    // given an NSP, listed in a DAT create-dats wrote
    let mut env = TestEnv::new().await;
    let dump_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&dump_directory).unwrap();
    let title = switch::Title {
        title_id: 0x0100_0000_0001_0000,
        application_id: 0x0100_0000_0001_0000,
        version: 0,
        title_type: APPLICATION,
        nacp: Some((&[(Language::AmericanEnglish, "Test Game")], "1.0.0")),
        languages: &[],
        rated: &[],
    };
    let bytes = nsp(&title);
    let nsp_path = dump_directory.join("game.nsp");
    std::fs::write(&nsp_path, &bytes).unwrap();
    let dat_directory = env.tmp_directory.join("DAT");
    create_dat(
        &mut env.connection,
        &env.progress_bar,
        &dump_directory,
        Some(&dat_directory),
        None,
        None,
        Some(&String::from("42")),
        None,
        None,
        || Ok(switch::keys()),
    )
    .await
    .unwrap();
    let dat_path = dat_directory.join("Test System (42).dat");
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[&nsp_path]).await;
    let system = env.system().await;
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    let romfile = find_romfile_by_id(&mut env.connection, roms[0].romfile_id.unwrap()).await;
    let mut roms_by_game_id: IndexMap<i64, Vec<Rom>> = IndexMap::new();
    roms_by_game_id.insert(roms[0].game_id, roms);
    let mut romfiles_by_id: HashMap<i64, Romfile> = HashMap::new();
    romfiles_by_id.insert(romfile.id, romfile);

    // when
    to_ore(
        &mut env.connection,
        &env.progress_bar,
        roms_by_game_id,
        romfiles_by_id,
        false,
        true,
        true,
        &None,
        &OreCompressionAlgorithm::Auto,
        &OreProfile::Stream,
        None,
        None,
    )
    .await
    .unwrap();

    // then it is an ORE, which gives the NSP back
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    let romfile = find_romfile_by_id(&mut env.connection, roms[0].romfile_id.unwrap()).await;
    assert!(romfile.path.ends_with(".ore"));
    let mut roms_by_game_id: IndexMap<i64, Vec<Rom>> = IndexMap::new();
    roms_by_game_id.insert(roms[0].game_id, roms);
    let mut romfiles_by_id: HashMap<i64, Romfile> = HashMap::new();
    romfiles_by_id.insert(romfile.id, romfile);
    to_original(
        &mut env.connection,
        &env.progress_bar,
        &system,
        roms_by_game_id,
        romfiles_by_id,
        true,
        &None,
    )
    .await
    .unwrap();
    let romfile = env.single_romfile().await;
    assert!(romfile.path.ends_with(".nsp"));
    assert_eq!(std::fs::read(env.romfile_path(&romfile)).unwrap(), bytes);
}
