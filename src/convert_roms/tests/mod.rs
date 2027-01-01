//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::{
    DAT, GameRoms, HD_DAT, LD_DAT, RecordingTerm, TestEnv, dir_entry_names, rom_entry, rom_hashes,
    snapshot, synthetic_bytes, write_zip,
};
use sqlx::Connection;
use std::collections::BTreeMap;

/// A library of one game kept in a CHD that extracts to a single file, of
/// `extension`, and where converting it to `ORIGINAL` writes that file.
async fn chd_of_one_file(extension: &str) -> (TestEnv, PathBuf) {
    let (dat, name) = match extension {
        BIN_EXTENSION => (
            "Test System (20240229) (Single Track).dat",
            "Test Game (USA, Europe) (CUE BIN)",
        ),
        ISO_EXTENSION => (DAT, "Test Game (USA, Europe) (ISO)"),
        RDSK_EXTENSION => (HD_DAT, "Test Game (USA, Europe) (RDSK)"),
        RIFF_EXTENSION => (LD_DAT, "Test Game (USA, Europe) (LD)"),
        _ => unreachable!("no CHD extracts to \"{extension}\""),
    };
    let mut env = TestEnv::with_dat(dat).await;
    if extension == BIN_EXTENSION {
        for fixture in [
            "Test Game (USA, Europe) (Single Track).chd",
            "Test Game (USA, Europe) (Single Track).cue",
        ] {
            let path = env.fixture(fixture).await;
            env.import_roms(&[&path]).await;
        }
    } else {
        let chd_path = env.tmp_directory.join(format!("{name}.chd"));
        if extension == RIFF_EXTENSION {
            chd_rs::create_ld(
                &env.fixture_source(&format!("{name}.riff")),
                &chd_path,
                None,
                [u32::from_be_bytes(*b"avhu"), 0, 0, 0],
                None,
                &mut |_| {},
            )
            .unwrap();
        } else {
            env.fixture(&format!("{name}.chd")).await;
        }
        env.import_roms(&[&chd_path]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert!(system_directory.join(format!("{name}.chd")).is_file());
    (env, system_directory.join(format!("{name}.{extension}")))
}

/// A library of `games`, their files loose, and its system's directory.
async fn loose_games(games: &[GameRoms<'_>]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "20261224", games).await;
    for (_, roms) in games {
        for (name, data) in *roms {
            let path = env.tmp_directory.join(name);
            std::fs::write(&path, data).unwrap();
            env.run(&["import-roms", "-u", "first", path.to_str().unwrap()])
                .await
                .unwrap();
        }
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory)
}

/// Imports the files of `game`, in a folder.
async fn import_game(env: &mut TestEnv, (game, roms): GameRoms<'_>) {
    let folder = env.tmp_directory.join(game);
    std::fs::create_dir(&folder).unwrap();
    for (name, data) in roms {
        std::fs::write(folder.join(name), data).unwrap();
    }
    env.run(&["import-roms", "-u", "first", folder.to_str().unwrap()])
        .await
        .unwrap();
}

/// Empties `Trash`, then checks that every ROM of the only game left whole is in
/// the archive at `path`, which passes `check-roms`.
async fn assert_archive_outlives_purge(env: &mut TestEnv, path: &Path, roms: usize) {
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
    env.run(&["check-roms", "-a"]).await.unwrap();
    let stored_path = env.stored_path(path);
    let romfile = env
        .romfiles()
        .await
        .into_iter()
        .find(|romfile| romfile.path == stored_path)
        .unwrap();
    assert!(path.is_file());
    let system = env.system().await;
    let archived = env
        .roms_with_romfiles(&system)
        .await
        .iter()
        .filter(|rom| rom.romfile_id == Some(romfile.id))
        .count();
    assert_eq!(archived, roms);
}

/// Converts the library of `env` to `ORIGINAL` and checks that this prints
/// `message` and leaves the files and their rows as they were.
async fn assert_not_converted(env: &mut TestEnv, message: &str) {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let files = snapshot(&system_directory);
    let rows = env.rows().await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    let output = term.contents();
    assert!(output.contains(message), "{output}");
    assert_eq!(snapshot(&system_directory), files);
    assert_eq!(env.rows().await, rows);
}

/// The ROMs of the merged arcade set, by the game that lists them.
const MERGED_SET_ROMS: [(&str, &str, &[u8]); 7] = [
    ("bios", "bios.rom", BIOS_ROM),
    ("parent", "shared.rom", SHARED_ROM),
    ("parent", "prog.rom", PARENT_PROG_ROM),
    ("clone_sub", "prog.rom", CLONE_SUB_PROG_ROM),
    ("clone_sub", "clone_only.rom", CLONE_ONLY_ROM),
    ("clone_shared", "clone_only.rom", CLONE_ONLY_ROM),
    ("clone_shared", "extra.rom", CLONE_SHARED_EXTRA_ROM),
];

const MERGED_ZIP: [(&str, &[u8]); 5] = [
    ("shared.rom", SHARED_ROM),
    ("prog.rom", PARENT_PROG_ROM),
    ("clone_sub/prog.rom", CLONE_SUB_PROG_ROM),
    ("clone_only.rom", CLONE_ONLY_ROM),
    ("extra.rom", CLONE_SHARED_EXTRA_ROM),
];

/// A library of a merged arcade set, the ROMs of a parent and its two clones in
/// a `parent.zip` of `entries`, and its directory.
async fn merged_set(entries: &[(&str, &[u8])]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let dat = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Test");
    env.run(&["import-dats", "--arcade", dat.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    write_zstd_zip(&directory.join("parent.zip"), entries);
    write_zstd_zip(&directory.join("bios.zip"), &[("bios.rom", BIOS_ROM)]);
    let path = directory.to_str().unwrap();
    env.run(&["import-roms", "-s", &system.name, "--in-place", path])
        .await
        .unwrap();
    (env, directory)
}

/// A library of an arcade game `parent`, of one `shared.rom`, and of its clone
/// `zclone`, which lists `clone_roms` as its own, with `entries` in a
/// `parent.zip`, and its directory.
async fn parent_and_clone(
    clone_roms: &[(&str, &[u8])],
    entries: &[(&str, &[u8])],
) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let clone_roms: String = clone_roms
        .iter()
        .map(|(name, data)| rom_entry(name, data))
        .collect();
    let dat = format!(
        r#"<?xml version="1.0"?>
<datafile>
<header><name>Test</name><description>Test</description><version>1</version></header>
<machine name="parent"><description>parent</description>{}</machine>
<machine name="zclone" cloneof="parent" romof="parent"><description>zclone</description>{clone_roms}</machine>
</datafile>"#,
        rom_entry("shared.rom", SHARED_ROM)
    );
    let dat_path = env.tmp_directory.join("Test.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    write_zstd_zip(&directory.join("parent.zip"), entries);
    let path = directory.to_str().unwrap();
    env.run(&["import-roms", "-s", "Test", "--in-place", path])
        .await
        .unwrap();
    (env, directory)
}

/// A library of the games `games`, whose ROMs are all in one `Games.zip` of
/// `entries`, and its directory.
async fn one_archive(games: &[GameRoms<'_>], entries: &[(&str, &[u8])]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "1", games).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("Games.zip");
    write_zip(&path, entries, zip::CompressionMethod::Stored);
    let roms = find_roms(&mut env.connection).await;
    let roms: Vec<&Rom> = roms.iter().collect();
    create_or_update_romfile(
        &mut env.connection,
        &env.progress_bar,
        &path,
        &roms,
        Some(system.id),
    )
    .await
    .unwrap();
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();
    (env, directory)
}

/// Checks that the database leads from each of `roms`, a game, a ROM of it and
/// its bytes, to a file that holds it.
async fn assert_roms_kept(env: &mut TestEnv, roms: &[(&str, &str, &[u8])]) {
    for (game_name, name, data) in roms {
        let game = find_games(&mut env.connection)
            .await
            .into_iter()
            .find(|game| game.name == *game_name)
            .unwrap();
        let rom = find_roms_by_game_id_no_parents(&mut env.connection, game.id)
            .await
            .into_iter()
            .find(|rom| rom.name == *name)
            .unwrap();
        let romfile_id = rom.romfile_id.unwrap();
        let romfile = find_romfile_by_id(&mut env.connection, romfile_id).await;
        let path = env.romfile_path(&romfile);
        let bytes = if has_extension(&path, ZIP_EXTENSION) {
            archive::read_rom(&path, &rom).await.unwrap()
        } else {
            std::fs::read(&path).unwrap()
        };
        assert_eq!(bytes, *data, "{game_name}: {name} in {}", path.display());
    }
}

/// The files in the system's directory whose names start with `game`, and where
/// each ROM of the game is.
async fn game_state(
    env: &mut TestEnv,
    game: &str,
) -> (
    Vec<(PathBuf, u64, std::time::SystemTime)>,
    Vec<(String, i64, String)>,
) {
    let system = env.system().await;
    let mut files = snapshot(&env.system_directory(&system).await);
    files.retain(|(path, ..)| {
        let name = path.file_name().unwrap().to_str().unwrap();
        name.starts_with(game)
    });
    let romfiles = env.romfiles().await;
    let mut roms = env.roms_with_romfiles(&system).await;
    roms.retain(|rom| rom.name.starts_with(game));
    let rows = roms
        .into_iter()
        .map(|rom| {
            let romfile = romfiles
                .iter()
                .find(|romfile| Some(romfile.id) == rom.romfile_id)
                .unwrap();
            (rom.name, romfile.id, romfile.path.clone())
        })
        .collect();
    (files, rows)
}

/// Runs `convert-roms` to `format` with `flags`, and `--recompress` to CHD, on
/// the library of [`TestEnv::with_games_in_chds`], and checks that "Game B" is
/// converted. Returns what was printed.
async fn convert_game_b(env: &mut TestEnv, format: &str, flags: &[&str]) -> String {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let before = game_state(env, "Game B").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let mut args = vec!["convert-roms", "-f", format, "-a"];
    if format == "CHD" {
        args.push("--recompress");
    }
    args.extend(flags);

    env.run(&args).await.unwrap();

    let expected: &[&str] = match format {
        "7Z" => &["Game B.7z"],
        "CHD" => &["Game B.chd", "Game B.cue"],
        "ORE" => &["Game B.ore"],
        "ORIGINAL" => &["Game B.bin", "Game B.cue"],
        "ZIP" => &["Game B.zip"],
        _ => unreachable!("no CD CHD converts to \"{format}\""),
    };
    let (files, rows) = game_state(env, "Game B").await;
    let paths: Vec<PathBuf> = files.iter().map(|(path, ..)| path.clone()).collect();
    let expected: Vec<PathBuf> = expected
        .iter()
        .map(|name| system_directory.join(name))
        .collect();
    assert_eq!(paths, expected);
    assert_eq!(rows.len(), 2);
    assert_ne!(files, before.0, "\"Game B\" was not converted");
    term.contents()
}

/// Converts to `format` a library where "Game A" has these `roms`, as
/// [`TestEnv::with_games_in_chds`] takes them, and checks that it is skipped with
/// `warning`, its files and rows as they were, and that the run goes on, with
/// and without `--no-check`.
async fn assert_game_a_skipped(roms: &[(&str, bool)], format: &str, warning: &str) {
    for flags in [&[][..], &["--no-check"]] {
        let mut env = TestEnv::with_games_in_chds(roms).await;
        let (_, rows) = game_state(&mut env, "Game A").await;
        assert_eq!(rows.len(), roms.len());

        assert_skipped_in(&mut env, format, flags, warning).await;
    }
}

/// As [`assert_game_a_skipped`], in the library of `env` and with these `flags`.
async fn assert_skipped_in(env: &mut TestEnv, format: &str, flags: &[&str], warning: &str) {
    // given
    let before = game_state(env, "Game A").await;

    // when
    let output = convert_game_b(env, format, flags).await;

    // then
    assert!(output.contains(warning), "{flags:?}: {output}");
    assert_eq!(game_state(env, "Game A").await, before, "{flags:?}");
    let (files, _) = game_state(env, "").await;
    let (game_b_files, _) = game_state(env, "Game B").await;
    assert_eq!(
        files.len(),
        before.0.len() + game_b_files.len(),
        "{flags:?}: other files are left: {files:?}"
    );
}

/// Another connection to the database of `env`, as another process has.
async fn other_connection(env: &mut TestEnv) -> SqliteConnection {
    let database: String = sqlx::query_scalar("SELECT file FROM pragma_database_list")
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    SqliteConnection::connect(&database).await.unwrap()
}

/// Commits the writes of `other`, which holds the write lock, once the run of `env`
/// checks what it extracted, after `change_files` does what another run does to the files:
/// this run looked at the rows before that, and looks again once it has the lock.
fn commit_at_check(
    env: &mut TestEnv,
    mut other: SqliteConnection,
    change_files: impl FnOnce() + Send + 'static,
) -> RecordingTerm {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    term.on_text("Checking", move || sender.send(()).unwrap());
    tokio::spawn(async move {
        receiver.await.unwrap();
        change_files();
        sqlx::query("COMMIT").execute(&mut other).await.unwrap();
    });
    term
}

/// Runs `future` to its end on a thread of its own, from code that is not async.
fn block_on(future: impl Future<Output = ()> + Send + 'static) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    std::thread::spawn(move || runtime.block_on(future))
        .join()
        .unwrap();
}

/// The files of a GDI set, each with its bytes.
type GdiFiles = Vec<(String, Vec<u8>)>;

fn as_entries(files: &GdiFiles) -> Vec<(&str, &[u8])> {
    let files = files.iter();
    files.map(|(name, data)| (&**name, &**data)).collect()
}

/// The files of a GDI set, those of `seed`, its data tracks of this `extension`
/// and a companion included: `disc.gdi`, `track01.bin` and so on, or, with a
/// `stem`, that and what they are.
fn gdi_files(stem: &str, extension: &str, seed: u8) -> GdiFiles {
    let name = |plain: &str, end: &str| match stem {
        "" => plain.to_owned(),
        _ => format!("{stem}{end}"),
    };
    let sector_size = if extension == ISO_EXTENSION {
        2048
    } else {
        2352
    };
    let tracks = [
        name(&format!("track01.{extension}"), &format!(" 1.{extension}")),
        name("track02.raw", " 2.raw"),
        name(&format!("track03.{extension}"), &format!(" 3.{extension}")),
    ];
    let sheet = format!(
        "3\n1 0 4 {sector_size} \"{}\" 0\n2 450 0 2352 \"{}\" 0\n3 45000 4 {sector_size} \"{}\" 0\n",
        tracks[0], tracks[1], tracks[2]
    );
    let mut files = vec![
        (name("disc.gdi", ".gdi"), sheet.into_bytes()),
        (name("IP.BIN", " IP.BIN"), synthetic_bytes(512, seed, 0)),
    ];
    for (track, size) in tracks.into_iter().zip([sector_size, 2352, sector_size]) {
        let salt = files.len() as u8;
        files.push((track, synthetic_bytes(16 * size, seed, salt)));
    }
    files
}

/// A library of GDI sets, loose, `GAME_SUBFOLDERS` being `subfolders`, and its
/// system's directory.
async fn loose_gdi_sets(subfolders: &str, sets: &[(&str, GdiFiles)]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let roms: Vec<Vec<(&str, &[u8])>> = sets.iter().map(|(_, files)| as_entries(files)).collect();
    let games: Vec<GameRoms<'_>> = sets
        .iter()
        .zip(&roms)
        .map(|((game, _), roms)| (*game, roms.as_slice()))
        .collect();
    env.import_games_dat("Sega - Dreamcast", "1", &games).await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", subfolders, system.id)
        .await;
    for (game, files) in sets {
        let folder = env.tmp_directory.join(game);
        std::fs::create_dir_all(&folder).unwrap();
        for (name, data) in files {
            std::fs::write(folder.join(name), data).unwrap();
        }
        let path = folder.to_str().unwrap();
        env.run(&["import-roms", "-u", "first", path])
            .await
            .unwrap();
    }
    assert_all_complete(&mut env).await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory)
}

/// Checks that `check-roms` finds nothing wrong and that every game is complete.
async fn assert_all_complete(env: &mut TestEnv) {
    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"), "{}", romfile.path);
        assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
    }
    for game in find_games(&mut env.connection).await {
        assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
    }
}

/// The files under `directory`, with their bytes.
fn contents(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    snapshot(directory)
        .into_iter()
        .filter(|(path, ..)| path.is_file())
        .map(|(path, ..)| {
            let data = std::fs::read(&path).unwrap();
            (path, data)
        })
        .collect()
}

/// Runs `convert-roms` with `args` on every game, and returns what it printed.
async fn convert_all(env: &mut TestEnv, args: &[&str]) -> String {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&[&["convert-roms", "-a", "-f"], args].concat())
        .await
        .unwrap();
    term.contents()
}

/// A library of "Game A" and "Game B", GDI sets in CHDs, and its directory.
async fn sets_in_chds() -> (TestEnv, PathBuf) {
    let sets = [("Game A", 1), ("Game B", 2)]
        .map(|(game, seed)| (game, gdi_files(game, BIN_EXTENSION, seed)));
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    convert_all(&mut env, &["CHD"]).await;
    assert!(system_directory.join("Game A.chd").is_file());
    (env, system_directory)
}

/// A library of "Alpha" and "Beta", CDs in CHDs whose equal CUE sheets are one file, and
/// its directory.
async fn chds_of_one_sheet() -> (TestEnv, PathBuf) {
    const SHEET: &[u8] = b"FILE \"1.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n\
        FILE \"2.bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n";
    let tracks = [1, 2].map(|seed| [1, 2].map(|n| synthetic_bytes(20 * 2352, seed, n)));
    let roms = tracks
        .each_ref()
        .map(|[one, two]| [("disc.cue", SHEET), ("1.bin", &**one), ("2.bin", &**two)]);
    let games: [GameRoms; 2] = [("Alpha", &roms[0]), ("Beta", &roms[1])];
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "1", &games).await;
    for game in games {
        import_game(&mut env, game).await;
        convert_all(&mut env, &["CHD"]).await;
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    }
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let expected = ["Alpha.chd", "Beta.chd", "disc.cue"].map(str::to_owned);
    assert_eq!(dir_entry_names(&directory), expected.into());
    (env, directory)
}

/// Converts every game to `format`, incomplete ones too as an import does, and returns
/// what was printed.
async fn convert_incomplete(env: &mut TestEnv, format: &str) -> String {
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    let opts = ConvertOpts {
        recompress: false,
        diff: false,
        check: true,
        prompt_for_parents: false,
    };
    convert_system(
        &mut env.connection,
        &progress_bar,
        system,
        format,
        games,
        &opts,
    )
    .await
    .unwrap();
    term.contents()
}

mod matrix;
mod test_amiga_disk_ores_to_one_ore;
mod test_amiga_disk_ores_under_the_games_name_to_one_ore;
mod test_amiga_disks_ore_recompress;
mod test_amiga_disks_ore_to_original;
mod test_amiga_disks_ore_to_sevenzip;
mod test_amiga_disks_to_ore;
mod test_arcade_in_trash_to_zip;
mod test_arcade_to_zip_folder;
mod test_arcade_to_zip_keeps_disk_chd;
mod test_arcade_to_zip_keeps_other_systems_chd;
mod test_archive_completes_another_game;
mod test_archive_of_another_name_to_original;
mod test_archive_to_original_changed_meanwhile;
mod test_archive_to_original_existing_target;
mod test_archive_to_original_locked_database;
mod test_cd_chd_without_cue_skips_game;
mod test_chd_beside_loose_iso_to_chd;
mod test_chd_beside_other_roms;
mod test_chd_beside_rom_at_track_path;
mod test_chd_children_to_ore_before_parents;
mod test_chd_parents_to_chd_should_not_touch_parent;
mod test_chd_parents_to_iso;
mod test_chd_to_original_child_stored_meanwhile;
mod test_chd_to_original_converted_meanwhile;
mod test_chd_to_original_existing_target;
mod test_chd_to_original_failed_check;
mod test_chd_to_original_rows_not_stored;
mod test_chd_to_original_track_deleted_meanwhile;
mod test_chd_track_count_mismatch;
mod test_chd_track_named_as_another;
mod test_cia_ore_round_trip_leaves_no_ticket;
mod test_cia_ticket_name_collision;
mod test_cia_to_ore_to_original;
mod test_cue_sheet_file_names;
mod test_file_outside_cue_sheet_skips_game;
mod test_game_exact;
mod test_gb_ore_to_sevenzip;
mod test_gb_to_ore_to_original;
mod test_gdi_archive_diff;
mod test_gdi_archive_to_chd_and_back;
mod test_gdi_archive_to_chd_parents;
mod test_gdi_archive_to_chd_skips_set;
mod test_gdi_chd_from_cue_bin_to_original;
mod test_gdi_chd_recompress_skips_game;
mod test_gdi_chd_to_archive_skips_set;
mod test_gdi_chd_to_original_same_track_names;
mod test_gdi_chd_to_original_skips_set;
mod test_gdi_conversion_rows_not_stored;
mod test_gdi_conversion_two_runs;
mod test_gdi_loose_to_chd_and_back;
mod test_gdi_loose_to_chd_diff;
mod test_gdi_loose_to_chd_parents;
mod test_gdi_loose_to_chd_shared_track;
mod test_gdi_loose_to_chd_skips_set;
mod test_gdi_loose_to_ore_skips_game;
mod test_gdi_loose_to_rvz_skips_game;
mod test_gdi_loose_to_xso_skips_game;
mod test_gdi_partly_in_chd_to_chd_skips_game;
mod test_gdi_partly_in_chd_to_original;
mod test_gdi_set_folder;
mod test_gdi_shared_files;
mod test_headered_nes_ore_to_original;
mod test_headered_nes_ore_to_zip;
mod test_headered_nes_to_ore;
mod test_headered_original_to_sevenzip;
mod test_headered_original_to_zip;
mod test_headered_sevenzip_to_original;
mod test_headered_sevenzip_to_zip;
mod test_images_to_archives;
mod test_iso_chd_to_ore_should_skip;
mod test_iso_to_chd_parents;
mod test_leftovers_commit_before_delete;
mod test_leftovers_folder_gone;
mod test_loose_to_existing_archive;
mod test_merged_set_last_game_to_original;
mod test_merged_set_partly_to_original;
mod test_merged_set_partly_to_zip;
mod test_merged_set_recompress;
mod test_merged_set_to_original;
mod test_multiple_chds_in_game;
mod test_multiple_tracks_chd_recompress_bad_track;
mod test_multiple_tracks_chd_to_chd;
mod test_multiple_tracks_chd_to_cso_should_do_nothing;
mod test_multiple_tracks_chd_to_cue_bin;
mod test_multiple_tracks_chd_to_ore;
mod test_multiple_tracks_chd_to_sevenzip_cue_bin;
mod test_multiple_tracks_chd_to_zso_should_do_nothing;
mod test_multiple_tracks_cue_bin_to_chd;
mod test_multiple_tracks_cue_bin_to_ore;
mod test_multiple_tracks_ore_to_cue_bin;
mod test_multiple_tracks_ore_to_ore;
mod test_multiple_tracks_ore_to_sevenzip_cue_bin;
mod test_nes_to_ore;
mod test_no_check_flag;
mod test_nus_multi_version_to_ore;
mod test_nus_multi_version_to_sevenzip;
mod test_nus_multi_version_to_thin_ore;
mod test_nus_ore_recompress_with_kept_ticket;
mod test_nus_sevenzip_to_original;
mod test_nus_to_ore_to_original;
mod test_nus_to_sevenzip;
mod test_one_archive_of_two_games;
mod test_one_archive_without_rom;
mod test_ore_store_batch_keeps_a_failed_games_source;
mod test_ore_store_recompress_keeps_the_sizes;
mod test_ore_store_to_original_removes_the_store;
mod test_ore_would_leave_out_sheet_skips_game;
mod test_original_to_sevenzip_zstd;
mod test_original_to_zip_fills_a_stub;
mod test_original_to_zip_multiple_roms;
mod test_original_to_zip_updates_existing_archive;
mod test_original_to_zip_with_correct_name;
mod test_original_to_zip_with_incorrect_name;
mod test_original_to_zip_zstd;
mod test_output_name_of_another_game;
mod test_output_place_taken;
mod test_partly_in_trash_arcade_to_zip;
mod test_partly_in_trash_nus_to_sevenzip;
mod test_partly_in_trash_shared_file;
mod test_partly_in_trash_to_archive;
mod test_partly_in_trash_to_ore;
mod test_partly_in_trash_when_imported;
mod test_per_system_rom_directory;
mod test_persisted_beside_another_writer;
mod test_records_system;
mod test_rom_name_twice_in_archive;
mod test_sevenzip_amiga_disks_to_ore;
mod test_sevenzip_amiga_disks_to_ore_store;
mod test_sevenzip_gb_to_ore;
mod test_sevenzip_gb_to_ore_store;
mod test_sevenzip_gb_to_ore_store_run;
mod test_sevenzip_multiple_tracks_cue_bin_to_chd;
mod test_sevenzip_to_zip_multiple_files;
mod test_shared_archive_beside_other_files;
mod test_shared_archive_kept_passes_check;
mod test_shared_loose_file_to_archive;
mod test_shared_loose_file_to_chd_and_ore;
mod test_single_image_to_ore_in_every_store_mode;
mod test_switch_nsp_to_ore_to_original;
mod test_whole_in_trash_to_archive;
mod test_wua_rejected;
mod test_wua_to_ore_to_original;
mod test_wua_to_original;
mod test_wua_to_wux;
mod test_wud_to_ore_to_original;
mod test_zip_to_zip_should_do_nothing;

/// The library without `disc`: its files as they are on disk, and the paths of
/// its romfiles.
async fn library_without(
    env: &mut crate::test_support::TestEnv,
    disc: &str,
) -> (Vec<(PathBuf, u64, std::time::SystemTime)>, Vec<String>) {
    let mut files = crate::test_support::snapshot(&env.rom_directory);
    files.retain(|(path, ..)| path.is_file() && !path.ends_with(disc));
    let mut paths: Vec<String> = env.romfiles().await.into_iter().map(|r| r.path).collect();
    paths.retain(|path| !path.ends_with(disc));
    paths.sort();
    (files, paths)
}

/// Converts to `format` a GDI game and a disc after it, and checks the GDI game
/// alone is skipped.
async fn assert_gdi_game_not_converted(mut env: crate::test_support::TestEnv, format: &str) {
    // given
    let before = library_without(&mut env, "z disc.iso").await;
    assert_eq!((before.0.len(), before.1.len()), (4, 4));
    let (progress_bar, term) = crate::test_support::RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", format, "-a"])
        .await
        .unwrap();

    // then
    let disc = format!("z disc.{}", format.to_lowercase());
    assert_eq!(library_without(&mut env, &disc).await, before);
    let output = term.contents();
    assert!(
        output.contains(&format!(
            "\"Dreamcast Game (USA)\" is a GDI set, not converted to {format}, skipping"
        )),
        "{output}"
    );
    assert!(
        env.romfiles()
            .await
            .iter()
            .any(|romfile| romfile.path.ends_with(&disc))
    );
}

/// [`assert_gdi_game_not_converted`] with a loose GDI game of ISO data tracks,
/// its sheet named `gdi_name`.
async fn assert_loose_gdi_game_not_converted(format: &str, gdi_name: &str) {
    let env = crate::test_support::TestEnv::with_loose_gdi_game_and_disc(gdi_name).await;
    assert_gdi_game_not_converted(env, format).await;
}
#[cfg(feature = "server")]
mod test_report;
