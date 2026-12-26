use super::*;

const ISO: &[(&str, &str)] = &[("Game B.iso", "Test Game (USA).iso")];
const NSP: &[(&str, &str)] = &[("Game B.nsp", "Test Game (USA).nsp")];
const WUD: &[(&str, &str)] = &[("Game B.wud", "Test Game (USA).wud")];
const SYSTEM: &str = "Test System";

/// Converts to `format`, from 7Z and from ZIP, a "Game A" whose archive has no
/// entries, then one whose archive lacks its last ROM, and checks that the game is
/// skipped with a warning and that "Game B" is converted to `converted`.
async fn assert_skipped(
    system: &str,
    format: &str,
    game_a: &[&str],
    game_b: &[(&str, &str)],
    converted: &str,
) {
    for extension in [SEVENZIP_EXTENSION, ZIP_EXTENSION] {
        for is_empty in [true, false] {
            // given
            let mut env =
                TestEnv::with_archive_without_rom(system, extension, game_a, game_b, is_empty)
                    .await;

            // when
            let output = convert(&mut env, extension, &["-f", format, "--recompress"]).await;

            // then
            let context = format!("{extension}, empty: {is_empty}: {output}");
            if !is_empty {
                let message = format!("⚠ Failed to find \"{}\"", game_a.last().unwrap());
                assert!(output.contains(&message), "{context}");
            }
            let system = env.system().await;
            let directory = env.system_directory(&system).await;
            let expected = [format!("Game A.{extension}"), converted.to_string()];
            assert_eq!(
                dir_entry_names(&directory),
                HashSet::from(expected),
                "{context}"
            );
            let romfile_ids: HashSet<Option<i64>> = env
                .roms_with_romfiles(&system)
                .await
                .iter()
                .map(|rom| rom.romfile_id)
                .collect();
            assert_eq!(romfile_ids.len(), 2, "{context}");
        }
    }
}

/// Runs `convert-roms` on all games with `args` and checks that "Game A" is skipped
/// with one warning, its archive and rows as they were. Returns what was printed.
async fn convert(env: &mut TestEnv, extension: &str, args: &[&str]) -> String {
    let system = env.system().await;
    let path = env
        .system_directory(&system)
        .await
        .join(format!("Game A.{extension}"));
    let stored_path = env.stored_path(&path);
    let tmp_files = dir_entry_names(&env.tmp_directory);
    let (files, _) = game_state(env, "Game A").await;
    let (romfiles, roms) = env.rows().await;
    let romfile = romfiles
        .into_iter()
        .find(|(_, path)| *path == stored_path)
        .unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    env.run(&[&["convert-roms", "-a"], args].concat())
        .await
        .unwrap();

    let output = term.contents();
    let message = format!("in \"{}\", skipping", path.display());
    assert_eq!(output.matches(&message).count(), 1, "{output}");
    assert!(output.contains("⚠ Failed to find"), "{output}");
    assert_eq!(game_state(env, "Game A").await.0, files, "{output}");
    let (new_romfiles, new_roms) = env.rows().await;
    assert!(new_romfiles.contains(&romfile), "{output}");
    for rom in roms.iter().filter(|(_, id)| *id == Some(romfile.0)) {
        assert!(new_roms.contains(rom), "{output}");
    }
    assert_eq!(dir_entry_names(&env.tmp_directory), tmp_files, "{output}");
    output
}

#[tokio::test]
async fn to_archive_of_the_same_format() {
    for extension in [SEVENZIP_EXTENSION, ZIP_EXTENSION] {
        let mut env =
            TestEnv::with_archive_without_rom(SYSTEM, extension, &["Game A.iso"], ISO, true).await;
        let game_b = game_state(&mut env, "Game B").await;

        convert(&mut env, extension, &["-f", &extension.to_uppercase()]).await;

        assert_eq!(game_state(&mut env, "Game B").await, game_b);
    }
}

#[tokio::test]
async fn iso_to_chd() {
    assert_skipped(SYSTEM, "CHD", &["Game A.iso"], ISO, "Game B.chd").await;
}

