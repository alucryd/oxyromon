use super::*;

fn rom(id: i64, name: &str, game_id: i64) -> Rom {
    Rom {
        id,
        name: name.to_string(),
        bios: false,
        disk: false,
        size: 1,
        crc: None,
        md5: None,
        sha1: None,
        rom_status: None,
        game_id,
        romfile_id: None,
        parent_id: None,
        original: false,
    }
}

/// The ID of the ROM picked, or how many are left to choose from.
fn pick(
    roms: Vec<Rom>,
    imported: &[i64],
    name: Option<&str>,
    unattended_first: bool,
) -> std::result::Result<i64, usize> {
    let game_ids = imported.iter().copied().collect();
    pick_rom(roms, &game_ids, name, unattended_first)
        .map(|rom| rom.id)
        .map_err(|roms| roms.len())
}

#[test]
fn a_games_only_match_or_its_namesake() {
    let one_game = || vec![rom(1, "a.bin", 1), rom(2, "b.bin", 1)];
    assert_eq!(pick(vec![rom(1, "a.bin", 1)], &[], None, false), Ok(1));
    assert_eq!(pick(one_game(), &[], Some("b.bin"), false), Ok(2));
    assert_eq!(pick(one_game(), &[], Some("c.bin"), false), Ok(1));
    assert_eq!(pick(one_game(), &[], None, false), Ok(1));
    assert_eq!(pick(vec![], &[], Some("a.bin"), true), Err(0));
}

#[test]
fn several_games_need_a_hint() {
    let games = || {
        vec![
            rom(1, "Alpha.bin", 1),
            rom(2, "Beta.bin", 2),
            rom(3, "Gamma.bin", 3),
        ]
    };
    // a game imported by this run, before the closest name
    assert_eq!(pick(games(), &[3], None, false), Ok(3));
    assert_eq!(pick(games(), &[3], Some("beta 1.bin"), true), Ok(3));
    // the closest name, only when asked to take one
    assert_eq!(pick(games(), &[], Some("beta 1.bin"), true), Ok(2));
    assert_eq!(pick(games(), &[], Some("beta 1.bin"), false), Err(3));
    assert_eq!(pick(games(), &[], None, true), Err(3));
}
