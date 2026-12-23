use super::*;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a MAME hard disk CHD imported once
    let mut env = TestEnv::new().await;
    let fixture = "Test Game (USA, Europe) (RDSK).chd";
    let sha1 = chd_sha1(&env.fixture_source(fixture)).await;
    env.import_mame_disk_dat(
        "Test System (MAME HD CHD)",
        &[("hdgame", None, &[("hdgame_v1.0", &sha1)])],
    )
    .await;
    let chd_path = env.fixture(fixture).await;
    env.import_roms(&[&chd_path]).await;
    let romfile = env.single_romfile().await;

    // when a copy of it is imported again, trashing duplicates
    let duplicate_path = env.fixture(fixture).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["import-roms", "-t", duplicate_path.to_str().unwrap()])
        .await
        .unwrap();

    // then the copy is moved to Trash/Duplicate without its image being
    // extracted to be matched against any other game
    assert!(!duplicate_path.exists());
    assert!(env.romfile_path(&romfile).is_file());
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let trashed: Vec<&Romfile> = romfiles
        .iter()
        .filter(|trashed| trashed.id != romfile.id)
        .collect();
    let trashed_path = Path::new(&trashed[0].path);
    assert!(
        trashed_path
            .components()
            .any(|component| component.as_os_str() == "Trash")
            && trashed_path
                .components()
                .any(|component| component.as_os_str() == "Duplicate")
    );
    assert!(env.romfile_path(trashed[0]).is_file());
    let output = term.contents();
    assert!(
        output.contains("Already imported") && !output.contains("Extracting"),
        "unexpected output:\n{output}"
    );
}
