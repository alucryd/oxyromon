use super::*;
use crate::config::TestDatabase;
use sqlx::sqlite::SqliteConnectOptions;

#[tokio::test]
async fn test() {
    // given language settings stored before ELECTION_ORDER replaced
    // LANGUAGE_FIRST and the renames to the REGIONS_ALL / REGIONS_ONE pair
    let db = TestDatabase::new();
    let options = SqliteConnectOptions::new()
        .filename(db.path())
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    MIGRATOR.run_to(20261206000002, &pool).await.unwrap();
    sqlx::query("INSERT INTO systems (id, name, description, version) VALUES (1, 'a', 'a', '1'), (2, 'b', 'b', '1')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE settings SET value = 'En|Fr' WHERE key = 'LANGUAGES'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE settings SET value = 'Fr|En' WHERE key = 'PREFERRED_LANGUAGES'")
        .execute(&pool)
        .await
        .unwrap();
    // language-first globally, on one system and off on another
    sqlx::query("UPDATE settings SET value = 'true' WHERE key = 'LANGUAGE_FIRST'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO settings (\"key\", value, system_id) VALUES ('LANGUAGE_FIRST', 'true', 1), ('LANGUAGE_FIRST', 'false', 2)",
    )
    .execute(&pool)
    .await
    .unwrap();

    // when
    MIGRATOR.run(&pool).await.unwrap();

    // then the filters and the order carry their values, LANGUAGE_FIRST
    // became ELECTION_ORDER at its own scope, and no old key is left
    let rows: Vec<(String, Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT key, value, system_id FROM settings WHERE key IN ('ELECTION_ORDER', 'LANGUAGES_ALL', 'LANGUAGES_ONE', 'LANGUAGE_FIRST', 'LANGUAGES', 'PREFERRED_LANGUAGES') ORDER BY key, system_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            (
                "ELECTION_ORDER".to_string(),
                Some("language|region".to_string()),
                None
            ),
            (
                "ELECTION_ORDER".to_string(),
                Some("language|region".to_string()),
                Some(1),
            ),
            (
                "ELECTION_ORDER".to_string(),
                Some("region".to_string()),
                Some(2),
            ),
            ("LANGUAGES_ALL".to_string(), Some("En|Fr".to_string()), None),
            ("LANGUAGES_ONE".to_string(), Some("Fr|En".to_string()), None),
        ]
    );
}