#[tokio::test]
async fn cue_bin_to_chd() {
    let game_a = ["Game A.cue", "Game A.bin"];
    assert_skipped(SYSTEM, "CHD", &game_a, ISO, "Game B.chd").await;
}

#[tokio::test]
async fn iso_to_cso() {
    assert_skipped(SYSTEM, "CSO", &["Game A.iso"], ISO, "Game B.cso").await;
}

#[tokio::test]
async fn nsp_to_nsz() {
    assert_skipped(SYSTEM, "NSZ", &["Game A.nsp"], NSP, "Game B.nsz").await;
}

#[tokio::test]
async fn iso_to_ore() {
    assert_skipped(SYSTEM, "ORE", &["Game A.iso"], ISO, "Game B.ore").await;
}

#[tokio::test]
async fn cue_bin_to_ore() {
    let game_a = ["Game A.cue", "Game A.bin"];
    assert_skipped(SYSTEM, "ORE", &game_a, ISO, "Game B.ore").await;
}

#[tokio::test]
async fn wiiu_title_to_ore() {
    let game_a = ["00000000", "tmd"];
    assert_skipped(SYSTEM, "ORE", &game_a, ISO, "Game B.ore").await;
}

#[tokio::test]
async fn wiiu_title_to_ore_without_check() {
    // given a title that can still be read without its last ROM
    let files = ["tmd.48", "cetk.48", "00000010", "00000012", "00000012.h3"];
    let game_a = [&files[..], &["00000011"]].concat();
    let mut env =
        TestEnv::with_archive_without_rom(SYSTEM, ZIP_EXTENSION, &game_a, ISO, false).await;
    let title = env.fixture_source("Test Game (USA) (Update)");
    let files = files.map(|name| (name, std::fs::read(title.join(name)).unwrap()));
    let entries = files.each_ref().map(|(name, data)| (*name, &data[..]));
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    write_zip(
        &directory.join("Game A.zip"),
        &entries,
        zip::CompressionMethod::Stored,
    );

    // when, then
    convert(&mut env, ZIP_EXTENSION, &["-f", "ORE", "--no-check"]).await;
    assert!(directory.join("Game B.ore").is_file());
    assert!(!directory.join("Game A.ore").exists());
}

#[tokio::test]
async fn disks_to_ore() {
    let game_a = ["Game A (Disk 1).ipf", "Game A (Disk 2).ipf"];
    let game_b = [
        ("Game B (Disk 1).ipf", "Test Game (Europe) (Disk 1).ipf"),
        ("Game B (Disk 2).ipf", "Test Game (Europe) (Disk 2).ipf"),
    ];
    assert_skipped("Commodore - Amiga", "ORE", &game_a, &game_b, "Game B.ore").await;
}

#[tokio::test]
async fn to_original() {
    let game_a = ["Game A (Disk 1).bin", "Game A (Disk 2).bin"];
    assert_skipped(SYSTEM, "ORIGINAL", &game_a, ISO, "Game B.iso").await;
}

#[tokio::test]
async fn iso_to_rvz() {
    assert_skipped(SYSTEM, "RVZ", &["Game A.iso"], ISO, "Game B.rvz").await;
}

#[tokio::test]
async fn to_sevenzip() {
    let game_a = ["Game A (Disk 1).bin", "Game A (Disk 2).bin"];
    assert_skipped(SYSTEM, "7Z", &game_a, ISO, "Game B.7z").await;
}

#[tokio::test]
async fn wud_to_wux() {
    assert_skipped(SYSTEM, "WUX", &["Game A.wud"], WUD, "Game B.wux").await;
}

#[tokio::test]
async fn to_zip() {
    let game_a = ["Game A (Disk 1).bin", "Game A (Disk 2).bin"];
    assert_skipped(SYSTEM, "ZIP", &game_a, ISO, "Game B.zip").await;
}

#[tokio::test]
async fn iso_to_zso() {
    assert_skipped(SYSTEM, "ZSO", &["Game A.iso"], ISO, "Game B.zso").await;
}
