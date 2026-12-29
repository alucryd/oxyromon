use super::merged_fixture::*;
use super::outcome::{
    ImportSummary, Outcome, RUN, finish_input, note_failure, note_member, note_member_rom,
    note_present, note_stored, summarize,
};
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

/// A failure undoes only what was not committed, and says why beside what was
/// added; it says nothing of a member with an outcome of its own.
#[tokio::test]
async fn test_failure_after_a_commit() {
    let mut env = library().await;
    let cart = write(&env, CART);
    let all = find_roms(&mut env.connection).await;
    import_paths(&mut env, &[&cart]).await;
    let rom = |name: &str| all.iter().find(|rom| rom.name == name).unwrap();

    let connection = &mut env.connection;
    let summary = RUN
        .scope(RefCell::default(), async {
            for (name, _) in [CART, DISC, SHEET] {
                note_member(name);
                note_member_rom(rom(name));
            }
            note_present();
            // the disc's row was rolled back, the cartridge's was not
            note_stored([rom(CART.0), rom(DISC.0)]);
            let failed: Result<()> = Err(anyhow::anyhow!("no space"));
            finish_input(connection, Path::new("/library/title.zip"), &failed).await;
            summarize(connection).await
        })
        .await;

    assert_eq!(summary.roms, 1);
    let members = summary.inputs[0].members.iter();
    let members: Vec<_> = members.map(|member| member.outcome).collect();
    assert_eq!(members, [Outcome::Added, Outcome::Failed, Outcome::Present]);
    assert_eq!(
        summary.message(),
        "Imported \"Cart\". title.zip: it could not be read or stored. 3 files in title.zip: \
         1 added, 1 failed, 1 already present."
    );
}

/// A ROM imported again, then rolled back, keeps its old file: nothing is added.
#[tokio::test]
async fn test_failure_of_a_forced_import() {
    let mut env = library().await;
    let cart = write(&env, CART);
    import_paths(&mut env, &[&cart]).await;
    let roms = find_roms(&mut env.connection).await;
    let rom = roms.iter().find(|rom| rom.name == CART.0).unwrap();

    let connection = &mut env.connection;
    let summary = RUN
        .scope(RefCell::default(), async {
            note_stored([rom]);
            let failed: Result<()> = Err(anyhow::anyhow!("no space"));
            finish_input(connection, Path::new(CART.0), &failed).await;
            summarize(connection).await
        })
        .await;

    assert_eq!(summary.roms, 0);
    assert_eq!(summary.inputs[0].outcome, Outcome::Failed);
}

