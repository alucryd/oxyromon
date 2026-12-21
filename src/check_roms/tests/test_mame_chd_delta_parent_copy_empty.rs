use super::create_parent_and_delta_hd;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a split set, and another game listing the parent's disk under a
    // name that sorts first, its copy of the CHD imported and since emptied
    let mut env = TestEnv::new().await;
    let (parent_chd, child_chd) = create_parent_and_delta_hd(&env).await;
    let parent_sha1 = chd_sha1(&parent_chd).await;
    let child_sha1 = chd_sha1(&child_chd).await;
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[
            ("another", None, &[("adisk", &parent_sha1)]),
            ("parent", None, &[("parentdisk", &parent_sha1)]),
            ("clone", Some("parent"), &[("clonedisk", &child_sha1)]),
        ],
    )
    .await;
    let copy = env.tmp_directory.join("adisk.chd");
    std::fs::copy(&parent_chd, &copy).unwrap();
    for chd in [&copy, &parent_chd, &child_chd] {
        env.run(&["import-roms", "-u", "first", chd.to_str().unwrap()])
            .await
            .unwrap();
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let [copy_path, parent_path, clone_path] = [
        ("another", "adisk"),
        ("parent", "parentdisk"),
        ("clone", "clonedisk"),
    ]
    .map(|(game, disk)| system_directory.join(game).join(format!("{disk}.chd")));
    assert!(copy_path.is_file() && parent_path.is_file() && clone_path.is_file());
    env.truncate(&copy_path, 0).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the empty copy fails, and the clone is verified through the
    // parent's CHD that is one
    let output = term.contents();
    assert!(
        output.contains("\"clonedisk.chd\" OK")
            && output.contains("\"parentdisk.chd\" OK")
            && !output.contains("cannot be verified")
            && output.contains("2/3 files passed, 1 moved to trash"),
        "unexpected output:\n{output}"
    );
    assert!(parent_path.is_file() && clone_path.is_file());
    assert!(!copy_path.exists());
    assert!(system_directory.join("Trash").join("adisk.chd").is_file());
    assert_eq!(env.romfiles().await.len(), 3);
}
