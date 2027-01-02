use super::*;
use crate::test_support::{TestEnv, logiqx_dat, snapshot};

pub const ROM_A: &[u8] = b"the ROM of System A";

/// Imports a system of this `name`, a game of one ROM, loose. Returns its file in the
/// library.
async fn import_system(
    env: &mut TestEnv,
    name: &str,
    dat_flags: &[&str],
    (game, rom, content): (&str, &str, &[u8]),
) -> PathBuf {
    let dat = env.tmp_directory.join("system.dat");
    std::fs::write(&dat, logiqx_dat(name, &[(game, &[(rom, content)])])).unwrap();
    let args = [&["import-dats"], dat_flags, &[dat.to_str().unwrap()]].concat();
    env.run(&args).await.unwrap();
    let staged = env.tmp_directory.join("staged").join(rom);
    std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
    std::fs::write(&staged, content).unwrap();
    env.run(&["import-roms", "-s", name, staged.to_str().unwrap()])
        .await
        .unwrap();
    let system = find_system_by_name(&mut env.connection, name)
        .await
        .unwrap();
    let romfile = env.romfiles_of(&system).await.remove(0);
    env.romfile_path(&romfile)
}

/// "System A" and "System B", each with its own "Game.iso". Returns the library's file
/// of "System B" too.
pub async fn with_two_systems() -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    import_system(&mut env, "System A", &[], ("Game", "Game.iso", ROM_A)).await;
    let game_b = ("Game", "Game.iso", &b"another ROM, of System B"[..]);
    let library_path = import_system(&mut env, "System B", &[], game_b).await;
    assert!(library_path.ends_with("System B/Game.iso"));
    (env, library_path)
}

/// "System A", an arcade one whose `game` is a ZIP of "1.rom", which `ORIGINAL` exports
/// in a folder of the game's name, and "System B", of a ROM named `rom_b`. Returns the
/// library's file of "System B" too.
pub async fn with_arcade_game(game: &str, rom_b: &str) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    import_system(&mut env, "System A", &["--arcade"], (game, "1.rom", ROM_A)).await;
    env.run(&["convert-roms", "-s", "System A", "-f", "ZIP", "-a"])
        .await
        .unwrap();
    let game_b = ("Game", rom_b, &b"another ROM, of System B"[..]);
    let library_path = import_system(&mut env, "System B", &[], game_b).await;
    assert!(library_path.ends_with(Path::new("System B").join(rom_b)));
    (env, library_path)
}

/// Exports "System A" to `format` in `directory`.
pub async fn export_into(env: &mut TestEnv, format: &str, directory: &Path) -> Result<()> {
    let directory = directory.to_str().unwrap();
    env.run(&[
        "export-roms",
        "-s",
        "System A",
        "-f",
        format,
        "-d",
        directory,
    ])
    .await
}

/// Checks that "System A" is not exported to `directory`, and that no file, in the
/// library or the temporary directory, and no row has changed.
pub async fn assert_refused(env: &mut TestEnv, format: &str, directory: &Path) {
    let files = [snapshot(&env.rom_directory), snapshot(&env.tmp_directory)];
    let rows = env.rows().await;

    // when
    let result = export_into(env, format, directory).await;

    // then
    assert_eq!(
        [snapshot(&env.rom_directory), snapshot(&env.tmp_directory)],
        files,
        "{format}"
    );
    assert_eq!(env.rows().await, rows, "{format}");
    let error = result.unwrap_err().to_string();
    let directory = directory.canonicalize().unwrap();
    assert!(
        error.contains("Refusing to overwrite managed library files")
            && error.contains(directory.to_str().unwrap()),
        "{format}: {error}"
    );
}
