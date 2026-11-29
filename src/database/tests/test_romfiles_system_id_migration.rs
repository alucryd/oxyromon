use super::*;
use crate::config::TestDatabase;
use sqlx::sqlite::SqliteConnectOptions;

async fn insert_romfile(pool: &SqlitePool, path: &str, parent_id: Option<i64>) -> i64 {
    sqlx::query("INSERT INTO romfiles (path, size, parent_id) VALUES (?, 1, ?)")
        .bind(path)
        .bind(parent_id)
        .execute(pool)
        .await
        .unwrap()
        .last_insert_rowid()
}

async fn insert_rom(pool: &SqlitePool, name: &str, game_id: i64, romfile_id: i64) -> i64 {
    sqlx::query("INSERT INTO roms (name, size, game_id, romfile_id) VALUES (?, 1, ?, ?)")
        .bind(name)
        .bind(game_id)
        .bind(romfile_id)
        .execute(pool)
        .await
        .unwrap()
        .last_insert_rowid()
}

#[tokio::test]
async fn test() {
    // given
    let db = TestDatabase::new();
    let options = SqliteConnectOptions::new()
        .filename(db.path())
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    MIGRATOR.run_to(20261128000001, &pool).await.unwrap();

    for (id, name) in [(1_i64, "system 1"), (2, "system 2")] {
        sqlx::query("INSERT INTO systems (id, name, description, version) VALUES (?, ?, ?, '1')")
            .bind(id)
            .bind(name)
            .bind(name)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO games (id, name, description, regions, system_id) VALUES (?, ?, ?, 'EU', ?)",
        )
        .bind(id)
        .bind(format!("game {id}"))
        .bind(format!("game {id}"))
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    }

    let a = insert_romfile(&pool, "a.rom", None).await;
    let b = insert_romfile(&pool, "b.m3u", None).await;
    let c = insert_romfile(&pool, "c.patch", None).await;
    let d = insert_romfile(&pool, "d.rom", Some(a)).await;
    let e = insert_romfile(&pool, "e.rom", None).await;
    let f = insert_romfile(&pool, "f.rom", None).await;

    let rom_a = insert_rom(&pool, "a", 1, a).await;
    sqlx::query("UPDATE games SET playlist_id = ? WHERE id = 2")
        .bind(b)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO patches (name, \"index\", rom_id, romfile_id) VALUES ('p', 0, ?, ?)")
        .bind(rom_a)
        .bind(c)
        .execute(&pool)
        .await
        .unwrap();
    insert_rom(&pool, "e1", 1, e).await;
    insert_rom(&pool, "e2", 2, e).await;

    // when
    MIGRATOR.run(&pool).await.unwrap();

    // then
    let rows: Vec<(i64, String, Option<i64>)> =
        sqlx::query_as("SELECT id, path, system_id FROM romfiles ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        rows,
        vec![
            (a, "a.rom".to_string(), Some(1)),
            (b, "b.m3u".to_string(), Some(2)),
            (c, "c.patch".to_string(), Some(1)),
            (d, "d.rom".to_string(), Some(1)),
            (e, "e.rom".to_string(), Some(1)),
            (f, "f.rom".to_string(), None),
        ]
    );
}
