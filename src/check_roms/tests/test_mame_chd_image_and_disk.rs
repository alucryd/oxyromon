use super::{completion_and_linked_roms, import_chd_as_image_and_disk};
use crate::model::Completion;

#[tokio::test]
async fn test() {
    // given a game listing an image and a disk, whose name comes first, and the
    // one CHD that holds both, linked to both
    let game = "Test Game (USA, Europe) (ISO)";
    let (mut env, chd_path) =
        import_chd_as_image_and_disk(game, "AAA disk", "Test Game (USA, Europe) (ISO).chd").await;
    let romfile = env.single_romfile().await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the CHD passes where it is, still the image and the disk
    assert!(chd_path.is_file());
    assert_eq!(env.single_romfile().await.path, romfile.path);
    let (completion, linked) = completion_and_linked_roms(&mut env, game).await;
    assert_eq!(completion, Completion::Full as i64);
    assert_eq!(linked, ["AAA disk", "Test Game (USA, Europe) (ISO).iso"]);
}
