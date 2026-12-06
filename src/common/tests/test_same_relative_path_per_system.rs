use super::*;
use crate::config::TestDatabase;
use crate::model::SystemXml;
use crate::test_support::TestEnv;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use std::path::Path;
use std::str::FromStr;
use tempfile::TempDir;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let sys_a = create_system_from_xml(
        &mut env.connection,
        &SystemXml {
            name: "Arcade A".to_string(),
            description: "Arcade A".to_string(),
            version: "1".to_string(),
            date: None,
            author: None,
            clrmamepros: vec![],
            url: None,
        },
        None,
        None,
        true,
    )
    .await;
    let sys_b = create_system_from_xml(
        &mut env.connection,
        &SystemXml {
            name: "Arcade B".to_string(),
            description: "Arcade B".to_string(),
            version: "1".to_string(),
            date: None,
            author: None,
            clrmamepros: vec![],
            url: None,
        },
        None,
        None,
        true,
    )
    .await;

    let scratch = TempDir::new().unwrap();
    let dir_a = scratch.path().join("roms_a");
    let dir_b = scratch.path().join("roms_b");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    set_directory(&mut env.connection, "ROM_DIRECTORY", &dir_a, Some(sys_a)).await;
    set_directory(&mut env.connection, "ROM_DIRECTORY", &dir_b, Some(sys_b)).await;

    let file_a = dir_a.join("neogeo.zip");
    let file_b = dir_b.join("neogeo.zip");
    std::fs::write(&file_a, b"aaaa").unwrap();
    std::fs::write(&file_b, b"bbbb").unwrap();

    let id_a = CommonRomfile::from_path(&file_a)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            Some(sys_a),
        )
        .await
        .unwrap();
    let id_b = CommonRomfile::from_path(&file_b)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            Some(sys_b),
        )
        .await
        .unwrap();

    assert_ne!(id_a, id_b);
    let found_a = find_romfile_by_file(&mut env.connection, Some(sys_a), &file_a)
        .await
        .unwrap()
        .unwrap();
    let found_b = find_romfile_by_file(&mut env.connection, Some(sys_b), &file_b)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found_a.id, id_a);
    assert_eq!(found_b.id, id_b);
    assert_eq!(found_a.path, "neogeo.zip");
    assert_eq!(found_b.path, "neogeo.zip");

    assert!(
        create_romfile(
            &mut env.connection,
            "neogeo.zip",
            4,
            RomfileType::Romfile,
            Some(sys_a)
        )
        .await
        .is_err()
    );
    create_romfile(
        &mut env.connection,
        "shared.bin",
        4,
        RomfileType::Romfile,
        None,
    )
    .await
    .unwrap();
    assert!(
        create_romfile(
            &mut env.connection,
            "shared.bin",
            4,
            RomfileType::Romfile,
            None
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn test_migration_preserves_foreign_keys() {
    let migrations_src = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let pre_migrations_dir = TempDir::new().unwrap();
    for entry in std::fs::read_dir(&migrations_src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name_str = name.to_str().unwrap();
        if name_str.ends_with(".sql") && name_str < "20261205000001" {
            std::fs::copy(entry.path(), pre_migrations_dir.path().join(name)).unwrap();
        }
    }

    let db = TestDatabase::new();
    let url = db.path().to_str().unwrap();
    let options = SqliteConnectOptions::from_str(url)
        .unwrap()
        .foreign_keys(true);
    let pre_pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();

    let pre_migrator = Migrator::new(pre_migrations_dir.path()).await.unwrap();
    pre_migrator.run(&pre_pool).await.unwrap();

    let mut conn = pre_pool.acquire().await.unwrap();
    let system_id: i64 = sqlx::query_scalar(
        "INSERT INTO systems (name, description, version, arcade) VALUES ('Test', 'Test', '1', 1) RETURNING id",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    let parent_rf_id: i64 = sqlx::query_scalar(
        "INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('parent.zip', 100, 0, ?) RETURNING id",
    )
    .bind(system_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    let child_rf_id: i64 = sqlx::query_scalar(
        "INSERT INTO romfiles (path, size, parent_id, romfile_type, system_id) VALUES ('child.zip', 22, ?, 3, ?) RETURNING id",
    )
    .bind(parent_rf_id)
    .bind(system_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    let playlist_rf_id: i64 = sqlx::query_scalar(
        "INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('game.m3u', 10, 1, ?) RETURNING id",
    )
    .bind(system_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    let patch_rf_id: i64 = sqlx::query_scalar(
        "INSERT INTO romfiles (path, size, romfile_type, system_id) VALUES ('fix.ips', 12, 0, ?) RETURNING id",
    )
    .bind(system_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    let game_id: i64 = sqlx::query_scalar(
        "INSERT INTO games (name, description, regions, system_id, playlist_id) VALUES ('game1', 'Game 1', '', ?, ?) RETURNING id",
    )
    .bind(system_id)
    .bind(playlist_rf_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    let rom_id: i64 = sqlx::query_scalar(
        "INSERT INTO roms (name, size, crc, md5, sha1, game_id, romfile_id) VALUES ('a.rom', 4, '00000000', '00000000000000000000000000000000', '0000000000000000000000000000000000000000', ?, ?) RETURNING id",
    )
    .bind(game_id)
    .bind(parent_rf_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    let patch_id: i64 = sqlx::query_scalar(
        "INSERT INTO patches (name, \"index\", rom_id, romfile_id) VALUES ('fix', 0, ?, ?) RETURNING id",
    )
    .bind(rom_id)
    .bind(patch_rf_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();

    drop(conn);
    pre_pool.close().await;

    let pool = establish_connection(url).await;
    let mut conn = pool.acquire().await.unwrap();

    let applied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM _sqlx_migrations WHERE version = 20261205000001 AND success = 1",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    assert_eq!(applied, 1, "Migration 20261205000001 must have run");

    let fk_enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(fk_enabled, 1);

    let fk_violations: Vec<(String, i64, String, i64)> = sqlx::query_as("PRAGMA foreign_key_check")
        .fetch_all(&mut *conn)
        .await
        .unwrap();
    assert!(fk_violations.is_empty(), "FK violations: {fk_violations:?}");

    let rom_rf: Option<i64> = sqlx::query_scalar("SELECT romfile_id FROM roms WHERE id = ?")
        .bind(rom_id)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(rom_rf, Some(parent_rf_id));

    let game_pl: Option<i64> = sqlx::query_scalar("SELECT playlist_id FROM games WHERE id = ?")
        .bind(game_id)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    assert_eq!(game_pl, Some(playlist_rf_id));

    let child_parent: Option<i64> =
        sqlx::query_scalar("SELECT parent_id FROM romfiles WHERE id = ?")
            .bind(child_rf_id)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(child_parent, Some(parent_rf_id));

    let patch_rf: Option<i64> = sqlx::query_scalar("SELECT romfile_id FROM patches WHERE id = ?")
        .bind(patch_id)
        .fetch_optional(&mut *conn)
        .await
        .unwrap();
    assert_eq!(patch_rf, Some(patch_rf_id));
}
