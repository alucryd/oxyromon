use super::*;

#[test]
fn partition_gdi_roms_orders_tracks_and_collects_extras() {
    let ip = rom(1, "IP.BIN");
    let t3 = rom(2, "track03.iso");
    let gdi = rom(3, "disc.gdi");
    let t1 = rom(4, "track01.iso");
    let t2 = rom(5, "track02.raw");
    let roms: Vec<&Rom> = vec![&ip, &t3, &gdi, &t1, &t2];
    let track_names = vec![
        "track01.iso".to_owned(),
        "track02.raw".to_owned(),
        "track03.iso".to_owned(),
    ];

    let partition = partition_gdi_roms(&roms, &track_names).unwrap();
    assert_eq!(partition.gdi_rom.name, "disc.gdi");
    assert_eq!(
        partition
            .track_roms
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        vec!["track01.iso", "track02.raw", "track03.iso"]
    );
    assert_eq!(
        partition
            .extra_roms
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        vec!["IP.BIN"]
    );
}

#[test]
fn partition_gdi_roms_case_insensitive_fallback_prefers_exact() {
    let gdi = rom(1, "DISC.GDI");
    let t1_lower = rom(2, "track01.iso");
    let t2_upper = rom(3, "TRACK 02.RAW");
    let t2_exact = rom(4, "Track 02.raw");
    let roms: Vec<&Rom> = vec![&gdi, &t1_lower, &t2_upper, &t2_exact];
    let track_names = vec!["TRACK01.ISO".to_owned(), "Track 02.raw".to_owned()];

    let partition = partition_gdi_roms(&roms, &track_names).unwrap();
    assert_eq!(partition.gdi_rom.id, 1);
    assert_eq!(
        partition
            .track_roms
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>(),
        vec![2, 4]
    );
    assert_eq!(
        partition
            .extra_roms
            .iter()
            .map(|r| r.id)
            .collect::<Vec<_>>(),
        vec![3]
    );
}

#[test]
fn partition_gdi_roms_errors() {
    let gdi1 = rom(1, "disc1.gdi");
    let gdi2 = rom(2, "disc2.gdi");
    let t1 = rom(3, "track01.bin");
    let tracks = vec!["track01.bin".to_owned()];

    // a track the sheet names is missing
    let missing_track_roms: Vec<&Rom> = vec![&gdi1, &t1];
    assert!(
        partition_gdi_roms(
            &missing_track_roms,
            &["track01.bin".to_owned(), "track02.raw".to_owned()]
        )
        .is_err()
    );

    // no sheet
    let no_gdi_roms: Vec<&Rom> = vec![&t1];
    assert!(partition_gdi_roms(&no_gdi_roms, &tracks).is_err());

    // two sheets
    let two_gdi_roms: Vec<&Rom> = vec![&gdi1, &gdi2, &t1];
    assert!(partition_gdi_roms(&two_gdi_roms, &tracks).is_err());
}
