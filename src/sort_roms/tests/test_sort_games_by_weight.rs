use super::*;

fn game(name: &str, regions: &str, parent_id: Option<i64>) -> Game {
    Game {
        id: 1,
        name: name.to_string(),
        description: String::new(),
        comment: None,
        external_id: None,
        device: false,
        bios: false,
        jbfolder: false,
        regions: regions.to_string(),
        sorting: Sorting::AllRegions as i64,
        completion: 2,
        system_id: 1,
        parent_id,
        bios_id: None,
        playlist_id: None,
        categories: None,
        serials: Serials::default(),
        version: None,
        custom: false,
    }
}

#[test]
fn order_no_prefer_parents_clone_vs_clone() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "US", Some(1)),
            &game("Game (Europe)", "EU", Some(1)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Equal
    );
}

#[test]
fn order_no_prefer_parents_clone_vs_parent() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "US", Some(1)),
            &game("Game (World)", "US-EU-JP", None),
            false,
            &PreferredRegion::None,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Equal
    );
}

#[test]
fn order_no_prefer_parents_parent_vs_clone() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (World)", "US", None),
            &game("Game (USA)", "US-EU-JP", Some(1)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Equal
    );
}

#[test]
fn order_prefer_flags() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA) (Rumble Version)", "US", Some(1)),
            &game("Game (USA)", "US", Some(1)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::None,
            &["Rumble Version"],
        ),
        Ordering::Less
    );
}

#[test]
fn order_prefer_flags_swapped() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "US", Some(1)),
            &game("Game (USA) (Rumble Version)", "US", Some(1)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::None,
            &["Rumble Version"],
        ),
        Ordering::Greater
    );
}

#[test]
fn order_prefer_parents_clone_vs_clone() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "US", Some(1)),
            &game("Game (Europe)", "EU", Some(1)),
            true,
            &PreferredRegion::None,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Equal
    );
}

#[test]
fn order_prefer_parents_clone_vs_parent() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "US", Some(1)),
            &game("Game (World)", "US-EU-JP", None),
            true,
            &PreferredRegion::None,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Greater
    );
}

#[test]
fn order_prefer_parents_parent_vs_clone() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (World)", "US", None),
            &game("Game (USA)", "US-EU-JP", Some(1)),
            true,
            &PreferredRegion::None,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Less
    );
}

#[test]
fn order_prefer_regions_broad() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "US", Some(3)),
            &game("Game (World)", "US-EU-JP", Some(3)),
            false,
            &PreferredRegion::Broad,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Greater
    );
}

#[test]
fn order_prefer_regions_broad_swapped() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (World)", "US-EU-JP", Some(3)),
            &game("Game (USA)", "US", Some(3)),
            false,
            &PreferredRegion::Broad,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Less
    );
}

#[test]
fn order_prefer_regions_narrow() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "US", Some(3)),
            &game("Game (World)", "US-EU-JP", Some(3)),
            false,
            &PreferredRegion::Narrow,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Less
    );
}

#[test]
fn order_prefer_regions_narrow_swapped() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (World)", "US-EU-JP", Some(3)),
            &game("Game (USA)", "US", Some(3)),
            false,
            &PreferredRegion::Narrow,
            &PreferredVersion::None,
            &[],
        ),
        Ordering::Greater
    );
}

#[test]
fn order_prefer_versions_new_revision_vs_revision() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA) (Rev 1)", "", Some(3)),
            &game("Game (USA) (Rev 2)", "", Some(3)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::New,
            &[],
        ),
        Ordering::Greater
    );
}

#[test]
fn order_prefer_versions_new_revision_vs_revision_swapped() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA) (Rev 2)", "", Some(3)),
            &game("Game (USA) (Rev 1)", "", Some(3)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::New,
            &[],
        ),
        Ordering::Less
    );
}

#[test]
fn order_prefer_versions_new_revision_vs_vanilla() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA) (Rev 2)", "", Some(3)),
            &game("Game (USA)", "", Some(3)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::New,
            &[],
        ),
        Ordering::Less
    );
}

#[test]
fn order_prefer_versions_new_vanilla_vs_revision() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "", Some(3)),
            &game("Game (USA) (Rev 2)", "", Some(3)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::New,
            &[],
        ),
        Ordering::Greater
    );
}

#[test]
fn order_prefer_versions_old_revision_vs_revision() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA) (Rev 1)", "", Some(3)),
            &game("Game (USA) (Rev 2)", "", Some(3)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::Old,
            &[],
        ),
        Ordering::Less
    );
}

#[test]
fn order_prefer_versions_old_revision_vs_revision_swapped() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA) (Rev 2)", "", Some(3)),
            &game("Game (USA) (Rev 1)", "", Some(3)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::Old,
            &[],
        ),
        Ordering::Greater
    );
}

#[test]
fn order_prefer_versions_old_revision_vs_vanilla() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA) (Rev 2)", "", Some(3)),
            &game("Game (USA)", "", Some(3)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::Old,
            &[],
        ),
        Ordering::Greater
    );
}

#[test]
fn order_prefer_versions_old_vanilla_vs_revision() {
    assert_eq!(
        sort_games_by_weight(
            &game("Game (USA)", "", Some(3)),
            &game("Game (USA) (Rev 2)", "", Some(3)),
            false,
            &PreferredRegion::None,
            &PreferredVersion::Old,
            &[],
        ),
        Ordering::Less
    );
}
