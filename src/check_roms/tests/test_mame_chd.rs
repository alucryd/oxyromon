use crate::chd::{AsRiff, ToChd};
use crate::common::{CommonRomfile, FromPath};
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;

    let cd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let dvd_path = env.fixture("Test Game (USA, Europe) (ISO).chd").await;
    let hd_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    let riff_path = env.fixture("Test Game (USA, Europe) (LD).riff").await;
    let ld_chd = CommonRomfile::from_path(&riff_path)
        .unwrap()
        .as_riff()
        .await
        .unwrap()
        .to_chd(&env.progress_bar, &env.tmp_directory, &[], &None, None)
        .await
        .unwrap();
    let ld_path = ld_chd.romfile.path;

    let cases = [
        ("cdgame", "cd_disk", cd_path),
        ("dvdgame", "dvd_disk", dvd_path),
        ("hdgame", "hd_disk", hd_path),
        ("ldgame", "ld_disk", ld_path),
    ];

    let mut chd_sha1s = Vec::new();
    for (_, _, path) in &cases {
        chd_sha1s.push(chd_sha1(path).await);
    }
    let disks: Vec<_> = cases
        .iter()
        .zip(&chd_sha1s)
        .map(|((_, disk, _), chd_sha1)| [(*disk, chd_sha1.as_str())])
        .collect();
    let machines: Vec<_> = cases
        .iter()
        .zip(&disks)
        .map(|((machine, _, _), disks)| (*machine, None, &disks[..]))
        .collect();
    env.import_mame_disk_dat("Test System (MAME)", &machines)
        .await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let import_paths: Vec<_> = cases.iter().map(|(_, _, path)| path.as_path()).collect();
    env.import_roms(&import_paths).await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 4);
    for romfile in &romfiles {
        assert!(!romfile.path.contains("/Trash/"));
        assert!(env.romfile_path(romfile).is_file());
    }
    for (machine, disk, _) in &cases {
        assert!(
            system_directory
                .join(machine)
                .join(format!("{disk}.chd"))
                .is_file()
        );
    }
}
