use super::*;
use crate::config::TestDatabase;
use sqlx::sqlite::SqliteConnectOptions;

#[tokio::test]
async fn test() {
    // given names an older version imported, one only the `\` to `/`
    // migration turns into a traversal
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
    for (id, name) in [(1, "s"), (2, "../s")] {
        sqlx::query("INSERT INTO systems (id, name, description, version) VALUES (?, ?, 's', '1')")
            .bind(id)
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
    }
    for (id, name, system_id) in [(1, "g", 1), (2, "a/.. /b", 1), (3, "h", 2)] {
        sqlx::query(
            "INSERT INTO games (id, name, description, regions, system_id) VALUES (?, ?, 'g', 'US', ?)",
        )
        .bind(id)
        .bind(name)
        .bind(system_id)
        .execute(&pool)
        .await
        .unwrap();
    }
    for (name, game_id) in [
        ("..\\..\\evil.bin", 1),
        ("PS3_GAME/../x", 1),
        ("plain.bin", 1),
        ("PCSG00102\\eboot.bin", 1),
        ("lost.bin", 2),
    ] {
        sqlx::query("INSERT INTO roms (name, size, game_id) VALUES (?, 1, ?)")
            .bind(name)
            .bind(game_id)
            .execute(&pool)
            .await
            .unwrap();
    }
    pool.close().await;

    // when the upgrade runs the remaining migrations
    let pool = establish_connection(db.path().to_str().unwrap()).await;

    // then only safe names are left
    let names = |table| {
        let pool = pool.clone();
        async move {
            let names: Vec<(String,)> = sqlx::query_as(AssertSqlSafe(format!(
                "SELECT name FROM {table} ORDER BY id"
            )))
            .fetch_all(&pool)
            .await
            .unwrap();
            names.into_iter().map(|(name,)| name).collect::<Vec<_>>()
        }
    };
    assert_eq!(names("systems").await, ["s"]);
    assert_eq!(names("games").await, ["g"]);
    assert_eq!(names("roms").await, ["plain.bin", "PCSG00102/eboot.bin"]);
    assert_eq!(names_check(&pool).await, 0);

    // when a start died before the cleanup ended, its flag still set
    sqlx::query("INSERT INTO unsafe_names_check (pending) VALUES (1)")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO roms (name, size, game_id) VALUES ('../evil.bin', 1, 1)")
        .execute(&pool)
        .await
        .unwrap();
    pool.close().await;
    let pool = establish_connection(db.path().to_str().unwrap()).await;

    // then the next start cleans up, and clears it
    let names: Vec<(String,)> = sqlx::query_as("SELECT name FROM roms ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(!names.iter().any(|(name,)| name == "../evil.bin"));
    assert_eq!(names_check(&pool).await, 0);
}

async fn names_check(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM unsafe_names_check")
        .fetch_one(pool)
        .await
        .unwrap()
}
