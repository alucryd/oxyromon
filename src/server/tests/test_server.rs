use super::*;
use crate::test_support::TestEnv;
use crate::util::get_one_region_directory;
use async_graphql::Result;
use serde_json::{Value, json};
use std::path::Path;
use tokio::select;
use tokio::time::{Duration, sleep};

#[tokio::test]
async fn test() -> Result<()> {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;

    let mut romfile_paths = vec![];
    for romfile_name in ["Test Game (USA, Europe).rom", "Test Game (Japan).rom"] {
        romfile_paths.push(env.fixture(romfile_name).await);
    }
    let romfile_refs: Vec<&Path> = romfile_paths.iter().map(|p| p.as_path()).collect();
    env.import_roms(&romfile_refs).await;

    env.run(&["sort-roms", "-a", "-y", "-o", "US", "-r", "JP"])
        .await
        .unwrap();

    let system = env.system().await;

    // when
    let matches = subcommand().get_matches_from(["server"]);
    let pool = env.pool.clone();
    let rom_directory = env.rom_directory.clone();
    let mut connection = env.connection;
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let client = async move {
        sleep(Duration::from_millis(1000)).await;

        let client = reqwest::Client::new();

        let string = client
            .post("http://127.0.0.1:8000/graphql")
            .body(r#"{"query":"{ systems { id, name, header { id, name } } }"}"#)
            .header("Content-Type", "application/json")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();

        let v: Value = serde_json::from_str(&string).unwrap();
        assert_eq!(
            v["data"]["systems"],
            json!(
                [
                    {
                        "id": 1,
                        "name": "Test System",
                        "header": null
                    }
                ]
            )
        );

        let string = client
            .post("http://127.0.0.1:8000/graphql")
            .body(r#"{"query":"{ games(systemId: 1) { id, name } }"}"#)
            .header("Content-Type", "application/json")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();

        let v: Value = serde_json::from_str(&string).unwrap();
        assert_eq!(
            v["data"]["games"],
            json!(
                [
                    {
                        "id": 5,
                        "name": "Test Game (Asia)"
                    },
                    {
                        "id": 4,
                        "name": "Test Game (Japan)"
                    },
                    {
                        "id": 1,
                        "name": "Test Game (USA, Europe)"
                    },
                    {
                        "id": 6,
                        "name": "Test Game (USA, Europe) (Beta)"
                    },
                    {
                        "id": 3,
                        "name": "Test Game (USA, Europe) (CUE BIN)"
                    },
                    {
                        "id": 2,
                        "name": "Test Game (USA, Europe) (ISO)"
                    }
                ]
            )
        );

        let string = client.post("http://127.0.0.1:8000/graphql")
            .body(r#"{"query":"{ roms(gameId: 1) { id, name, romfile { id, path, size }, game { id, name, system { id, name } } } }"}"#)
            .header("Content-Type", "application/json")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();

        let v: Value = serde_json::from_str(&string).unwrap();
        assert_eq!(
            v["data"]["roms"],
            json!(
                [
                    {
                        "id": 1,
                        "name": "Test Game (USA, Europe).rom",
                        "romfile": {
                            "id": 1,
                            "path": format!("{}/Test Game (USA, Europe).rom", get_one_region_directory(&mut connection, &system).await.unwrap().strip_prefix(&rom_directory).unwrap().as_os_str().to_str().unwrap()),
                            "size": 256
                        },
                        "game": {
                            "id": 1,
                            "name": "Test Game (USA, Europe)",
                            "system": {
                                "id": 1,
                                "name": "Test System"
                            }
                        },
                    }
                ]
            )
        );

        let string = client.post("http://127.0.0.1:8000/graphql")
            .body(r#"{"query":"{ totalOriginalSize(systemId: 1), oneRegionOriginalSize(systemId: 1), totalActualSize(systemId: 1), oneRegionActualSize(systemId: 1), storeDedupSaved(systemId: 1), storeParityCost(systemId: 1) }"}"#)
            .header("Content-Type", "application/json")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();

        let v: Value = serde_json::from_str(&string).unwrap();
        assert_eq!(
            v["data"],
            json!(
                {
                    "totalOriginalSize": 512,
                    "oneRegionOriginalSize": 256,
                    "totalActualSize": 512,
                    "oneRegionActualSize": 256,
                    // No store beneath this system: its two are absent
                    "storeDedupSaved": null,
                    "storeParityCost": null,
                }
            )
        );
    };

    select! {
        _ = server => {}
        _ = client => {}
    }

    Ok(())
}
