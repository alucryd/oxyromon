use super::{completion_and_linked_roms, import_chd_as_image_and_disk, import_image_and_disk_dat};
use crate::model::Completion;
use crate::test_support::{RecordingTerm, chd_sha1};

#[tokio::test]
async fn test() {
    // given a game listing an image and a disk, the one CHD that holds both
    // linked to both, and an update of the DAT giving the disk another SHA-1
    let game = "Test Game (USA, Europe) (ISO)";
    let (mut env, chd_path) =
        import_chd_as_image_and_disk(game, "AAA disk", "Test Game (USA, Europe) (ISO).chd").await;
    let other_sha1 =
        chd_sha1(&env.fixture_source("Test Game (USA, Europe) (Single Track).chd")).await;
    import_image_and_disk_dat(&mut env, "20200722", game, "AAA disk", &other_sha1).await;
    let romfile = env.single_romfile().await;
    let (completion, linked) = completion_and_linked_roms(&mut env, game).await;
    assert_eq!(completion, Completion::Full as i64);
    assert_eq!(linked, ["AAA disk", "Test Game (USA, Europe) (ISO).iso"]);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the CHD passes where it is, still the image, and the disk it no
    // longer holds reads as missing, its game incomplete
    assert!(chd_path.is_file());
    assert_eq!(env.single_romfile().await.path, romfile.path);
    let (completion, linked) = completion_and_linked_roms(&mut env, game).await;
    assert_eq!(completion, Completion::Partial as i64);
    assert_eq!(linked, ["Test Game (USA, Europe) (ISO).iso"]);
    let output = term.contents();
    assert!(
        output.contains("does not hold \"AAA disk\"")
            && output.contains("All 1 files passed integrity check"),
        "unexpected output:\n{output}"
    );
}
