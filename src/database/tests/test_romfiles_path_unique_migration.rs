use super::*;
use crate::config::TestDatabase;
use sqlx::sqlite::SqliteConnectOptions;

#[tokio::test]
async fn test() {
    let db = TestDatabase::new();
    let options = SqliteConnectOptions::new()
        .filename(db.path())
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    MIGRATOR.run_to(20261207000002, &pool).await.unwrap();

    let system_id: i64 = sqlx::query_scalar(
        "INSERT INTO systems (name, description, version, arcade) VALUES ('Test', 'Test', '1', 1) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let other_system_id: i64 = sqlx::query_scalar(
        "INSERT INTO systems (name, description, version, arcade) VALUES ('Other', 'Other', '1', 1) RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    let parent_rf_id: i64 = sqlx::query_scalar(
        "INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('parent.zip', 100, 0, ?) RETURNING id",
    )
    .bind(system_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let child_rf_id: i64 = sqlx::query_scalar(
        "INSERT INTO romfiles (path, size, parent_id, romfile_type, system_id) VALUES ('child.zip', 22, ?, 3, ?) RETURNING id",
    )
    .bind(parent_rf_id)
    .bind(system_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let playlist_rf_id: i64 = sqlx::query_scalar(
        "INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('game.m3u', 10, 1, ?) RETURNING id",
    )
    .bind(system_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let patch_rf_id: i64 = sqlx::query_scalar(
        "INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('fix.ips', 12, 0, ?) RETURNING id",
    )
    .bind(system_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let game_id: i64 = sqlx::query_scalar(
        "INSERT INTO games (name, description, regions, system_id, playlist_id) VALUES ('game1', 'Game 1', '', ?, ?) RETURNING id",
    )
    .bind(system_id)
    .bind(playlist_rf_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let rom_id: i64 = sqlx::query_scalar(
        "INSERT INTO roms (name, size, crc, md5, sha1, game_id, romfile_id) VALUES ('a.rom', 4, '00000000', '00000000000000000000000000000000', '0000000000000000000000000000000000000000', ?, ?) RETURNING id",
    )
    .bind(game_id)
    .bind(parent_rf_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    let patch_id: i64 = sqlx::query_scalar(
        "INSERT INTO patches (name, \"index\", rom_id, romfile_id) VALUES ('fix', 0, ?, ?) RETURNING id",
    )
    .bind(rom_id)
    .bind(patch_rf_id)
    .fetch_one(&pool)
    .await
    .unwrap();

    MIGRATOR.run(&pool).await.unwrap();

    let fk_enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(fk_enabled, 1);

    let fk_violations: Vec<(String, i64, String, i64)> = sqlx::query_as("PRAGMA foreign_key_check")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(fk_violations.is_empty(), "FK violations: {fk_violations:?}");

    // Existing references survive the table rebuild intact.
    assert_eq!(
        sqlx::query_scalar::<_, Option<i64>>("SELECT romfile_id FROM roms WHERE id = ?")
            .bind(rom_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        Some(parent_rf_id)
    );
    assert_eq!(
        sqlx::query_scalar::<_, Option<i64>>("SELECT playlist_id FROM games WHERE id = ?")
            .bind(game_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        Some(playlist_rf_id)
    );
    assert_eq!(
        sqlx::query_scalar::<_, Option<i64>>("SELECT parent_id FROM romfiles WHERE id = ?")
            .bind(child_rf_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        Some(parent_rf_id)
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT romfile_id FROM patches WHERE id = ?")
            .bind(patch_id)
            .fetch_optional(&pool)
            .await
            .unwrap(),
        Some(patch_rf_id)
    );

    // Post-migration uniqueness: another system and a global row may share `parent.zip`,
    // while duplicates within the same system or within NULL are rejected.
    sqlx::query("INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('parent.zip', 50, 0, ?)")
        .bind(other_system_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('parent.zip', 50, 0, NULL)")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        sqlx::query("INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('parent.zip', 50, 0, ?)")
            .bind(system_id)
            .execute(&pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('parent.zip', 50, 0, NULL)")
            .execute(&pool)
            .await
            .is_err()
    );

    // ON DELETE SET NULL and ON DELETE CASCADE still fire on the rebuilt table.
    sqlx::query("DELETE FROM romfiles WHERE id = ?")
        .bind(parent_rf_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, Option<i64>>("SELECT parent_id FROM romfiles WHERE id = ?")
            .bind(child_rf_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        sqlx::query_scalar::<_, Option<i64>>("SELECT romfile_id FROM roms WHERE id = ?")
            .bind(rom_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        None
    );

    sqlx::query("DELETE FROM romfiles WHERE id = ?")
        .bind(playlist_rf_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, Option<i64>>("SELECT playlist_id FROM games WHERE id = ?")
            .bind(game_id)
            .fetch_one(&pool)
            .await
            .unwrap(),
        None
    );

    sqlx::query("DELETE FROM romfiles WHERE id = ?")
        .bind(patch_rf_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT romfile_id FROM patches WHERE id = ?")
            .bind(patch_id)
            .fetch_optional(&pool)
            .await
            .unwrap(),
        None
    );
}
