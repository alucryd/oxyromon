use super::*;
use tempfile::TempDir;

/// The sync's commit step reports the sealing it does, exactly as much as
/// the batch said it had left to write, no more and no less.
#[tokio::test]
async fn test() {
    // given a batch with a game compressed into it, and bytes left to seal
    let dir = TempDir::new().unwrap();
    let store = dir.path().join(ore_rs::STORE_DIR);
    prepare_store(&store, 0).unwrap();
    let input = dir.path().join("game.bin");
    let data: Vec<u8> = (0..200_000u32)
        .map(|i| (i.wrapping_mul(31) ^ (i >> 5)) as u8)
        .collect();
    std::fs::write(&input, &data).unwrap();
    // Any bytes are the ROM of a floppy platform: taken whole, header not read
    let options = Options {
        platform: Some("amiga"),
        ..Options::default()
    };
    let mut batch = StoreBatch::open(&store, &options).unwrap();
    let ore = dir.path().join("game.ore");
    batch
        .compress(&input, &ore, &options, &[], &mut |_| {})
        .unwrap();
    let unsealed = batch.unsealed();
    assert!(unsealed > 0);

    // when the batch is committed as the sync runs it
    let bar = ProgressBar::new(0);
    commit_batch(&bar, batch).await.unwrap();

    // then the bar counted exactly the bytes the batch had left to seal
    assert_eq!(bar.position(), unsealed);
    // and the thin ORE landed
    assert!(ore.is_file());
}
