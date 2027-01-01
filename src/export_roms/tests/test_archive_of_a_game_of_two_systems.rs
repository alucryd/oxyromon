use super::*;
use crate::test_support::{TestEnv, dir_entry_names, write_zip};

const FIRST: &[(&str, &[u8])] = &[("1.rom", b"the first system's ROM")];
const SECOND: &[(&str, &[u8])] = &[("2.rom", b"the second system's ROM")];

/// Two systems have a game of this name, as a DAT of ROMs and one of disks do, and share
/// the output directory: one export puts both in its archive.
async fn assert_both_exported(is_first_archived: bool) {
    for (format, extension) in ARCHIVE_FORMATS {
        // given
        let mut env = TestEnv::new().await;
        import_loose_games(&mut env, "System 1", &[("game", FIRST)]).await;
        if is_first_archived {
            env.run(&["convert-roms", "-f", format, "-a"])
                .await
                .unwrap();
        }
        import_loose_games(&mut env, "System 2", &[("game", SECOND)]).await;
        assert_eq!(env.romfiles().await.len(), 2);
        let destination = env.tmp_directory.join("destination");
        std::fs::create_dir(&destination).unwrap();
        let name = format!("game.{extension}");
        write_zip(
            &destination.join(&name),
            &[("other.rom", b"another ROM")],
            zip::CompressionMethod::Stored,
        );

        // when
        for _ in 0..2 {
            export_over(&mut env, format, &destination).await.unwrap();
        }

        // then
        assert_archive_holds(&destination.join(&name), &[FIRST[0], SECOND[0]]).await;
        assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
    }
}

#[tokio::test]
async fn test_loose_files() {
    assert_both_exported(false).await;
}

/// An archive of the second system that is copied whole replaces the first system's.
#[tokio::test]
async fn test_loose_file_and_archive() {
    for (format, extension) in ARCHIVE_FORMATS {
        // given
        let mut env = TestEnv::new().await;
        import_loose_games(&mut env, "System 1", &[("game", FIRST)]).await;
        import_loose_games(&mut env, "System 2", &[("game", SECOND)]).await;
        env.run(&["convert-roms", "-f", format, "-s", "System 2", "-a"])
            .await
            .unwrap();
        let destination = env.tmp_directory.join("destination");

        // when
        export_over(&mut env, format, &destination).await.unwrap();

        // then
        let name = format!("game.{extension}");
        assert_archive_holds(&destination.join(&name), SECOND).await;
        assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
    }
}

/// The first system's archive is copied whole.
#[tokio::test]
async fn test_archive_and_loose_file() {
    assert_both_exported(true).await;
}
