use super::outcome::{ImportSummary, Outcome};
use super::*;
use crate::test_support::{RecordingTerm, TestEnv, write_zip};

const DISC: (&str, &[u8]) = ("disc.bin", b"the disc");
const SHEET: (&str, &[u8]) = ("disc.cue", b"its sheet");
const CART: (&str, &[u8]) = ("cart.rom", b"the cartridge");
const TWIN: (&str, &[u8]) = ("twin.rom", b"in two games");
const UNKNOWN: (&str, &[u8]) = ("unknown.rom", b"in no game");
const OTHER: (&str, &[u8]) = ("other.rom", b"in no game either");

async fn library() -> TestEnv {
    let mut env = TestEnv::new().await;
    env.import_games_dat(
        "System",
        "1",
        &[
            ("Disc", &[DISC, SHEET]),
            ("Cart", &[CART]),
            ("Twin A", &[TWIN]),
            ("Twin B", &[TWIN]),
        ],
    )
    .await;
    env
}

fn write(env: &TestEnv, (name, data): (&str, &[u8])) -> PathBuf {
    let path = env.tmp_directory.join(name);
    std::fs::write(&path, data).unwrap();
    path
}

async fn stored_roms(env: &mut TestEnv) -> usize {
    let (_, roms) = env.rows().await;
    roms.iter().filter(|(_, romfile)| romfile.is_some()).count()
}

/// The outcome of an import of `paths`, checked to agree with the library.
async fn import_paths(env: &mut TestEnv, paths: &[&Path]) -> ImportSummary {
    let before = stored_roms(env).await;
    let mut args = vec!["import-roms", "--unattended", "skip"];
    args.extend(paths.iter().map(|path| path.to_str().unwrap()));
    let matches = subcommand().get_matches_from(args);
    let summary = import(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    assert_eq!(summary.roms, stored_roms(env).await - before);
    for romfile in env.romfiles().await {
        assert!(env.romfile_path(&romfile).is_file());
    }
    summary
}

#[tokio::test]
async fn test_mixed_zip() {
    let mut env = library().await;
    let zip = env.tmp_directory.join("mixed.zip");
    write_zip(&zip, &[DISC, TWIN, UNKNOWN], zip::CompressionMethod::Stored);

    let summary = import_paths(&mut env, &[&zip]).await;

    let [input] = summary.inputs.as_slice() else {
        panic!("one archive is one input: {summary:?}");
    };
    assert_eq!(input.outcome, Outcome::Added);
    let members: Vec<_> = input.members.iter().map(|member| member.outcome).collect();
    assert_eq!(
        members,
        [Outcome::Added, Outcome::NeedsChoice, Outcome::Unmatched]
    );
    assert_eq!(
        summary.message(),
        "Imported \"Disc\", still incomplete. 3 files in mixed.zip: 1 added, \
         1 to choose a match for, 1 without a match."
    );
}

/// An archive added in part keeps why the rest of it was not.
#[tokio::test]
async fn test_partly_failed_zip() {
    let mut env = library().await;
    let system_directory = env.rom_directory.join("System");
    std::fs::create_dir_all(&system_directory).unwrap();
    std::fs::write(system_directory.join(DISC.0), "another file").unwrap();
    let zip = env.tmp_directory.join("part.zip");
    write_zip(&zip, &[DISC, CART], zip::CompressionMethod::Stored);

    let summary = import_paths(&mut env, &[&zip]).await;

    let input = &summary.inputs[0];
    assert_eq!(input.outcome, Outcome::Added);
    assert_eq!(
        input.reason.as_deref(),
        Some("another file is already at \"disc.bin\"")
    );
    let members: Vec<_> = input.members.iter().map(|member| member.outcome).collect();
    assert_eq!(members, [Outcome::Failed, Outcome::Added]);
}

/// A file that breaks the import of its folder is told apart without the path
/// its error names.
#[tokio::test]
async fn test_broken_file_in_folder() {
    let mut env = library().await;
    let folder = env.tmp_directory.join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("broken.zip"), b"PK\x03\x04 and nothing else").unwrap();

    let summary = import_paths(&mut env, &[&folder]).await;

    let input = &summary.inputs[0];
    assert_eq!(input.outcome, Outcome::Failed);
    let reason = input.reason.as_deref().unwrap();
    assert!(!reason.contains('/'), "{reason}");
}

#[tokio::test]
async fn test_partial_then_complete_game() {
    let mut env = library().await;
    let disc = write(&env, DISC);
    let sheet = write(&env, SHEET);

    let partial = import_paths(&mut env, &[&disc]).await;
    assert_eq!(partial.message(), "Imported \"Disc\", still incomplete.");
    assert!(!partial.games[0].complete);

    let whole = import_paths(&mut env, &[&sheet]).await;
    assert_eq!(whole.message(), "Imported \"Disc\".");
    assert!(whole.games[0].complete);
}

#[tokio::test]
async fn test_nothing_added() {
    let mut env = library().await;
    let cart = write(&env, CART);
    import_paths(&mut env, &[&cart]).await;
    let taken = env.rom_directory.join("System").join(DISC.0);
    std::fs::write(&taken, "another file").unwrap();

    for (file, outcome, message) in [
        (
            CART,
            Outcome::Present,
            "cart.rom is already in the library. Nothing added.",
        ),
        (
            UNKNOWN,
            Outcome::Unmatched,
            "No match for unknown.rom. Nothing added.",
        ),
        (
            TWIN,
            Outcome::NeedsChoice,
            "twin.rom has several matches. Nothing added.",
        ),
        (
            DISC,
            Outcome::Failed,
            "disc.bin: another file is already at \"disc.bin\". Nothing added.",
        ),
        (
            ("empty.rom", b"".as_slice()),
            Outcome::Failed,
            "empty.rom: the file is empty. Nothing added.",
        ),
    ] {
        let path = write(&env, file);
        let summary = import_paths(&mut env, &[&path]).await;
        assert_eq!(summary.inputs[0].outcome, outcome);
        assert!(summary.games.is_empty());
        assert_eq!(summary.message(), message);
    }
}

/// Each file is warned of once, not once per hash, and the summary counts them.
#[tokio::test]
async fn test_unmatched_batch() {
    let mut env = library().await;
    let (progress_bar, screen) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let paths = [write(&env, UNKNOWN), write(&env, OTHER)];

    env.run(&[
        "import-roms",
        paths[0].to_str().unwrap(),
        paths[1].to_str().unwrap(),
    ])
    .await
    .unwrap();

    let output = screen.contents();
    assert_eq!(output.matches("No match").count(), 2, "{output}");
    assert!(
        output.contains("Nothing added. 2 files: 2 without a match."),
        "{output}"
    );
    assert_eq!(stored_roms(&mut env).await, 0);
}

/// Two systems searched for one file count it once, by what the one that
/// knows it says.
#[tokio::test]
async fn test_several_systems() {
    let mut env = library().await;
    env.import_games_dat("Second System", "1", &[("Other", &[OTHER])])
        .await;
    let zip = env.tmp_directory.join("both.zip");
    write_zip(&zip, &[DISC, OTHER], zip::CompressionMethod::Stored);
    let matches = subcommand().get_matches_from([
        "import-roms",
        "-s",
        "%System",
        "-u",
        "skip",
        zip.to_str().unwrap(),
    ]);

    let summary = import(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    assert_eq!(summary.inputs.len(), 1);
    assert_eq!((summary.roms, summary.games.len()), (2, 2));
    assert_eq!(summary.message(), "Imported 2 ROMs of 2 games.");
}