/// `--extract` tells of the archive it was given, not of what it was extracted to.
#[tokio::test]
async fn test_extracted_archive() {
    let mut env = library().await;
    let zip = env.tmp_directory.join("extracted.zip");
    write_zip(&zip, &[CART, UNKNOWN], zip::CompressionMethod::Stored);
    let matches =
        subcommand().get_matches_from(["import-roms", "--extract", zip.to_str().unwrap()]);

    let summary = import(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    assert_eq!(
        summary.message(),
        "Imported \"Cart\". 2 files in extracted.zip: 1 added, 1 without a match."
    );
    let members = summary.inputs[0].members.iter();
    let members: Vec<_> = members.map(|member| member.name.as_str()).collect();
    assert_eq!(members, [CART.0, UNKNOWN.0]);
}

/// An archive given twice is one input, which keeps what the first run added.
#[tokio::test]
async fn test_extracted_archive_given_twice() {
    let mut env = library().await;
    let zip = env.tmp_directory.join("extracted.zip");
    write_zip(&zip, &[CART, UNKNOWN], zip::CompressionMethod::Stored);
    let path = zip.to_str().unwrap();
    let matches = subcommand().get_matches_from(["import-roms", "--extract", path, path]);

    let summary = import(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    let [input] = summary.inputs.as_slice() else {
        panic!("one archive is one input: {summary:?}");
    };
    assert_eq!(input.outcome, Outcome::Added);
    let members: Vec<_> = input.members.iter().map(|member| member.outcome).collect();
    assert_eq!(members, [Outcome::Added, Outcome::Unmatched]);
}

/// Two members of one name keep an outcome each when several systems are searched.
#[tokio::test]
async fn test_members_of_one_name() {
    let mut env = library().await;
    let path = Path::new("twice.zip");
    let outcomes = RUN
        .scope(Default::default(), async {
            for present in [0, 1] {
                for index in 0..2 {
                    note_member("same.rom");
                    if index == present {
                        note_present();
                    }
                }
                finish_input(&mut env.connection, path, &Ok(())).await;
            }
            summarize(&mut env.connection).await
        })
        .await;

    let members = outcomes.inputs[0].members.iter();
    let members: Vec<_> = members.map(|member| member.outcome).collect();
    assert_eq!(members, [Outcome::Present, Outcome::Present]);
}

/// Why a member failed is kept whichever system was searched first, and a
/// failure is forgotten once another system has the whole file.
#[tokio::test]
async fn test_reason_of_several_systems() {
    let mut env = library().await;
    let failed: Result<()> = Err(anyhow::anyhow!("no such file"));
    let summary = RUN
        .scope(Default::default(), async {
            for (path, order) in [("a.zip", [true, false]), ("b.zip", [false, true])] {
                for is_failed in order {
                    note_member("one.rom");
                    if is_failed {
                        note_member("two.rom");
                        note_failure("a reason");
                    } else {
                        note_present();
                    }
                    finish_input(&mut env.connection, Path::new(path), &Ok(())).await;
                }
            }
            let path = Path::new("whole.rom");
            finish_input(&mut env.connection, path, &failed).await;
            let mut roms = find_roms(&mut env.connection).await;
            let (rom, other) = (roms.remove(0), roms.remove(0));
            note_stored([&rom]);
            finish_input(&mut env.connection, path, &Ok(())).await;
            let path = Path::new("whole.zip");
            for is_failed in [true, false] {
                note_member("one.rom");
                note_member_rom(&rom);
                note_member("two.rom");
                note_member_rom(&other);
                note_stored([&rom]);
                match is_failed {
                    true => note_failure("a reason"),
                    false => note_stored([&other]),
                }
                finish_input(&mut env.connection, path, &Ok(())).await;
            }
            summarize(&mut env.connection).await
        })
        .await;

    let reasons: Vec<_> = summary.inputs.iter().map(|i| i.reason.as_deref()).collect();
    assert_eq!(reasons, [Some("a reason"), Some("a reason"), None, None]);
}

/// What is wrong in a large archive is listed, wherever it is, and what is
/// left out is counted.
#[cfg(feature = "mcp")]
#[tokio::test]
async fn test_report_of_a_large_archive() {
    let mut env = library().await;
    let summary = RUN
        .scope(Default::default(), async {
            for index in 0..150 {
                note_member(&format!("{index}.rom"));
                if index < 149 {
                    note_present();
                }
            }
            finish_input(&mut env.connection, Path::new("large.zip"), &Ok(())).await;
            let mut summary = summarize(&mut env.connection).await;
            for member in &mut summary.inputs[0].members[..149] {
                member.outcome = Outcome::Added;
            }
            summary
        })
        .await;

    let report = summary.to_json();

    let file = &report["files"][0];
    assert_eq!(file["members"].as_array().unwrap().len(), 100);
    assert_eq!(file["members"][0]["name"], "149.rom");
    assert_eq!(file["member_count"], 150);
    assert_eq!(report["unmatched_members"], 1);
}

/// A set adopted again whose members now differ lost its ROM: it is not present.
#[tokio::test]
async fn test_in_place_member_that_lost_its_rom() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Test");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let directory = env.rom_directory.join(&system.name);
    std::fs::create_dir_all(&directory).unwrap();
    let zip = directory.join("parent.zip");
    write_zstd_zip(&zip, &[("shared.rom", SHARED_ROM)]);
    let name = system.name.as_str();
    let path = zip.to_str().unwrap();
    env.run(&["import-roms", "--system", name, "--in-place", path])
        .await
        .unwrap();
    // without hashes in the DAT, two different members fit it
    sqlx::query("UPDATE roms SET crc = NULL, md5 = NULL, sha1 = NULL WHERE romfile_id IS NOT NULL")
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let other = vec![b'x'; SHARED_ROM.len()];
    write_zstd_zip(
        &zip,
        &[("shared.rom", SHARED_ROM), ("parent/shared.rom", &other)],
    );
    let matches = subcommand().get_matches_from([
        "import-roms",
        "--force",
        "--system",
        name,
        "--in-place",
        path,
    ]);

    let summary = import(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    assert!(
        find_roms_with_romfile_by_system_id(&mut env.connection, system.id)
            .await
            .is_empty()
    );
    let members = summary.inputs[0].members.iter();
    let members: Vec<_> = members.map(|member| member.outcome).collect();
    assert_eq!(members, [Outcome::NeedsChoice, Outcome::NeedsChoice]);
}

/// A set adopted again with nothing new to link adds nothing.
#[tokio::test]
async fn test_in_place_set_adopted_again() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Test");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let directory = env.rom_directory.join(&system.name);
    std::fs::create_dir_all(&directory).unwrap();
    let zip = directory.join("parent.zip");
    write_zstd_zip(&zip, &[("shared.rom", SHARED_ROM)]);
    let mut args = vec!["import-roms", "--in-place", "--force", "--system"];
    args.extend([system.name.as_str(), zip.to_str().unwrap()]);

    for (outcome, roms) in [(Outcome::Added, 1), (Outcome::Present, 0)] {
        let matches = subcommand().get_matches_from(&args);
        let summary = import(&mut env.connection, &matches, &env.progress_bar)
            .await
            .unwrap();

        assert_eq!(summary.roms, roms);
        assert_eq!(summary.inputs[0].outcome, outcome);
        assert_eq!(summary.inputs[0].members[0].outcome, outcome);
    }
}

/// The members of a set adopted in place are told of too.
#[tokio::test]
async fn test_in_place_members() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Test");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let directory = env.rom_directory.join(&system.name);
    std::fs::create_dir_all(&directory).unwrap();
    let zip = directory.join("parent.zip");
    write_zstd_zip(
        &zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("bios.rom", BIOS_ROM),
            ("odd.rom", b"in no set"),
        ],
    );
    let matches = subcommand().get_matches_from([
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        zip.to_str().unwrap(),
    ]);

    let summary = import(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    let members = summary.inputs[0].members.iter();
    let members: Vec<_> = members.map(|m| (m.name.as_str(), m.outcome)).collect();
    assert_eq!(
        members,
        [
            ("shared.rom", Outcome::Added),
            ("bios.rom", Outcome::Present),
            ("odd.rom", Outcome::Unmatched)
        ]
    );
}
