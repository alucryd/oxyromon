use super::*;
use crate::test_support::{TestEnv, chd_sha1, logiqx_dat};

const TRACKS: [&str; 3] = ["track01.iso", "track02.raw", "track03.iso"];

/// A DAT whose "Game A" lists the GDI set made from `SET` and, as a disk, the CHD of the one made
/// from `disk_seed`: both CHDs would be named after the game.
async fn import_dat(disk_seed: u8) -> TestEnv {
    let mut env = TestEnv::new().await;
    let disk = gdi_only_chd(&env, &gdi_only_set(disk_seed), "disk").await;
    let sha1 = chd_sha1(&disk).await;
    let dat = logiqx_dat("Test System", &[("Game A", &as_roms(&gdi_only_set(SET)))]).replace(
        "\t</game>\n",
        &format!("\t\t<disk name=\"cdrom\" sha1=\"{sha1}\" status=\"verified\" />\n\t</game>\n"),
    );
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env
}

const SET: u8 = 47;
const OTHER_SET: u8 = 48;

/// Imports the CHDs of the sets made from `first` and `second`, one of them the disk: checks that
/// the first, which has the ROMs `names`, is not replaced, and that the second stays.
async fn assert_first_kept(first: u8, second: u8, names: &[&str]) {
    // given
    let mut env = import_dat(OTHER_SET).await;
    let first = gdi_only_chd(&env, &gdi_only_set(first), "first").await;
    let second = gdi_only_chd(&env, &gdi_only_set(second), "second").await;
    let sha1 = chd_sha1(&first).await;

    // when
    import_with_output(&mut env, &["-u", "skip", "-d"], &first).await;
    let output = import_with_output(&mut env, &["-u", "skip", "-d"], &second).await;

    // then
    assert!(output.contains("is already there"), "{output}");
    assert!(second.is_file());
    let romfile = env.single_romfile().await;
    let chd_path = env.romfile_path(&romfile);
    assert_eq!(chd_sha1(&chd_path).await, sha1);
    assert_eq!(rom_names_at(&mut env, &chd_path).await, names);
}

#[tokio::test]
async fn test_after_the_disk() {
    assert_first_kept(OTHER_SET, SET, &["cdrom"]).await;
}

#[tokio::test]
async fn test_before_the_disk() {
    assert_first_kept(SET, OTHER_SET, &TRACKS).await;
}

#[tokio::test]
async fn test_one_chd_for_both() {
    // given
    let mut env = import_dat(SET).await;

    for name in ["first", "second"] {
        let dump = gdi_only_chd(&env, &gdi_only_set(SET), name).await;

        // when
        import_with_output(&mut env, &["-u", "skip", "-t"], &dump).await;

        // then
        assert!(!dump.exists());
    }
    let romfile = env.single_romfile().await;
    let chd_path = env.romfile_path(&romfile);
    assert_eq!(
        rom_names_at(&mut env, &chd_path).await,
        ["cdrom", "track01.iso", "track02.raw", "track03.iso"]
    );
}
