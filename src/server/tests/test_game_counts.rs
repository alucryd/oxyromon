//! The games behind each library total, system by system, through the query
//! text the web sends: they add up to the library's own totals.

use super::*;
use crate::test_support::TestEnv;

/// Verbatim from `frontend/src/api.rs`: `fetch_game_counts`, and what the
/// Library card counts.
const QUERY: &str = "{ gameCounts { systemId complete incomplete wanted ignored } libraryStats { games gamesComplete gamesIncomplete gamesIgnored } }";

#[tokio::test]
async fn test() {
    // given a system with its one game, and one with a game of each state
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).gb").await;
    env.import_roms(&[&romfile_path]).await;
    let rom: &[(&str, &[u8])] = &[("rom.bin", b"rom")];
    let games = ["Complete", "Incomplete", "Wanted", "Ignored"].map(|name| (name, rom));
    env.import_games_dat("Other System", "20261229", &games)
        .await;
    for (name, completion, sorting) in [("Complete", 2, 1), ("Incomplete", 1, 0), ("Ignored", 2, 2)]
    {
        sqlx::query("UPDATE games SET completion = ?, sorting = ? WHERE name = ?")
            .bind(completion)
            .bind(sorting)
            .bind(name)
            .execute(&mut *env.connection)
            .await
            .unwrap();
    }

    // when the totals are asked, by system and as a whole
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(
        env.pool.clone(),
        sse_tx,
        StoreIndexLoader::new(env.pool.clone()),
    );
    let response = schema.execute(QUERY).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();

    // then each game is in one count of its own system
    let mut counts: Vec<[i64; 4]> = data["gameCounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|counts| {
            ["complete", "incomplete", "wanted", "ignored"]
                .map(|count| counts[count].as_i64().unwrap())
        })
        .collect();
    counts.sort();
    assert_eq!(counts, [[1, 0, 0, 0], [1, 1, 1, 1]]);

    // and the systems add up to the library
    let library = &data["libraryStats"];
    assert_eq!(library["gamesComplete"], 2);
    assert_eq!(library["gamesIncomplete"], 1);
    assert_eq!(library["gamesIgnored"], 1);
    assert_eq!(library["games"], 4);
}
