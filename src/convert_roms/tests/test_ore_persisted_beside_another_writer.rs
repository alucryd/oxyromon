use crate::test_support::{AMIGA_DAT, TestEnv};
use sqlx::{Connection, SqliteConnection};
use std::time::Duration;

const DISKS: [&str; 2] = [
    "Test Game (Europe) (Disk 1).ipf",
    "Test Game (Europe) (Disk 2).ipf",
];

/// Runs `args` while another connection commits all through the conversion,
/// its check included, then expects the game's ROMs in one ORE, `name`.
async fn assert_stored(env: &mut TestEnv, args: &[&str], name: &str) {
    let database: String = sqlx::query_scalar("SELECT file FROM pragma_database_list")
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    let mut other = SqliteConnection::connect(&database).await.unwrap();
    sqlx::query("CREATE TABLE ticks (tick INTEGER)")
        .execute(&mut other)
        .await
        .unwrap();
    let writer = tokio::spawn(async move {
        loop {
            sqlx::query("INSERT INTO ticks VALUES (1)")
                .execute(&mut other)
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_micros(100)).await;
        }
    });

    env.run(args).await.unwrap();
    assert!(!writer.is_finished());
    writer.abort();

    let system = env.system().await;
    let path = env.system_directory(&system).await.join(name);
    let romfile = env.single_romfile().await;
    assert_eq!(env.romfile_path(&romfile), path);
    assert_eq!(romfile.size as u64, std::fs::metadata(&path).unwrap().len());
    let roms = env.roms_with_romfiles(&system).await;
    assert!(roms.len() > 1);
    assert!(roms.iter().all(|rom| rom.romfile_id == Some(romfile.id)));
}

const TO_ORE: &[&str] = &["convert-roms", "-f", "ORE", "-a"];
const TO_SEVENZIP: &[&str] = &["convert-roms", "-f", "7Z", "-a"];
const RECOMPRESS: &[&str] = &["convert-roms", "-f", "ORE", "-a", "-r"];

const CD: &str = "Test Game (USA, Europe) (CUE BIN).ore";
const TITLE: &str = "Test Game (USA) (Update).ore";

async fn cue_bin() -> TestEnv {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    for name in [
        "Test Game (USA, Europe) (Multiple Tracks).cue",
        "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
        "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
    ] {
        let path = env.fixture(name).await;
        env.import_roms(&[&path]).await;
    }
    env
}

async fn title() -> TestEnv {
    let mut env = TestEnv::with_dat("Test System (20261025) (CDN).dat").await;
    let folder = env.fixture("Test Game (USA) (Update)").await;
    env.run(&["import-roms", folder.to_str().unwrap()])
        .await
        .unwrap();
    env
}

async fn disks() -> TestEnv {
    let mut env = TestEnv::with_dat(AMIGA_DAT).await;
    let paths = [env.fixture(DISKS[0]).await, env.fixture(DISKS[1]).await];
    env.import_roms(&[&paths[0], &paths[1]]).await;
    env
}

#[tokio::test]
async fn test_set() {
    let mut env = disks().await;
    let name = "Test Game (Europe).ore";
    assert_stored(&mut env, TO_ORE, name).await;
    let system = env.system().await;
    let path = env.system_directory(&system).await.join(name);
    env.assert_set(&path, "amiga", &DISKS);
}

#[tokio::test]
async fn test_cue_bin() {
    assert_stored(&mut cue_bin().await, TO_ORE, CD).await;
}

#[tokio::test]
async fn test_archived_cue_bin() {
    let mut env = cue_bin().await;
    env.run(TO_SEVENZIP).await.unwrap();
    assert_stored(&mut env, TO_ORE, CD).await;
}

#[tokio::test]
async fn test_title() {
    assert_stored(&mut title().await, TO_ORE, TITLE).await;
}

#[tokio::test]
async fn test_archived_title() {
    let mut env = title().await;
    env.run(TO_SEVENZIP).await.unwrap();
    assert_stored(&mut env, TO_ORE, TITLE).await;
}

#[tokio::test]
async fn test_recompressed() {
    for (mut env, name) in [
        (cue_bin().await, CD),
        (title().await, TITLE),
        (disks().await, "Test Game (Europe).ore"),
    ] {
        env.run(TO_ORE).await.unwrap();
        assert_stored(&mut env, RECOMPRESS, name).await;
    }
}
