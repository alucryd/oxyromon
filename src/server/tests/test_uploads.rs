use super::*;
use crate::database::find_roms;
use crate::test_support::TestEnv;
use async_graphql::Result;
use tokio::select;
use tokio::time::{Duration, sleep};

#[tokio::test]
async fn test() -> Result<()> {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let rom_id = find_roms(&mut env.connection).await.first().unwrap().id;

    let rom_bytes = std::fs::read(env.fixture_source("Test Game (USA, Europe).rom")).unwrap();
    let patch_bytes = std::fs::read(env.fixture_source("Test Game (USA, Europe).bps")).unwrap();

    // when
    let matches = subcommand().get_matches_from(["server", "--port", "8012"]);
    let pool = env.pool.clone();
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let client = async move {
        sleep(Duration::from_millis(100)).await;
        let client = reqwest::Client::new();

        // upload_rom: no file and no url -> 400
        let (body, ct) = multipart(&[("junk", None, b"x")]);
        assert_eq!(post(&client, 8012, "/roms", body, ct).await, 400);

        // upload_rom: a file -> 202 (queued)
        let (body, ct) = multipart(&[("file", Some("Test Game (USA, Europe).rom"), &rom_bytes)]);
        assert_eq!(post(&client, 8012, "/roms", body, ct).await, 202);

        // upload_patch: file but no rom -> 400
        let (body, ct) = multipart(&[("file", Some("p.bps"), &patch_bytes)]);
        assert_eq!(post(&client, 8012, "/patches", body, ct).await, 400);

        // upload_patch: unknown rom -> 400
        let (body, ct) = multipart(&[
            ("file", Some("p.bps"), &patch_bytes),
            ("rom", None, b"999999"),
        ]);
        assert_eq!(post(&client, 8012, "/patches", body, ct).await, 400);

        // upload_patch: valid rom -> 202
        let (body, ct) = multipart(&[
            ("file", Some("p.bps"), &patch_bytes),
            ("rom", None, rom_id.to_string().as_bytes()),
        ]);
        assert_eq!(post(&client, 8012, "/patches", body, ct).await, 202);

        // upload_ird: no file -> 400
        let (body, ct) = multipart(&[("system", None, b"1")]);
        assert_eq!(post(&client, 8012, "/irds", body, ct).await, 400);

        // upload_ird: file but no system -> 400
        let (body, ct) = multipart(&[("file", Some("x.ird"), b"not an ird")]);
        assert_eq!(post(&client, 8012, "/irds", body, ct).await, 400);

        // upload_dat: a name climbing out of its temp directory stays in it
        let escaped = format!("oxyromon-escaped-{}.dat", std::process::id());
        // listening before the upload, whose write runs after it is accepted
        let mut events = client
            .get("http://127.0.0.1:8012/events")
            .send()
            .await
            .unwrap();
        let (body, ct) = multipart(&[("file", Some(&format!("../{escaped}")), b"not a dat")]);
        assert_eq!(post(&client, 8012, "/dats", body, ct).await, 202);
        let mut seen = String::new();
        tokio::time::timeout(Duration::from_secs(30), async {
            while !seen.contains("event: import_dat_complete")
                && !seen.contains("event: import_dat_error")
            {
                let chunk = events.chunk().await.unwrap().expect("events ended");
                seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        })
        .await
        .expect("the DAT upload never finished");
        assert!(!std::env::temp_dir().join(&escaped).exists());
    };

    select! {
        _ = server => {}
        _ = client => {}
    }

    Ok(())
}
