use super::*;

#[tokio::test]
async fn test() {
    // given
    let game_a = Game {
        id: 1,
        name: String::from("Game (USA)"),
        description: String::from(""),
        comment: None,
        external_id: None,
        device: false,
        bios: false,
        jbfolder: false,
        regions: String::from("US"),
        sorting: Sorting::AllRegions as i64,
        completion: 2,
        system_id: 1,
        parent_id: Some(1),
        bios_id: None,
        playlist_id: None,
        categories: None,
        serials: Serials::default(),
        version: None,
        custom: false,
    };
    let game_b = Game {
        id: 1,
        name: String::from("Game (USA) (Rumble Version)"),
        description: String::from(""),
        comment: None,
        external_id: None,
        device: false,
        bios: false,
        jbfolder: false,
        regions: String::from("US"),
        sorting: Sorting::AllRegions as i64,
        completion: 2,
        system_id: 1,
        parent_id: Some(1),
        bios_id: None,
        playlist_id: None,
        categories: None,
        serials: Serials::default(),
        version: None,
        custom: false,
    };

    // when
    let ordering = sort_games_by_weight(
        &game_a,
        &game_b,
        false,
        &PreferredRegion::None,
        &PreferredVersion::None,
        &["Rumble Version"],
    );

    // then
    assert_eq!(ordering, Ordering::Greater);
}
