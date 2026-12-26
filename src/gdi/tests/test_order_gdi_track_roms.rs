use super::*;

/// Orders `roms` by a sheet of `track_names`, and returns their ids.
fn order(roms: &[Rom], track_names: &[&str]) -> Option<Vec<i64>> {
    let mut sheet = format!("{}\n", track_names.len());
    for (i, track_name) in track_names.iter().enumerate() {
        sheet.push_str(&format!(
            "{} {} 4 2352 \"{track_name}\" 0\n",
            i + 1,
            i * 450
        ));
    }
    let roms: Vec<&Rom> = roms.iter().collect();
    let ordered_roms = order_gdi_track_roms(&roms, &sheet)?;
    Some(ordered_roms.iter().map(|rom| rom.id).collect())
}

#[test]
fn test_order_of_the_sheet() {
    let roms = [rom(1, "audio.raw"), rom(2, "high.iso"), rom(3, "low.iso")];
    assert_eq!(
        order(&roms, &["low.iso", "audio.raw", "high.iso"]),
        Some(vec![3, 1, 2])
    );
}

#[test]
fn test_names_alike_but_for_case() {
    // the ROM named as the sheet does is taken before one named alike but for case
    let roms = [
        rom(1, "TRACK 02.RAW"),
        rom(2, "Track 02.raw"),
        rom(3, "track01.iso"),
    ];
    assert_eq!(
        order(&roms, &["TRACK01.ISO", "Track 02.raw", "track 02.raw"]),
        Some(vec![3, 2, 1])
    );
}

#[test]
fn test_companion_left_over() {
    let roms = [
        rom(1, "IP.BIN"),
        rom(2, "track02.raw"),
        rom(3, "track01.bin"),
    ];
    let roms: Vec<&Rom> = roms.iter().collect();
    let sheet = "2\n1 0 4 2352 TRACK01.bin 0\n2 450 0 2352 track02.raw 0\n";

    let (track_roms, left) = find_gdi_track_roms(&roms, sheet).unwrap();

    let track_roms: Vec<(&str, i64)> = track_roms
        .iter()
        .map(|(track, rom)| (track.name.as_str(), rom.id))
        .collect();
    assert_eq!(track_roms, [("TRACK01.bin", 3), ("track02.raw", 2)]);
    assert_eq!(left.iter().map(|rom| rom.id).collect::<Vec<_>>(), [1]);
}

#[test]
fn test_other_tracks() {
    let roms = [rom(1, "track01.bin"), rom(2, "track02.raw")];

    // a track the sheet lists is missing
    assert!(order(&roms, &["track01.bin", "track02.raw", "track03.bin"]).is_none());
    // the sheet leaves one out
    assert!(order(&roms, &["track01.bin"]).is_none());
    // or lists one twice
    assert!(order(&roms, &["track01.bin", "track01.bin"]).is_none());
}
