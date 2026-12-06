use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    set_string(&mut env.connection, "GAME_SUBFOLDERS", "always", None).await;

    let system = System {
        id: 1,
        name: String::from("Test System"),
        custom_name: None,
        description: String::from(""),
        version: String::from(""),
        url: Some(String::from("")),
        arcade: true,
        merging: Merging::Split as i64,
        completion: 0,
        custom_extension: None,
        games_complete: 0,
        games_total: 0,
    };
    let game = Game {
        id: 1,
        name: String::from("game name"),
        description: String::from(""),
        comment: None,
        external_id: None,
        device: false,
        bios: false,
        jbfolder: false,
        regions: String::from(""),
        sorting: Sorting::AllRegions as i64,
        completion: 0,
        system_id: 1,
        parent_id: None,
        bios_id: None,
        playlist_id: None,
        categories: None,
        serials: Serials::default(),
        version: None,
        custom: false,
    };
    let rom = Rom {
        id: 1,
        name: String::from("rom name.rom"),
        bios: false,
        disk: false,
        size: 1,
        crc: Some(String::from("")),
        md5: Some(String::from("")),
        sha1: Some(String::from("")),
        rom_status: None,
        game_id: 1,
        romfile_id: Some(1),
        parent_id: None,
        original: true,
    };
    let romfile = Romfile {
        id: 1,
        path: String::from("romfile.rom"),
        size: 0,
        parent_id: None,
        romfile_type: RomfileType::Romfile as i64,
        system_id: None,
    };

    // when
    let path = romfile
        .as_common(&mut env.connection)
        .await
        .unwrap()
        .get_sorted_path(
            &mut env.connection,
            &system,
            &game,
            &rom,
            &None,
            &Some("zip"),
        )
        .await
        .unwrap();

    // then: an arcade archive is already one game, so it is not nested
    assert_eq!(path.parent().unwrap(), env.rom_directory.join(&system.name));
}
