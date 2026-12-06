use super::*;
use crate::config::TestDatabase;
use sqlx::sqlite::SqliteConnectOptions;

#[tokio::test]
async fn test() {
    // given ROMs imported before their names' `\` read as `/`
    let db = TestDatabase::new();
    let options = SqliteConnectOptions::new()
        .filename(db.path())
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    MIGRATOR.run_to(20261204000002, &pool).await.unwrap();
    sqlx::query("INSERT INTO systems (id, name, description, version) VALUES (1, 's', 's', '1')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO games (id, name, description, regions, system_id) VALUES (1, 'g', 'g', 'US', 1)",
    )
    .execute(&pool)
    .await
    .unwrap();
    for name in [
        "PCSG00102\\eboot.bin",
        "PCSG00102\\sce_sys\\param.sfo",
        // a game holding both spellings of one name
        "PCSG00102\\work.bin",
        "PCSG00102/work.bin",
        "plain.bin",
    ] {
        sqlx::query("INSERT INTO roms (name, size, game_id) VALUES (?, 1, 1)")
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
    }

    // when
    MIGRATOR.run(&pool).await.unwrap();

    // then each name reads with `/`, but where the game holds it already
    let names: Vec<(String,)> = sqlx::query_as("SELECT name FROM roms ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    let names: Vec<String> = names.into_iter().map(|(name,)| name).collect();
    assert_eq!(
        names,
        [
            "PCSG00102/eboot.bin",
            "PCSG00102/sce_sys/param.sfo",
            "PCSG00102\\work.bin",
            "PCSG00102/work.bin",
            "plain.bin",
        ]
    );
}
