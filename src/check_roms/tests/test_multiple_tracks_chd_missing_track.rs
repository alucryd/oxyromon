use crate::chd::ToChd;
use crate::common::{AsCueBin, CommonRomfile, FromPath};
use crate::model::Romfile;
use crate::test_support::{DAT, TestEnv};

#[tokio::test]
async fn test() {
    // given a game of two tracks, whose CHD only holds the first
    let mut env = TestEnv::with_dat(DAT).await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let cue_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).cue")
        .await;
    env.import_roms(&[&chd_path, &cue_path]).await;
    let is_chd = |romfile: &Romfile| romfile.path.ends_with(".chd");
    let romfile = env.romfiles().await.into_iter().find(is_chd).unwrap();
    let track = "Test Game (USA, Europe) (CUE BIN) (Track 01).bin";
    let bin_path = env.fixture(track).await;
    let short_cue_path = env.tmp_directory.join("first track.cue");
    std::fs::write(
        &short_cue_path,
        format!("FILE \"{track}\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n"),
    )
    .unwrap();
    let chd = CommonRomfile::from_path(&short_cue_path)
        .unwrap()
        .as_cue_bin(vec![CommonRomfile::from_path(&bin_path).unwrap()])
        .unwrap()
        .to_chd(&env.progress_bar, &env.tmp_directory, &[], &None, None)
        .await
        .unwrap();
    std::fs::rename(&chd.romfile.path, env.romfile_path(&romfile)).unwrap();

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then
    let romfile = env.romfiles().await.into_iter().find(is_chd).unwrap();
    assert!(romfile.path.contains("/Trash/"));
    assert!(env.romfile_path(&romfile).is_file());
}
