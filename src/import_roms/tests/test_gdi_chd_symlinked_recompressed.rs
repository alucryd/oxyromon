use super::*;
use crate::test_support::{WUD_DAT, synthetic_bytes};

/// Imports with `flag`, into a system that does not list it, a GDI set's CHD that the library
/// reaches through a symlink of another name, and whose size is no longer its row's: checks that
/// it stays.
async fn assert_kept(flag: &str) {
    // given tracks that all have another size when extracted as CUE/BIN
    let mut set = vec![(
        "disc.gdi",
        b"5\n1 0 4 2352 track01.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2352 track03.bin 0\n4 45200 0 2352 track04.raw 0\n5 45400 4 2352 track05.bin 0\n"
            .to_vec(),
    )];
    for (name, sectors, salt) in [
        ("track01.bin", 450, 1),
        ("track02.raw", 16, 2),
        ("track03.bin", 200, 3),
        ("track04.raw", 200, 4),
        ("track05.bin", 200, 5),
    ] {
        set.push((name, synthetic_bytes(sectors * 2352, 51, salt)));
    }
    let mut env = library_with_files(&[("Game A", &as_roms(&set))], &[]).await;
    env.import_dats(&[WUD_DAT]).await;
    let dump = gdi_only_chd(&env, &set, "dump").await;
    let folder = env.tmp_directory.join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::os::unix::fs::symlink(&dump, folder.join("link.chd")).unwrap();
    env.run(&["import-roms", "-s", "Test System", folder.to_str().unwrap()])
        .await
        .unwrap();
    let romfile = env.single_romfile().await;
    let link = env.romfile_path(&romfile);
    assert!(link.is_symlink());
    update_romfile(
        &mut env.connection,
        romfile.id,
        &romfile.path,
        u64::try_from(romfile.size).unwrap() + 1,
        romfile.system_id,
    )
    .await
    .unwrap();

    // when
    let output = import_with_output(&mut env, &["-s", "Test System (WUD)", flag], &dump).await;

    // then
    assert!(output.contains("Already imported"), "{output}");
    assert!(dump.is_file());
    assert_eq!(std::fs::read_link(&link).unwrap(), dump);
}

#[tokio::test]
async fn test_trash() {
    assert_kept("-t").await;
}

#[tokio::test]
async fn test_delete() {
    assert_kept("-d").await;
}
