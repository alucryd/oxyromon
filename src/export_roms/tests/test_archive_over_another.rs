use super::*;
use crate::test_support::{TestEnv, dir_entry_names, write_zip};

const ROMS: &[(&str, &[u8])] = &[("1.rom", b"the first ROM"), ("2.rom", b"the second ROM")];

/// Exports `env` twice, the first time over an archive of something else, and returns
/// the directory it went to.
async fn export_twice(env: &mut TestEnv, format: &str, archive_name: &str) -> PathBuf {
    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir(&destination).unwrap();
    // whatever its name says: it is replaced, not read
    write_zip(
        &destination.join(archive_name),
        &[("other.rom", b"another ROM")],
        zip::CompressionMethod::Stored,
    );
    for _ in 0..2 {
        export_over(env, format, &destination).await.unwrap();
    }
    destination
}

#[tokio::test]
async fn test_loose_files() {
    for (format, extension) in ARCHIVE_FORMATS {
        // given
        let mut env = TestEnv::new().await;
        import_loose_games(&mut env, "Test System", &[("Game", ROMS)]).await;
        let name = format!("Game.{extension}");

        // when
        let destination = export_twice(&mut env, format, &name).await;

        // then
        assert_archive_holds(&destination.join(&name), ROMS).await;
        assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
    }
}

#[tokio::test]
async fn test_archive_of_another_type() {
    for ((format, extension), (other_format, _)) in [
        (ARCHIVE_FORMATS[0], ARCHIVE_FORMATS[1]),
        (ARCHIVE_FORMATS[1], ARCHIVE_FORMATS[0]),
    ] {
        // given
        let mut env = TestEnv::new().await;
        import_loose_games(&mut env, "Test System", &[("Game", ROMS)]).await;
        env.run(&["convert-roms", "-f", other_format, "-a"])
            .await
            .unwrap();
        assert_eq!(env.romfiles().await.len(), 1);
        let name = format!("Game.{extension}");

        // when
        let destination = export_twice(&mut env, format, &name).await;

        // then
        assert_archive_holds(&destination.join(&name), ROMS).await;
        assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
    }
}

#[tokio::test]
async fn test_cd_chd() {
    for (format, extension) in ARCHIVE_FORMATS {
        // given
        let mut env =
            TestEnv::with_games_in_chds(&[("Game A.cue", false), ("Game A.bin", true)]).await;
        let name = format!("Game A.{extension}");

        // when
        let destination = export_twice(&mut env, format, &name).await;

        // then the sheet and the track are in one archive
        let entries = parse_archive_entries(&destination.join(&name))
            .await
            .unwrap();
        let entries: Vec<&str> = entries.iter().map(|(name, ..)| name.as_str()).collect();
        assert_eq!(entries, ["Game A.cue", "Game A.bin"], "{format}");
        assert_eq!(
            dir_entry_names(&destination),
            HashSet::from([name, format!("Game B.{extension}")])
        );
    }
}

/// A disc that is a single file, as every other compressed disc is.
#[tokio::test]
async fn test_cso() {
    for (format, extension) in ARCHIVE_FORMATS {
        // given
        let mut env = TestEnv::with_dat(crate::test_support::DAT).await;
        let cso = env.fixture("Test Game (USA, Europe).cso").await;
        env.import_roms(&[&cso]).await;
        let name = format!("Test Game (USA, Europe) (ISO).{extension}");

        // when
        let destination = export_twice(&mut env, format, &name).await;

        // then
        let entries = parse_archive_entries(&destination.join(&name))
            .await
            .unwrap();
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
    }
}

#[tokio::test]
async fn test_several_ores() {
    const DISKS: [&str; 2] = [
        "Test Game (Europe) (Disk 1).ipf",
        "Test Game (Europe) (Disk 2).ipf",
    ];
    for (format, extension) in ARCHIVE_FORMATS {
        // given
        let mut env = TestEnv::with_dat("Commodore - Amiga (20261125).dat").await;
        env.import_disk_ores("amiga", &DISKS).await;
        assert_eq!(env.romfiles().await.len(), 2);
        let name = format!("Test Game (Europe).{extension}");

        // when
        let destination = export_twice(&mut env, format, &name).await;

        // then both disks are in one archive
        let disks = DISKS.map(|disk| std::fs::read(env.fixture_source(disk)).unwrap());
        assert_archive_holds(
            &destination.join(&name),
            &[(DISKS[0], &disks[0]), (DISKS[1], &disks[1])],
        )
        .await;
        assert_eq!(dir_entry_names(&destination), HashSet::from([name]));
    }
}
