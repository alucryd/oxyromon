use crate::test_support::{AMIGA_DAT, TestEnv};
use sqlx::{Connection, SqliteConnection};
use std::time::Duration;

/// Another connection commits all through the conversion, its check included:
/// the ORE's rows are stored all the same.
#[tokio::test]
async fn test() {
    // given a game of two disks, whose check reads the database
    let disks = [
        "Test Game (Europe) (Disk 1).ipf",
        "Test Game (Europe) (Disk 2).ipf",
    ];
    let mut env = TestEnv::with_dat(AMIGA_DAT).await;
    let paths = [env.fixture(disks[0]).await, env.fixture(disks[1]).await];
    env.import_roms(&[&paths[0], &paths[1]]).await;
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

    // when
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    assert!(!writer.is_finished());
    writer.abort();

    // then
    let system = env.system().await;
    let path = env
        .system_directory(&system)
        .await
        .join("Test Game (Europe).ore");
    let romfile = env.single_romfile().await;
    assert_eq!(env.romfile_path(&romfile), path);
    env.assert_set(&path, "amiga", &disks);
}
