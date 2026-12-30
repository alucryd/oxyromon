use super::*;
use crate::test_support::{AMIGA_DAT, CDN_DAT, NSP_DAT, RVZ_DAT, WUD_DAT};

const CUE_BIN: [&str; 3] = [
    "Test Game (USA, Europe) (Multiple Tracks).cue",
    "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
    "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
];

/// A library of the game these `fixtures` are, converted to each of `formats` in turn,
/// and its system's directory.
async fn library(dat: &str, fixtures: &[&str], formats: &[&str]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::with_dat(dat).await;
    let mut paths = vec![];
    for fixture in fixtures {
        paths.push(env.fixture(fixture).await);
    }
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    env.import_roms(&paths).await;
    for format in formats {
        convert_all(&mut env, &[format]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    (env, system_directory)
}

/// Something puts a file in each of the places the last of `formats` needs, before the
/// conversion to it or once that has made its files: the game is skipped, not converted
/// at all if the file was there first and the game is loose, and that file, the game's own
/// and their rows are as they were.
async fn assert_place_kept(dat: &str, fixtures: &[&str], formats: &[&str]) {
    let (format, first_formats) = formats.split_last().unwrap();
    let (mut env, system_directory) = library(dat, fixtures, first_formats).await;
    let sources = contents(&system_directory);
    convert_all(&mut env, &[format]).await;
    let names: Vec<PathBuf> = contents(&system_directory)
        .into_keys()
        .filter(|path| !sources.contains_key(path))
        .map(|path| path.strip_prefix(&system_directory).unwrap().to_path_buf())
        .collect();
    assert!(!names.is_empty(), "{fixtures:?} to {formats:?}");

    for name in names {
        for is_there_first in [true, false] {
            // given
            let case = format!("{name:?}, {fixtures:?} to {formats:?}, {is_there_first}");
            let (mut env, system_directory) = library(dat, fixtures, first_formats).await;
            let rows = env.rows().await;
            let path = system_directory.join(&name);
            let mut expected = contents(&system_directory);
            expected.insert(path.clone(), b"other".to_vec());
            let (progress_bar, term) = RecordingTerm::progress_bar();
            env.progress_bar = progress_bar;
            let put = move || {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, b"other").unwrap();
            };
            if is_there_first {
                put();
            } else {
                term.on_text("Checking", put);
            }

            // when
            let result = env.run(&["convert-roms", "-a", "-f", format]).await;

            // then
            assert!(result.is_ok(), "{case}: {result:?}");
            let output = term.contents();
            assert!(
                output.contains("already exists, skipping"),
                "{case}: {output}"
            );
            // a game in an archive is only skipped once converted, as its file is placed
            if is_there_first && first_formats.last() != Some(&"ZIP") {
                assert!(!output.contains("Creating"), "{case}: {output}");
                assert!(!output.contains("Extracting"), "{case}: {output}");
            }
            assert!(contents(&system_directory) == expected, "{case}");
            assert_eq!(env.rows().await, rows, "{case}");
        }
    }
}

/// The game of `env` is not converted to `format` at all, as its place is taken: the files
/// and rows are as they were.
async fn assert_not_converted_to(env: &mut TestEnv, format: &str) {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let files = contents(&system_directory);
    let rows = env.rows().await;

    let output = convert_all(env, &[format]).await;

    assert!(output.contains("already exists, skipping"), "{output}");
    assert!(!output.contains("Creating"), "{output}");
    assert!(!output.contains("Extracting"), "{output}");
    assert!(contents(&system_directory) == files);
    assert_eq!(env.rows().await, rows);
}

#[tokio::test]
async fn test_iso_to_chd() {
    let iso = "Test Game (USA, Europe).iso";
    assert_place_kept(DAT, &[iso], &["CHD"]).await;
    assert_place_kept(DAT, &[iso], &["ZIP", "CHD"]).await;
    assert_place_kept(DAT, &[iso], &["CSO", "CHD"]).await;
}

#[tokio::test]
async fn test_cue_bin_to_chd() {
    assert_place_kept(DAT, &CUE_BIN, &["CHD"]).await;
    assert_place_kept(DAT, &CUE_BIN, &["ZIP", "CHD"]).await;
}

#[tokio::test]
async fn test_iso_to_ore() {
    let iso = "Test Game (USA).iso";
    assert_place_kept(RVZ_DAT, &[iso], &["ORE"]).await;
    assert_place_kept(RVZ_DAT, &[iso], &["ZIP", "ORE"]).await;
    assert_place_kept(RVZ_DAT, &[iso], &["CHD", "ORE"]).await;
}

#[tokio::test]
async fn test_cue_bin_to_ore() {
    assert_place_kept(DAT, &CUE_BIN, &["ORE"]).await;
    assert_place_kept(DAT, &CUE_BIN, &["ZIP", "ORE"]).await;
    assert_place_kept(DAT, &CUE_BIN, &["CHD", "ORE"]).await;
}

#[tokio::test]
async fn test_iso_to_cso() {
    let iso = "Test Game (USA, Europe).iso";
    assert_place_kept(DAT, &[iso], &["CSO"]).await;
    assert_place_kept(DAT, &[iso], &["CSO", "ZSO"]).await;
    assert_place_kept(DAT, &[iso], &["CHD", "ZSO"]).await;
    assert_place_kept(DAT, &[iso], &["ZIP", "CSO"]).await;
}

#[tokio::test]
async fn test_iso_to_rvz() {
    let iso = "Test Game (USA).iso";
    assert_place_kept(RVZ_DAT, &[iso], &["RVZ"]).await;
    assert_place_kept(RVZ_DAT, &[iso], &["ZIP", "RVZ"]).await;
}

#[tokio::test]
async fn test_nsp_to_nsz() {
    let nsp = "Test Game (USA).nsp";
    assert_place_kept(NSP_DAT, &[nsp], &["NSZ"]).await;
    assert_place_kept(NSP_DAT, &[nsp], &["ZIP", "NSZ"]).await;
}

#[tokio::test]
async fn test_wud_to_wux() {
    let wud = "Test Game (USA).wud";
    assert_place_kept(WUD_DAT, &[wud], &["WUX"]).await;
    assert_place_kept(WUD_DAT, &[wud], &["ZIP", "WUX"]).await;
}

#[tokio::test]
async fn test_other_images_to_ore() {
    assert_place_kept(RVZ_DAT, &["Test Game (USA).rvz"], &["ORE"]).await;
    assert_place_kept(WUD_DAT, &["Test Game (USA).wux"], &["ORE"]).await;
    let dat = "Test System (20261114) (Game Boy).dat";
    assert_place_kept(dat, &["Test Game (USA, Europe).gb"], &["ORE"]).await;
}

#[tokio::test]
async fn test_chd_to_original() {
    let original = "ORIGINAL";
    assert_place_kept(DAT, &CUE_BIN, &["CHD", original]).await;
    let single_track = [
        "Test Game (USA, Europe) (Single Track).chd",
        "Test Game (USA, Europe) (Single Track).cue",
    ];
    let dat = "Test System (20240229) (Single Track).dat";
    assert_place_kept(dat, &single_track, &[original]).await;
    let iso = "Test Game (USA, Europe).iso";
    assert_place_kept(DAT, &[iso], &["CHD", original]).await;
    let hard_disk = "Test Game (USA, Europe) (RDSK).chd";
    assert_place_kept(HD_DAT, &[hard_disk], &[original]).await;
}

#[tokio::test]
async fn test_ore_to_original() {
    let iso = "Test Game (USA).iso";
    assert_place_kept(RVZ_DAT, &[iso], &["ORE", "ORIGINAL"]).await;
    assert_place_kept(DAT, &CUE_BIN, &["ORE", "ORIGINAL"]).await;
    let title = "Test Game (USA) (Update)";
    assert_place_kept(CDN_DAT, &[title], &["ORE", "ORIGINAL"]).await;
    let set = "Test Game (Europe).7z";
    assert_place_kept(AMIGA_DAT, &[set], &["ORE", "ORIGINAL"]).await;
}

#[tokio::test]
async fn test_other_images_to_original() {
    let original = "ORIGINAL";
    assert_place_kept(DAT, &["Test Game (USA, Europe).cso"], &[original]).await;
    assert_place_kept(RVZ_DAT, &["Test Game (USA).rvz"], &[original]).await;
    assert_place_kept(NSP_DAT, &["Test Game (USA).nsz"], &[original]).await;
    assert_place_kept(WUD_DAT, &["Test Game (USA).wux"], &[original]).await;
}

/// A file, or a link to nothing, has the name of the folder a set's ORE is extracted to.
#[tokio::test]
async fn test_set_folder_taken() {
    for is_link in [false, true] {
        // given
        let set = "Test Game (Europe).7z";
        let (mut env, system_directory) = library(AMIGA_DAT, &[set], &["ORE"]).await;
        let folder = system_directory.join("Test Game (Europe)");
        if is_link {
            std::os::unix::fs::symlink("missing", &folder).unwrap();
        } else {
            std::fs::write(&folder, b"other").unwrap();
        }

        // when, then
        assert_not_converted_to(&mut env, "ORIGINAL").await;
        assert_eq!(folder.is_symlink(), is_link);
    }
}

/// A file comes to the place of that folder while the set is extracted.
#[tokio::test]
async fn test_set_folder_taken_meanwhile() {
    // given
    let set = "Test Game (Europe).7z";
    let (mut env, system_directory) = library(AMIGA_DAT, &[set], &["ORE"]).await;
    let folder = system_directory.join("Test Game (Europe)");
    let rows = env.rows().await;
    let mut expected = contents(&system_directory);
    expected.insert(folder.clone(), b"other".to_vec());
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    term.on_text("Checking", move || {
        std::fs::write(folder, b"other").unwrap()
    });

    // when
    let result = env.run(&["convert-roms", "-f", "ORIGINAL", "-a"]).await;

    // then
    assert!(result.is_ok(), "{result:?}");
    let output = term.contents();
    assert!(output.contains("already exists, skipping"), "{output}");
    assert!(contents(&system_directory) == expected);
    assert_eq!(env.rows().await, rows);
}

#[tokio::test]
async fn test_title_to_ore() {
    let title = "Test Game (USA) (Update)";
    assert_place_kept(CDN_DAT, &[title], &["ORE"]).await;
}

#[tokio::test]
async fn test_archived_title_to_ore() {
    let title = "Test Game (USA) (Update)";
    assert_place_kept(CDN_DAT, &[title], &["7Z", "ORE"]).await;
}

#[tokio::test]
async fn test_cia_to_ore() {
    let dat = "Test System (20231024) (CIA).dat";
    assert_place_kept(dat, &["Test Game (USA, Europe).cia"], &["ORE"]).await;
}

/// A hard disk's and a LaserDisc's image, told by their content alone.
#[tokio::test]
async fn test_hard_disk_and_laserdisc_to_chd() {
    let mut disk = synthetic_bytes(1200 * 512, 1, 1);
    disk[..4].copy_from_slice(b"RDSK");
    let hard_disk = loose_games(&[("Game", &[("disk.hdf", &disk)])]).await;
    let mut laserdisc = chd_of_one_file(RIFF_EXTENSION).await;
    convert_all(&mut laserdisc.0, &["ORIGINAL"]).await;
    let places = [
        hard_disk.1.join("disk.chd"),
        laserdisc.1.with_extension("chd"),
    ];
    for (mut env, place) in [hard_disk.0, laserdisc.0].into_iter().zip(places) {
        // given
        std::fs::write(&place, b"other").unwrap();

        // when, then
        assert_not_converted_to(&mut env, "CHD").await;

        // and it is the place alone that stops it
        std::fs::remove_file(&place).unwrap();
        convert_all(&mut env, &["CHD"]).await;
        assert!(place.is_file());
    }
}

const SBI: &[u8] = b"SBI\0\x00\x02\x10\x01\0\0\0\0\0\0\0\0\0\0";

/// The conversion to ORE leaves a disc's SBI, which no ROM names, beside it: it is not in
/// the way of the one the ORE holds, unless it has changed since.
#[tokio::test]
async fn test_sbi() {
    for is_changed in [false, true] {
        // given
        let (mut env, system_directory) = library(DAT, &CUE_BIN, &[]).await;
        let mut paths = contents(&system_directory).into_keys();
        let sheet = paths.find(|path| has_extension(path, CUE_EXTENSION));
        let path = sheet.unwrap().with_extension("sbi");
        std::fs::write(&path, SBI).unwrap();
        let files = contents(&system_directory);
        convert_all(&mut env, &["ORE"]).await;
        assert_eq!(contents(&system_directory).len(), 2);

        if is_changed {
            std::fs::write(&path, b"other").unwrap();

            // when, then
            let output = convert_all(&mut env, &["ORIGINAL"]).await;
            assert!(
                output.contains(".sbi\" already exists, skipping"),
                "{output}"
            );
            assert_eq!(std::fs::read(&path).unwrap(), b"other");
            assert_eq!(contents(&system_directory).len(), 2);
        } else {
            // when
            convert_all(&mut env, &["ORIGINAL"]).await;

            // then
            assert!(contents(&system_directory) == files);
        }
    }
}

/// The conversion to ORE takes in a title's content that the DAT leaves out, and leaves its
/// file in the folder: it is not in the way of the one the ORE holds, unless it has changed
/// since, though it has the same size.
#[tokio::test]
async fn test_content_not_in_dat() {
    let title = "Test Game (USA) (Update)";
    let content = "00000011";
    for is_changed in [false, true] {
        // given
        let mut env = TestEnv::new().await;
        let dat = std::fs::read_to_string(env.fixture_source(CDN_DAT)).unwrap();
        let mut lines = dat.lines();
        let rom = lines.find(|line| line.contains(&format!("\"{content}\"")));
        env.import_dat_replacing(CDN_DAT, &[(rom.unwrap(), "")])
            .await;
        let folder = env.fixture(title).await;
        env.import_roms(&[&folder]).await;
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        let path = system_directory.join(title).join(content);
        std::fs::copy(folder.join(content), &path).unwrap();
        let files = contents(&system_directory);
        assert_eq!(files.len(), 6);
        convert_all(&mut env, &["ORE"]).await;
        assert_eq!(contents(&system_directory).len(), 2);

        if is_changed {
            let mut changed = files[&path].clone();
            *changed.last_mut().unwrap() ^= 1;
            std::fs::write(&path, changed).unwrap();
            let files = contents(&system_directory);
            let rows = env.rows().await;

            // when
            let output = convert_all(&mut env, &["ORIGINAL"]).await;

            // then
            let message = format!("{content}\" already exists, skipping");
            assert!(output.contains(&message), "{output}");
            assert!(contents(&system_directory) == files);
            assert_eq!(env.rows().await, rows);
        } else {
            // when
            convert_all(&mut env, &["ORIGINAL"]).await;

            // then
            assert!(contents(&system_directory) == files);
            assert_all_complete(&mut env).await;
        }
    }
}

/// A title's ticket or a disc's SBI, which no ROM names, is deleted once extracted: the ORE,
/// which alone holds it by then, stays.
#[tokio::test]
async fn test_unnamed_file_deleted_meanwhile() {
    let cia_dat = "Test System (20231024) (CIA).dat";
    let sbi = "Test Game (USA, Europe) (CUE BIN).sbi";
    for (dat, fixtures, name) in [
        (cia_dat, &["Test Game (USA, Europe).cia"][..], "cetk"),
        (DAT, &CUE_BIN, sbi),
    ] {
        // given
        let (mut env, system_directory) = library(dat, fixtures, &[]).await;
        let path = system_directory.join(name);
        if name == sbi {
            std::fs::write(&path, SBI).unwrap();
        }
        convert_all(&mut env, &["ORE"]).await;
        if name == sbi {
            std::fs::remove_file(&path).unwrap();
        }
        let files = contents(&system_directory);
        let rows = env.rows().await;
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        let directory = system_directory.clone();
        term.on_text("Checking", move || {
            let mut paths = contents(&directory).into_keys();
            let extracted = paths.find(|path| path.ends_with(name));
            std::fs::remove_file(extracted.unwrap()).unwrap();
        });

        // when
        let result = env.run(&["convert-roms", "-f", "ORIGINAL", "-a"]).await;

        // then
        assert!(result.is_ok(), "{name}: {result:?}");
        let output = term.contents();
        let message = format!("{name}\" is no longer there, skipping");
        assert!(output.contains(&message), "{output}");
        assert!(contents(&system_directory) == files, "{name}");
        assert_eq!(env.rows().await, rows, "{name}");
    }
}

/// A game's own file is in its place: it is left alone, or recompressed.
#[tokio::test]
async fn test_own_file() {
    let iso = ["Test Game (USA, Europe).iso"];
    let wii_iso = ["Test Game (USA).iso"];
    let nsp = ["Test Game (USA).nsp"];
    let games: [(&str, &[&str], &str); 7] = [
        (DAT, &CUE_BIN, "CHD"),
        (DAT, &CUE_BIN, "ORE"),
        (DAT, &iso, "CHD"),
        (DAT, &iso, "CSO"),
        (RVZ_DAT, &wii_iso, "ORE"),
        (RVZ_DAT, &wii_iso, "RVZ"),
        (NSP_DAT, &nsp, "NSZ"),
    ];
    for (dat, fixtures, format) in games {
        // given
        let (mut env, system_directory) = library(dat, fixtures, &[format]).await;
        let files = dir_entry_names(&system_directory);
        let rows = env.rows().await;

        for (args, is_made) in [(&[format][..], false), (&[format, "--recompress"], true)] {
            // when
            let output = convert_all(&mut env, args).await;

            // then
            assert!(!output.contains("already exists"), "{args:?}: {output}");
            assert_eq!(output.contains("Creating"), is_made, "{args:?}: {output}");
            assert_eq!(dir_entry_names(&system_directory), files, "{args:?}");
            assert_eq!(env.rows().await, rows, "{args:?}");
            env.run(&["check-roms", "-a"]).await.unwrap();
            assert_eq!(dir_entry_names(&system_directory), files, "{args:?}");
        }
    }
}

/// A CD's CHD is not converted to CSO or ZSO: nothing is said of a file by its name.
#[tokio::test]
async fn test_game_not_converted() {
    for format in ["CSO", "ZSO"] {
        // given
        let (mut env, system_directory) = library(DAT, &CUE_BIN, &["CHD"]).await;
        let mut paths = contents(&system_directory).into_keys();
        let chd = paths.find(|path| has_extension(path, CHD_EXTENSION));
        let path = chd.unwrap().with_extension(format.to_lowercase());
        std::fs::write(&path, b"other").unwrap();
        let files = contents(&system_directory);

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(!output.contains("already exists"), "{output}");
        assert!(contents(&system_directory) == files);
    }
}

/// The file of a game of several disks and the CHD of a GDI set have the game's name: a
/// file named after one of theirs is not in the way.
#[tokio::test]
async fn test_file_by_another_name() {
    let disks = [
        "Test Game (Europe) (Disk 1).ipf",
        "Test Game (Europe) (Disk 2).ipf",
    ];
    let gdi_set = [("Game A", gdi_files("", BIN_EXTENSION, 1))];
    let sets = [
        (
            library(AMIGA_DAT, &disks, &[]).await,
            "ORE",
            "Test Game (Europe)",
        ),
        (loose_gdi_sets("never", &gdi_set).await, "CHD", "Game A"),
    ];
    for ((mut env, system_directory), format, game) in sets {
        // given
        let extension = format.to_lowercase();
        let mut others = vec![];
        for path in contents(&system_directory).into_keys() {
            others.push(path.with_extension(&extension));
            std::fs::write(others.last().unwrap(), b"other").unwrap();
        }

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(!output.contains("already exists"), "{output}");
        assert!(
            system_directory
                .join(format!("{game}.{extension}"))
                .is_file()
        );
        for path in others {
            assert_eq!(std::fs::read(path).unwrap(), b"other");
        }
        assert_all_complete(&mut env).await;
    }
}

/// The CHD of a clone, read with its parent's, has its place taken: the parent's stays too,
/// though only the CHDs tell that the one is read with the other.
#[tokio::test]
async fn test_chd_children() {
    for format in ["ORE", "CSO"] {
        // given
        let mut env = TestEnv::with_dat("Test System (20261115) (CHD Clone).dat").await;
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        let parent_iso = env.fixture("Test Game (USA).iso").await;
        let mut clone = std::fs::read(&parent_iso).unwrap();
        clone[0xc0000] = 0xff;
        let clone_iso = env.tmp_directory.join("Test Game (USA) (Rev 1).iso");
        std::fs::write(&clone_iso, &clone).unwrap();
        let mut parent = None;
        for iso in [parent_iso, clone_iso] {
            let iso = CommonRomfile::from_path(&iso).unwrap().as_iso().unwrap();
            let chd = iso.to_chd(&env.progress_bar, &env.tmp_directory, &[], &None, parent);
            let chd = chd.await.unwrap().romfile;
            env.import_roms(&[&chd.path]).await;
            let name = chd.path.file_name().unwrap();
            parent = Some(CommonRomfile::from_path(&system_directory.join(name)).unwrap());
        }
        let place = parent.unwrap().path.with_extension(format.to_lowercase());
        std::fs::write(&place, b"other").unwrap();
        let files = contents(&system_directory);
        assert_eq!(files.len(), 3);

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(output.contains("already exists, skipping"), "{output}");
        assert!(output.contains("CHD has children, skipping"), "{output}");
        assert!(contents(&system_directory) == files);
    }
}
