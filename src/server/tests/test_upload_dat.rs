use super::*;
use crate::test_support::TestEnv;
use async_graphql::Result;
use serde_json::{Value, json};
use tokio::fs;
use tokio::select;
use tokio::time::{Duration, sleep};

#[tokio::test]
async fn test_upload_dat() -> Result<()> {
    // given
    let env = TestEnv::new().await;
    let dat = fs::read(env.fixture_source("Test System (20200721).dat"))
        .await
        .unwrap();

    // when
    let matches = subcommand().get_matches_from(["server", "--port", "8001"]);
    let pool = env.pool.clone();
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let client = async move {
        sleep(Duration::from_millis(100)).await;

        let client = reqwest::Client::new();

        let (body, content_type) = multipart(&[("file", Some("Test System (20200721).dat"), &dat)]);

        let resp = client
            .post("http://127.0.0.1:8001/dats")
            .header("Content-Type", content_type)
            .body(body)
            .send()
            .await
            .unwrap();

        // then
        assert_eq!(resp.status().as_u16(), 202);

        // poll for the background import within a deadline: under the
        // load of the whole suite, a fixed sleep can lose the race.
        let mut v: Value = Value::Null;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while tokio::time::Instant::now() < deadline {
            if let Ok(response) = client
                .post("http://127.0.0.1:8001/graphql")
                .body(r#"{"query":"{ systems { name }, systemCount }"}"#)
                .header("Content-Type", "application/json")
                .send()
                .await
            {
                v = serde_json::from_str(&response.text().await.unwrap()).unwrap();
                if v["data"]["systemCount"] == json!(1)
                    && v["data"]["systems"][0]["name"] == json!("Test System")
                {
                    break;
                }
            }
            sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(v["data"]["systemCount"], json!(1));
        assert_eq!(v["data"]["systems"][0]["name"], json!("Test System"));
    };

    select! {
        _ = server => {}
        _ = client => {}
    }

    Ok(())
}

#[tokio::test]
async fn test_upload_dat_zip() -> Result<()> {
    // given
    let env = TestEnv::new().await;
    let zip = fs::read(env.fixture_source("Test System (20200721).zip"))
        .await
        .unwrap();

    // when
    let matches = subcommand().get_matches_from(["server", "--port", "8002"]);
    let pool = env.pool.clone();
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let client = async move {
        sleep(Duration::from_millis(100)).await;

        let client = reqwest::Client::new();

        let (body, content_type) = multipart(&[("file", Some("Test System (20200721).zip"), &zip)]);

        let resp = client
            .post("http://127.0.0.1:8002/dats")
            .header("Content-Type", content_type)
            .body(body)
            .send()
            .await
            .unwrap();

        // then
        assert_eq!(resp.status().as_u16(), 202);

        // poll for the background import within a deadline: under the
        // load of the whole suite, a fixed sleep can lose the race.
        let mut v: Value = Value::Null;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while tokio::time::Instant::now() < deadline {
            if let Ok(response) = client
                .post("http://127.0.0.1:8002/graphql")
                .body(r#"{"query":"{ systems { name }, systemCount }"}"#)
                .header("Content-Type", "application/json")
                .send()
                .await
            {
                v = serde_json::from_str(&response.text().await.unwrap()).unwrap();
                if v["data"]["systemCount"] == json!(1)
                    && v["data"]["systems"][0]["name"] == json!("Test System")
                {
                    break;
                }
            }
            sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(v["data"]["systemCount"], json!(1));
        assert_eq!(v["data"]["systems"][0]["name"], json!("Test System"));
    };

    select! {
        _ = server => {}
        _ = client => {}
    }

    Ok(())
}

#[tokio::test]
async fn test_upload_dat_already_imported() -> Result<()> {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let dat = fs::read(env.fixture_source("Test System (20200721).dat"))
        .await
        .unwrap();

    let game_count_before = find_games_by_system_id(&mut env.connection, 1).await.len();

    // when
    let matches = subcommand().get_matches_from(["server", "--port", "8003"]);
    let pool = env.pool.clone();
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let client = async move {
        sleep(Duration::from_millis(100)).await;

        let client = reqwest::Client::new();

        let (body, content_type) = multipart(&[("file", Some("Test System (20200721).dat"), &dat)]);

        let resp = client
            .post("http://127.0.0.1:8003/dats")
            .header("Content-Type", content_type)
            .body(body)
            .send()
            .await
            .unwrap();

        // then
        assert_eq!(resp.status().as_u16(), 202);

        // allow time for the background task to settle
        sleep(Duration::from_millis(500)).await;

        let string = client
            .post("http://127.0.0.1:8003/graphql")
            .body(r#"{"query":"{ systems { name }, systemCount, gameCount }"}"#)
            .header("Content-Type", "application/json")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();

        let v: Value = serde_json::from_str(&string).unwrap();
        // system still present, no duplicates
        assert_eq!(v["data"]["systemCount"], json!(1));
        assert_eq!(v["data"]["gameCount"], json!(game_count_before));
    };

    select! {
        _ = server => {}
        _ = client => {}
    }

    Ok(())
}
