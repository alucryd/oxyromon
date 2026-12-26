use super::*;
use crate::test_support::{TestEnv, dir_entry_names, synthetic_cd, write_cd_ore};

const TRACKS: [&str; 2] = ["Game (Track 1).bin", "Game (Track 2).bin"];

/// Imports a DAT of this `version` listing one game of `roms`.
async fn import_dat(env: &mut TestEnv, version: &str, roms: &[(&str, Vec<u8>)]) {
    let roms: Vec<(&str, &[u8])> = roms
        .iter()
        .map(|(name, data)| (*name, data.as_slice()))
        .collect();
    env.import_games_dat("Test System", version, &[("Game", &roms)])
        .await;
}

/// Writes `roms` into a new directory `name` beside the library.
fn stage(env: &TestEnv, name: &str, roms: &[(&str, Vec<u8>)]) -> PathBuf {
    let directory = env.sibling_directory(name);
    for (name, data) in roms {
        std::fs::write(directory.join(name), data).unwrap();
    }
    directory
}

/// Imports the last of `roms`, a cue sheet, into a library whose one file is an
/// ORE of the others, and asserts that the ORE keeps its own cue sheet, the one
/// before it, and that the new one is a file of its own beside it.
async fn assert_second_sheet_beside_ore(env: &mut TestEnv, roms: &[(&str, Vec<u8>)]) {
    // given
    let (held_name, held_sheet) = &roms[2];
    let (sheet_name, sheet) = &roms[3];
    let ore_romfile = env.single_romfile().await;
    let ore_path = env.romfile_path(&ore_romfile);
    let ore = std::fs::read(&ore_path).unwrap();
    let staged = stage(env, "second", &roms[3..]);

    // when
    env.import_roms(&[&staged]).await;

    // then
    let directory = tempfile::TempDir::new_in(&env.tmp_directory).unwrap();
    let files = CommonRomfile::from_path(&ore_path)
        .unwrap()
        .as_ore()
        .unwrap()
        .to_cue_bin_files(&env.progress_bar, &directory.path(), None)
        .await
        .unwrap();
    assert!(
        std::fs::read(&files.cue_romfile.path).unwrap() == *held_sheet,
        "\"{held_name}\" is no longer in the ORE"
    );
    assert!(std::fs::read(&ore_path).unwrap() == ore);

    let system = env.system().await;
    let sheet_path = env.system_directory(&system).await.join(sheet_name);
    assert_eq!(std::fs::read(&sheet_path).unwrap(), *sheet);
    assert!(dir_entry_names(&staged).is_empty());

    let roms_with_romfiles = env.roms_with_romfiles(&system).await;
    assert_eq!(roms_with_romfiles.len(), roms.len());
    for rom in roms_with_romfiles {
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        let path = if rom.name == *sheet_name {
            &sheet_path
        } else {
            &ore_path
        };
        assert_eq!(env.romfile_path(&romfile), *path, "{}", rom.name);
    }
}

/// Converts the library to ORIGINAL and asserts that it is `roms` again.
async fn assert_original_gives_back(env: &mut TestEnv, roms: &[(&str, Vec<u8>)]) {
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    assert_eq!(dir_entry_names(&directory).len(), roms.len());
    for (name, data) in roms {
        assert!(
            std::fs::read(directory.join(name)).unwrap() == *data,
            "{name}"
        );
    }
}

/// Imports a CD with the first of `sheets`, converted to ORE on import, then the
/// second.
async fn assert_kept_with_prefer_format(sheets: [&str; 2]) {
    let mut env = TestEnv::new().await;
    let roms = synthetic_cd(TRACKS, sheets);
    import_dat(&mut env, "20261225", &roms).await;
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "ORE", system.id).await;
    let staged = stage(&env, "first", &roms[..3]);
    env.import_roms(&[&staged]).await;

    assert_second_sheet_beside_ore(&mut env, &roms).await;
    assert_original_gives_back(&mut env, &roms).await;
}

#[tokio::test]
async fn converted_on_import() {
    assert_kept_with_prefer_format(["Game (1).cue", "Game (2).cue"]).await;
}

#[tokio::test]
async fn converted_on_import_with_the_later_sheet() {
    assert_kept_with_prefer_format(["Game (2).cue", "Game (1).cue"]).await;
}

/// `convert-roms` takes complete games only: the DAT lists the second sheet later.
#[tokio::test]
async fn converted_before_the_dat_lists_it() {
    let mut env = TestEnv::new().await;
    let roms = synthetic_cd(TRACKS, ["Game (1).cue", "Game (2).cue"]);
    import_dat(&mut env, "20261225", &roms[..3]).await;
    let staged = stage(&env, "first", &roms[..3]);
    env.import_roms(&[&staged]).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    import_dat(&mut env, "20261226", &roms).await;

    assert_second_sheet_beside_ore(&mut env, &roms).await;
    assert_original_gives_back(&mut env, &roms).await;
}

#[tokio::test]
async fn imported_ore_of_an_upper_case_sheet() {
    let mut env = TestEnv::new().await;
    let roms = synthetic_cd(TRACKS, ["Game (1).CUE", "Game (2).cue"]);
    import_dat(&mut env, "20261225", &roms).await;
    let staged = stage(&env, "first", &roms[..3]);
    let ore_path = env.tmp_directory.join("Game.ore");
    write_cd_ore(&staged.join(roms[2].0), &ore_path);
    env.import_roms(&[&ore_path]).await;

    assert_second_sheet_beside_ore(&mut env, &roms).await;
}
