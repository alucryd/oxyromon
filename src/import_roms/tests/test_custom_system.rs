use super::custom_system::*;
use super::outcome::Outcome;
use super::*;
use crate::test_support::write_zip;

#[tokio::test]
async fn test_adds_the_file_once() {
    let mut env = custom_library().await;
    let path = write(&env, NEW);

    let summary = import_with(&mut env, &["-s", "System"], &path).await;

    assert_eq!(
        summary.message(),
        "Added \"New Game (Europe)\" as a new game."
    );
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let game = games.iter().find(|game| game.name != "Known").unwrap();
    assert!(game.custom);
    assert_eq!(game.regions, "EU");
    assert_eq!(game.completion, Completion::Full as i64);
    assert!(!path.exists());
    assert!(env.rom_directory.join("System").join(NEW.0).is_file());

    // and again, under another name
    let path = write(&env, ("copy.rom", NEW.1));
    let summary = import_with(&mut env, &["-s", "System"], &path).await;
    assert_eq!(summary.inputs[0].outcome, Outcome::Present);
    assert_eq!(games_of(&mut env, "System").await.len(), 2);
}

/// Two copies of a new file in one folder are one game, and a known file is
/// matched as in any system.
#[tokio::test]
async fn test_folder() {
    let mut env = custom_library().await;
    let folder = env.tmp_directory.join("folder");
    std::fs::create_dir(&folder).unwrap();
    for (name, data) in [KNOWN, NEW, ("copy.rom", NEW.1), ("other.rom", b"another")] {
        std::fs::write(folder.join(name), data).unwrap();
    }

    let summary = import_with(&mut env, &["-s", "System"], &folder).await;

    assert_eq!(
        summary.message(),
        "Imported 3 ROMs of 3 games, 2 of them new. 4 files: 3 added, 1 already present."
    );
    assert_eq!(games_of(&mut env, "System").await.len(), 3);
}

#[tokio::test]
async fn test_name_taken() {
    let mut env = custom_library().await;
    // a file with the name of a game the system has
    let path = write(&env, ("Known.bin", b"another dump"));

    let summary = import_with(&mut env, &["-s", "System"], &path).await;

    assert_eq!(summary.inputs[0].outcome, Outcome::Failed);
    assert_eq!(
        summary.inputs[0].reason.as_deref(),
        Some("\"Known\" already names another game of the system")
    );
    assert_eq!(games_of(&mut env, "System").await, ["Known"]);
    assert!(path.exists());
}

/// Only the files of an archive are games, once it is extracted.
#[tokio::test]
async fn test_archive() {
    let mut env = custom_library().await;
    let zip = env.tmp_directory.join("new.zip");
    let stored = zip::CompressionMethod::Stored;
    write_zip(&zip, &[KNOWN, NEW], stored);
    let unknown = env.tmp_directory.join("unknown.zip");
    write_zip(&unknown, &[("other.rom", b"another")], stored);

    let refused = import_with(&mut env, &["-s", "System"], &unknown).await;
    assert_eq!(refused.inputs[0].outcome, Outcome::Failed);
    assert_eq!(
        refused.inputs[0].reason.as_deref(),
        Some("only what it holds can be added as a new game, extract it first")
    );
    assert_eq!(games_of(&mut env, "System").await, ["Known"]);

    let summary = import_with(&mut env, &["-x", "-s", "System"], &zip).await;
    let [input] = summary.inputs.as_slice() else {
        panic!("one archive is one input: {summary:?}");
    };
    assert_eq!(input.name, "new.zip");
    assert_eq!(input.outcome, Outcome::Added);
    assert_eq!(input.members.len(), 2);
    assert!(
        input
            .members
            .iter()
            .all(|member| member.outcome == Outcome::Added)
    );
    assert_eq!(games_of(&mut env, "System").await.len(), 2);
}
