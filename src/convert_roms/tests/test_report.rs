use super::report::{Report, plan};
use super::*;
use crate::test_support::GameRoms;

/// A system of a cartridge ROM ORE takes, loose, one in a ZIP, and one that is
/// incomplete.
async fn mixed() -> TestEnv {
    let mut env = TestEnv::new().await;
    let games: [GameRoms<'_>; 3] = [
        ("Loose", &[("Loose.rom", b"loose")]),
        ("Zipped", &[("Zipped.rom", b"zipped")]),
        ("Partial", &[("a.rom", b"a"), ("b.rom", b"b")]),
    ];
    env.import_games_dat("Test System", "1", &games).await;
    for (name, data) in [("Zipped.rom", b"zipped".as_slice()), ("a.rom", b"a")] {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, data).unwrap();
        env.import_roms(&[&path]).await;
    }
    env.run(&["convert-roms", "-a", "-f", "ZIP"]).await.unwrap();
    let path = env.tmp_directory.join("Loose.rom");
    std::fs::write(&path, b"loose").unwrap();
    env.import_roms(&[&path]).await;
    env
}

async fn converted(env: &mut TestEnv, format: &str) -> Report {
    let matches = subcommand().get_matches_from(["convert-roms", "-a", "-f", format]);
    let mut report = Report::weighing();
    convert(
        &mut env.connection,
        &matches,
        &env.progress_bar,
        &mut report,
    )
    .await
    .unwrap();
    report
}

#[tokio::test]
async fn test_mixed_system() {
    // given
    let mut env = mixed().await;
    let system = env.system().await;

    // when what a conversion would find is asked
    let plan = plan(&mut env.connection, &system).await.unwrap();

    // then each format counts the complete games by what it does to them
    let plan = serde_json::json!(
        plan.targets
            .iter()
            .map(|t| (&t.format, t.convertible, t.already, t.unsupported))
            .collect::<Vec<_>>()
    );
    let plan = plan.as_array().unwrap();
    for expected in [
        serde_json::json!(["ORIGINAL", 1, 1, 0]),
        serde_json::json!(["ZIP", 1, 1, 0]),
        serde_json::json!(["7Z", 2, 0, 0]),
        serde_json::json!(["CHD", 0, 0, 2]),
    ] {
        assert!(plan.contains(&expected), "{expected} in {plan:?}");
    }

    // and a conversion does the same
    let report = converted(&mut env, "CHD").await.to_json();
    assert_eq!(report["converted"], 0);
    assert_eq!(report["bytes_before"], report["bytes_after"]);
    assert_eq!(report["sections"][0]["count"], 2);
    let skipped = report["sections"][0]["files"].as_array().unwrap();
    let reasons: Vec<&str> = skipped
        .iter()
        .map(|file| file["reason"].as_str().unwrap())
        .collect();
    assert!(
        reasons.contains(&"ZIP does not convert to CHD"),
        "{reasons:?}"
    );
    let report = converted(&mut env, "ZIP").await.to_json();
    assert_eq!(report["converted"], 1);
    assert_eq!(report["already"], 1);
    assert_eq!(report["sections"], serde_json::json!([]));
    let message = converted(&mut env, "7Z").await.message();
    assert!(message.starts_with("2 converted. "), "{message}");
}

/// A game whose file fails its check is a failure, not a mere skip, and keeps
/// its file.
#[tokio::test]
async fn test_failed_check() {
    let mut env = mixed().await;
    let system = env.system().await;
    let path = env.system_directory(&system).await.join("Loose.rom");
    std::fs::write(&path, b"wrong").unwrap();

    let report = converted(&mut env, "7Z").await.to_json();

    assert_eq!(report["converted"], 1, "{report}");
    let section = &report["sections"][0];
    assert_eq!(section["status"], "failed", "{report}");
    assert_eq!(section["files"][0]["path"], "Loose");
    assert!(path.is_file());
}

/// A game of two loose files, the second of which can be moved to Trash.
async fn of_two_files() -> TestEnv {
    let mut env = TestEnv::new().await;
    let games: [GameRoms<'_>; 1] = [("Two", &[("a.rom", b"a"), ("b.rom", b"b")])];
    env.import_games_dat("Test System", "1", &games).await;
    for (name, data) in [("a.rom", b"a"), ("b.rom", b"b")] {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, data).unwrap();
        env.import_roms(&[&path]).await;
    }
    env
}

/// Two loose files are no JB folder, which only a game with an IRD has.
#[tokio::test]
async fn test_loose_files_are_not_a_jb_folder() {
    let mut env = of_two_files().await;
    let system = env.system().await;

    let plan = plan(&mut env.connection, &system).await.unwrap();

    let jb = plan.targets.iter().find(|t| t.format == "JB").unwrap();
    assert_eq!((jb.convertible, jb.already, jb.unsupported), (0, 0, 1));
    let report = converted(&mut env, "JB").await.to_json();
    assert_eq!(report["sections"][0]["status"], "skipped", "{report}");
}

/// Files found damaged before converting are not told as a converted file
/// that was deleted: there was none.
#[tokio::test]
async fn test_damaged_source() {
    let mut env = of_two_files().await;
    let system = env.system().await;
    let path = env.system_directory(&system).await.join("b.rom");
    std::fs::write(&path, b"x").unwrap();
    env.trash(&path).await;

    let report = converted(&mut env, "ZIP").await.to_json();

    let section = &report["sections"][0];
    assert_eq!(section["status"], "failed", "{report}");
    assert_eq!(
        section["files"][0]["reason"],
        "One of its files does not match the DAT"
    );
}

/// What the plan counts as convertible of a game holding `rom`, archived or not.
async fn convertible(rom: &str, archived: bool, formats: &[(&str, i64)]) {
    let mut env = TestEnv::new().await;
    let games: [GameRoms<'_>; 1] = [("Image", &[(rom, b"image")])];
    env.import_games_dat("Test System", "1", &games).await;
    let path = env.tmp_directory.join(rom);
    std::fs::write(&path, b"image").unwrap();
    env.import_roms(&[&path]).await;
    if archived {
        env.run(&["convert-roms", "-a", "-f", "ZIP"]).await.unwrap();
    }
    let system = env.system().await;

    let plan = plan(&mut env.connection, &system).await.unwrap();

    for (format, expected) in formats {
        let target = plan.targets.iter().find(|t| t.format == *format).unwrap();
        assert_eq!(target.convertible, *expected, "{rom} to {format}");
    }
}

/// Only the conversions to CHD and WUX take an image whose extension is upper
/// case, and only from an archive: the plan says as much of each.
#[tokio::test]
async fn test_upper_case_image() {
    let formats = [("CHD", 1), ("WUX", 1), ("CSO", 0), ("RVZ", 0)];
    convertible("Image.ISO", true, &formats).await;
    convertible("Image.ISO", false, &formats.map(|(format, _)| (format, 0))).await;
    let formats = formats.map(|(format, _)| (format, 1));
    convertible("Image.iso", true, &formats).await;
    convertible("Image.iso", false, &formats).await;
}

/// A hard disk or a laserdisc converts to CHD, by the name it usually has.
#[tokio::test]
async fn test_hard_disk_and_laserdisc() {
    for archived in [true, false] {
        for rom in ["disk.rdsk", "disk.HDF", "disc.riff", "disc.avi"] {
            convertible(rom, archived, &[("CHD", 1), ("CSO", 0)]).await;
        }
        convertible("cartridge.bin", archived, &[("CHD", 0)]).await;
    }
}
