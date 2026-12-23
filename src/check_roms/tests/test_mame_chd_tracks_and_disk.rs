use super::{completion_and_linked_roms, import_chd_as_image_and_disk};
use crate::model::Completion;

#[tokio::test]
async fn test() {
    // given a game listing a CD's cue sheet and tracks and a disk, whose name
    // comes first, the one CHD that holds the CD linked to the tracks and the
    // disk, and the cue sheet imported
    let game = "Test Game (USA, Europe) (CUE BIN)";
    let (mut env, chd_path) = import_chd_as_image_and_disk(
        game,
        "AAA disk",
        "Test Game (USA, Europe) (Multiple Tracks).chd",
    )
    .await;
    let cue_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).cue")
        .await;
    env.import_roms(&[&cue_path]).await;
    let all = [
        "AAA disk",
        "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
        "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
        "Test Game (USA, Europe) (CUE BIN).cue",
    ];
    let (completion, linked) = completion_and_linked_roms(&mut env, game).await;
    assert_eq!(completion, Completion::Full as i64);
    assert_eq!(linked, all);

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the CHD passes where it is, still the tracks and the disk
    assert!(chd_path.is_file());
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    assert!(
        romfiles
            .iter()
            .all(|romfile| !romfile.path.contains("/Trash/"))
    );
    let (completion, linked) = completion_and_linked_roms(&mut env, game).await;
    assert_eq!(completion, Completion::Full as i64);
    assert_eq!(linked, all);
}
