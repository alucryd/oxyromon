use super::*;
use crate::test_support::{
    SyntheticGdiGame, SyntheticGdiSpec, TestEnv, dir_entry_names, write_zip,
};

const FILES: [&str; 4] = ["disc.gdi", "track01.bin", "track02.raw", "track03.bin"];

/// Adds a set named "Game", its tracks in a CHD, as the one game of `system`.
async fn import_set_in_chd(env: &mut TestEnv, system: &str, seed: u8) -> SyntheticGdiGame {
    let spec = SyntheticGdiSpec {
        game_name: "Game",
        seed,
        ..Default::default()
    };
    let mut set = env.create_synthetic_gdi_set(system, &[spec]);
    let game = set.games.remove(0);
    for args in [
        &["import-dats", set.dat_path.to_str().unwrap()][..],
        &["import-roms", "-s", system, game.zip_path.to_str().unwrap()],
        &["convert-roms", "-s", system, "-a", "-f", "CHD"],
    ] {
        env.run(args).await.unwrap();
    }
    game
}

/// A set and the game of another system that has its name share an archive, as two other
/// games do, and what an earlier export left there is replaced.
#[tokio::test]
async fn test_set_and_another_game() {
    const ROM: (&str, &[u8]) = ("1.rom", b"the other system's ROM");
    for (format, extension) in ARCHIVE_FORMATS {
        for is_set_first in [false, true] {
            // given
            let mut env = TestEnv::new().await;
            if !is_set_first {
                import_loose_games(&mut env, "Other System", &[("Game", &[ROM])]).await;
            }
            let game = import_set_in_chd(&mut env, "Sega - Dreamcast", 1).await;
            if is_set_first {
                import_loose_games(&mut env, "Other System", &[("Game", &[ROM])]).await;
            }
            let destination = new_destination(&env, "export");
            let name = format!("Game.{extension}");
            write_zip(
                &destination.join(&name),
                &[("other.rom", b"another ROM")],
                zip::CompressionMethod::Stored,
            );

            // when
            for _ in 0..2 {
                export_gdi_games(&mut env, &[format], &destination).await;
            }

            // then
            let files = FILES.map(|name| std::fs::read(game.folder.join(name)).unwrap());
            let mut roms: Vec<(&str, &[u8])> = FILES
                .into_iter()
                .zip(files.iter().map(Vec::as_slice))
                .collect();
            roms.insert(if is_set_first { roms.len() } else { 0 }, ROM);
            assert_archive_holds(&destination.join(&name), &roms).await;
            assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
        }
    }
}

/// A ZIP does not take two files of one name: the second system's set is skipped, and the
/// first one's stays.
#[tokio::test]
async fn test_two_sets_to_zip() {
    // given
    let mut env = TestEnv::new().await;
    let game = import_set_in_chd(&mut env, "Sega - Dreamcast", 1).await;
    let files = FILES.map(|name| std::fs::read(game.folder.join(name)).unwrap());
    import_set_in_chd(&mut env, "Sega - Naomi GD-ROM", 2).await;
    let destination = new_destination(&env, "export");

    // when
    let output = export_gdi_games(&mut env, &["ZIP"], &destination).await;

    // then
    assert!(output.contains("Failed to export \"Game\""), "{output}");
    let roms: Vec<(&str, &[u8])> = FILES
        .into_iter()
        .zip(files.iter().map(Vec::as_slice))
        .collect();
    assert_archive_holds(&destination.join("Game.zip"), &roms).await;
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from(["Game.zip".to_owned()])
    );
}
