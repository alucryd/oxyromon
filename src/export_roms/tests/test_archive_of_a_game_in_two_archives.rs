use super::*;
use crate::test_support::{TestEnv, dir_entry_names};

const ROMS: &[(&str, &[u8])] = &[("1.rom", b"the first ROM"), ("2.rom", b"the second ROM")];

/// A game whose ROMs are in an archive each, of these `types`, under the game's name.
async fn game_in_two_archives(types: [archive::ArchiveType; 2]) -> TestEnv {
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "1", &[("Game", ROMS)])
        .await;
    let system = env.system().await;
    let roms = find_roms(&mut env.connection).await;
    for (((name, data), rom), archive_type) in ROMS.iter().zip(&roms).zip(types) {
        assert_eq!(rom.name, *name);
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, data).unwrap();
        let archive = CommonRomfile::from_path(&path)
            .unwrap()
            .to_archive(
                &env.progress_bar,
                &env.tmp_directory,
                &env.rom_directory,
                "Game",
                &archive_type,
                &ArchiveCompression::Default,
                false,
            )
            .await
            .unwrap();
        let romfile_id = archive
            .romfile
            .create(
                &mut env.connection,
                &env.progress_bar,
                RomfileType::Romfile,
                Some(system.id),
            )
            .await
            .unwrap();
        update_rom_romfile(&mut env.connection, rom.id, Some(romfile_id)).await;
    }
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    env
}

/// The archive of the type asked for is copied whole, and the other one's ROM joins the
/// copy, which has the game's name, whichever of them is the first.
#[tokio::test]
async fn test() {
    use archive::ArchiveType::{Sevenzip, Zip};
    for (format, extension) in ARCHIVE_FORMATS {
        for (types, formats) in [
            ([Zip, Sevenzip], ["ZIP", "7Z"]),
            ([Sevenzip, Zip], ["7Z", "ZIP"]),
        ] {
            // given
            let mut env = game_in_two_archives(types).await;
            let destination = env.tmp_directory.join("destination");

            // when
            for _ in 0..2 {
                export_over(&mut env, format, &destination).await.unwrap();
            }

            // then
            let copied = formats.iter().position(|other| *other == format).unwrap();
            let name = format!("Game.{extension}");
            assert_archive_holds(&destination.join(&name), &[ROMS[copied], ROMS[1 - copied]]).await;
            assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
        }
    }
}
