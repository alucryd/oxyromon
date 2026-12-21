use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv, chd_sha1};

/// Imports a DAT of two GDI games, the first of which lists a disk too, then
/// the disk's CHD. Returns that CHD's path in the library and the sets' ZIPs.
async fn import_disk(env: &mut TestEnv) -> (PathBuf, Vec<PathBuf>) {
    let spec = |game_name, seed| SyntheticGdiSpec {
        game_name,
        seed,
        ..Default::default()
    };
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[spec(BAD_GDI_GAME, 71), spec(GOOD_GDI_GAME, 72)],
    );
    let disk = env
        .fixture("Test Game (USA, Europe) (Single Track).chd")
        .await;
    let sha1 = chd_sha1(&disk).await;
    let dat = std::fs::read_to_string(&set.dat_path).unwrap().replacen(
        "\t</game>\n",
        &format!("\t\t<disk name=\"cdrom\" sha1=\"{sha1}\" status=\"verified\" />\n\t</game>\n"),
        1,
    );
    std::fs::write(&set.dat_path, dat).unwrap();
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[disk.as_path()]).await;
    let romfile = env.single_romfile().await;
    let disk_path = env.romfile_path(&romfile);
    let system = env.system().await;
    assert_eq!(
        disk_path,
        env.system_directory(&system)
            .await
            .join(format!("{BAD_GDI_GAME}.chd"))
    );
    let zip_paths = set.games.into_iter().map(|game| game.zip_path).collect();
    (disk_path, zip_paths)
}

/// Converts both games to CHD, and checks that the first, whose disk has the
/// place of its set's CHD, stays as it was, and that the second is converted.
async fn assert_disk_kept(env: &mut TestEnv, disk_path: &Path) {
    let system_directory = disk_path.parent().unwrap();
    let disk = std::fs::read(disk_path).unwrap();
    let before = bad_gdi_game_rows(env).await;
    assert!(before.0.iter().all(|(_, path)| path.is_some()));
    assert_eq!(before.1, Completion::Full as i64);

    assert_bad_gdi_game_skipped(
        env,
        system_directory,
        &["convert-roms", "-f", "CHD", "-a"],
        &format!("{BAD_GDI_GAME}.chd\" already exists"),
    )
    .await;

    assert!(std::fs::read(disk_path).unwrap() == disk);
    assert_eq!(bad_gdi_game_rows(env).await, before);
    assert!(
        system_directory
            .join(format!("{GOOD_GDI_GAME}.chd"))
            .is_file()
    );
}

#[tokio::test]
async fn test_zip() {
    let mut env = TestEnv::new().await;
    let (disk_path, zip_paths) = import_disk(&mut env).await;
    env.import_roms(&[&zip_paths[0], &zip_paths[1]]).await;
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    assert!(disk_path.with_extension("zip").is_file());

    assert_disk_kept(&mut env, &disk_path).await;
}

#[tokio::test]
async fn test_loose() {
    let mut env = TestEnv::new().await;
    let (disk_path, zip_paths) = import_disk(&mut env).await;
    env.import_roms(&[&zip_paths[0], &zip_paths[1]]).await;
    // to ZIP first, as the import extracted the first set, which lacks the disk
    for format in ["ZIP", "ORIGINAL"] {
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();
    }
    assert!(
        disk_path
            .with_file_name(BAD_GDI_GAME)
            .join("disc.gdi")
            .is_file()
    );

    assert_disk_kept(&mut env, &disk_path).await;
}

#[tokio::test]
async fn test_prefer_format() {
    // given
    let mut env = TestEnv::new().await;
    let (disk_path, zip_paths) = import_disk(&mut env).await;
    let disk = std::fs::read(&disk_path).unwrap();
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "CHD", system.id).await;

    // when
    env.import_roms(&[&zip_paths[0], &zip_paths[1]]).await;

    // then the first set stays loose, as its ZIP was extracted, and the second is converted
    assert!(std::fs::read(&disk_path).unwrap() == disk);
    assert!(
        disk_path
            .with_file_name(format!("{GOOD_GDI_GAME}.chd"))
            .is_file()
    );
    let (rows, completion) = bad_gdi_game_rows(&mut env).await;
    assert_eq!(completion, Completion::Full as i64);
    for (name, path) in rows {
        let path = env.rom_directory.join(path.unwrap());
        let file_name = match name.as_str() {
            "cdrom" => format!("{BAD_GDI_GAME}.chd"),
            _ => name,
        };
        assert!(path.is_file() && path.ends_with(file_name));
    }
}
