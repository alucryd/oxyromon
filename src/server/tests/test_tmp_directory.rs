use super::*;
use crate::config::{get_setting, set_directory};
use crate::database::find_roms;
use crate::test_support::TestEnv;
use async_graphql::Result;
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::select;
use tokio::time::{Duration, sleep};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

// Some temporary directory under `parent` holds `filename`: the upload landed
// in the configured TMP_DIRECTORY, wherever its random name took it.
async fn landed_under(parent: &Path, filename: &str) -> bool {
    let Ok(mut children) = tokio::fs::read_dir(parent).await else {
        return false;
    };
    while let Ok(Some(child)) = children.next_entry().await {
        if child.path().join(filename).is_file() {
            return true;
        }
    }
    false
}

// `parent` has a child at all: the directory a download was opened in, before
// a stalled response has written anything to it.
async fn has_child(parent: &Path) -> bool {
    match tokio::fs::read_dir(parent).await {
        Ok(mut children) => matches!(children.next_entry().await, Ok(Some(_))),
        Err(_) => false,
    }
}

/// What a stalled upload is waited for: anything at all under the
/// temporary directory — a download opened before its stalled response —
/// or a specific file — an upload being streamed into it.
enum Watch<'a> {
    Anything,
    File(&'a str),
}

async fn wait_for(what: &str, parent: &Path, watch: Watch<'_>) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while tokio::time::Instant::now() < deadline {
        let arrived = match &watch {
            Watch::Anything => has_child(parent).await,
            Watch::File(filename) => landed_under(parent, filename).await,
        };
        if arrived {
            return;
        }
        sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} never appeared under the configured TMP_DIRECTORY");
}

#[tokio::test]
async fn test_uploads_land_in_tmp_directory() -> Result<()> {
    // given
    let env = TestEnv::with_dat("Test System (20200721).dat").await;
    let rom_bytes = std::fs::read(env.fixture_source("Test Game (USA, Europe).rom")).unwrap();

    // The URL import stalls here: its download is held, open, while the test
    // watches the temporary directory the environment configured.
    let stalling = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/stalled.rom"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(rom_bytes.clone())
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&stalling)
        .await;

    let matches = subcommand().get_matches_from(["server", "--port", "8013"]);
    let pool = env.pool.clone();
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let tmp_directory = env.tmp_directory.clone();
    let filename = "Test Game (USA, Europe).rom";
    let client = async move {
        sleep(Duration::from_millis(100)).await;
        let client = reqwest::Client::new();
        let mut events = client
            .get("http://127.0.0.1:8013/events")
            .send()
            .await
            .unwrap();

        // when: a URL import, whose download the server holds for five seconds.
        let (body, ct) = multipart(&[(
            "url",
            None,
            format!("{}/stalled.rom", stalling.uri()).as_bytes(),
        )]);
        assert_eq!(post(&client, 8013, "/roms", body, ct).await, 202);

        // then: the download sits under TMP_DIRECTORY, not the system one.
        wait_for("the stalled download", &tmp_directory, Watch::Anything).await;

        // Let the import settle so the mock server has no pending response.
        let mut seen = String::new();
        tokio::time::timeout(Duration::from_secs(30), async {
            while !seen.contains("import_rom_complete") && !seen.contains("import_rom_error") {
                let chunk = events.chunk().await.unwrap().expect("events ended");
                seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        })
        .await
        .expect("the stalled URL import never settled");

        // when: an upload, with the request body held mid-flight so the
        // streaming temp directory can be observed while it is being written.
        let boundary = "oxyromon_tmp_directory_test";
        let disposition = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        );
        let trailer = format!("\r\n--{boundary}--\r\n");
        let head = format!(
            "POST /roms HTTP/1.1\r\nHost: 127.0.0.1:8013\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\n\r\n{disposition}",
            disposition.len() + rom_bytes.len() + trailer.len(),
        )
        .into_bytes();
        let (resumed_tx, resumed_rx) = tokio::sync::oneshot::channel::<()>();
        let uploading = tokio::spawn(async move {
            let mut stream = TcpStream::connect("127.0.0.1:8013").await.unwrap();
            stream.write_all(&head).await.unwrap();
            stream.write_all(&rom_bytes[..16]).await.unwrap();
            stream.flush().await.unwrap();
            // Hold the rest of the body until the test has looked.
            resumed_rx.await.ok();
            stream.write_all(&rom_bytes[16..]).await.unwrap();
            stream.write_all(trailer.as_bytes()).await.unwrap();
            stream.flush().await.unwrap();
            let mut response = [0u8; 12];
            stream.read_exact(&mut response).await.unwrap();
            response.starts_with(b"HTTP/1.1 202")
        });

        // then: the upload sits under TMP_DIRECTORY while it streams.
        wait_for(filename, &tmp_directory, Watch::File(filename)).await;
        resumed_tx.send(()).unwrap();
        assert!(
            uploading.await.unwrap(),
            "the resumed upload was not accepted"
        );
    };

    select! {
        _ = server => {}
        _ = client => {}
    }

    Ok(())
}

#[tokio::test]
async fn test_uploads_fail_when_tmp_directory_is_not_a_directory() -> Result<()> {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let rom_id = find_roms(&mut env.connection).await.first().unwrap().id;

    // A plain file where TMP_DIRECTORY points: an existing path that can
    // never hold a temporary directory. Uploads used to ignore the setting
    // and land in the system directory regardless; now they fail with it.
    let blocker = env.rom_directory.join("not-a-directory");
    tokio::fs::write(&blocker, b"").await.unwrap();
    set_directory(&mut env.connection, "TMP_DIRECTORY", &blocker, None).await;

    let rom_bytes = std::fs::read(env.fixture_source("Test Game (USA, Europe).rom")).unwrap();
    let patch_bytes = std::fs::read(env.fixture_source("Test Game (USA, Europe).bps")).unwrap();

    let matches = subcommand().get_matches_from(["server", "--port", "8014"]);
    let pool = env.pool.clone();
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let client = async move {
        sleep(Duration::from_millis(100)).await;
        let client = reqwest::Client::new();

        // The streamed uploads are refused outright rather than queued.
        let (body, ct) = multipart(&[("file", Some("Test Game (USA, Europe).rom"), &rom_bytes)]);
        assert_eq!(post(&client, 8014, "/roms", body, ct).await, 400);

        let (body, ct) = multipart(&[
            ("file", Some("p.bps"), &patch_bytes),
            ("rom", None, rom_id.to_string().as_bytes()),
        ]);
        assert_eq!(post(&client, 8014, "/patches", body, ct).await, 400);

        let (body, ct) = multipart(&[
            ("file", Some("x.ird"), b"not an ird"),
            ("system", None, b"1"),
        ]);
        assert_eq!(post(&client, 8014, "/irds", body, ct).await, 400);

        let mut events = client
            .get("http://127.0.0.1:8014/events")
            .send()
            .await
            .unwrap();

        // The URL import is accepted, then fails creating its download. The
        // address is never contacted: the temp directory fails first.
        let (body, ct) = multipart(&[("url", None, b"http://127.0.0.1:1/stalled.rom")]);
        assert_eq!(post(&client, 8014, "/roms", body, ct).await, 202);

        // So is the DAT upload.
        let (body, ct) = multipart(&[("file", Some("x.dat"), b"not a dat")]);
        assert_eq!(post(&client, 8014, "/dats", body, ct).await, 202);

        let mut seen = String::new();
        tokio::time::timeout(Duration::from_secs(30), async {
            while !seen.contains("import_rom_error") || !seen.contains("import_dat_error") {
                let chunk = events.chunk().await.unwrap().expect("events ended");
                seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        })
        .await
        .expect("neither queued import ever failed");
        assert!(
            seen.contains("Failed to create temp directory"),
            "the imports failed, but not over the temp directory: {seen}"
        );
    };

    select! {
        _ = server => {}
        _ = client => {}
    }

    Ok(())
}

#[tokio::test]
async fn test_zipped_dat_extraction_honors_tmp_directory() -> Result<()> {
    // given
    let mut env = TestEnv::new().await;
    let zip = env.fixture("Test System (20200721).zip").await;

    // when: first with a working temporary directory, so what fails below is
    // the directory and not the archive.
    let results = process_dat_upload(
        &mut env.connection,
        &env.progress_bar,
        &zip,
        false,
        false,
        None,
    )
    .await;
    assert!(
        results.iter().all(|result| result.is_ok()),
        "the zipped DAT failed to import with a working TMP_DIRECTORY"
    );

    let blocker = env.rom_directory.join("not-a-directory");
    tokio::fs::write(&blocker, b"").await.unwrap();
    set_directory(&mut env.connection, "TMP_DIRECTORY", &blocker, None).await;

    // then: the extraction follows TMP_DIRECTORY and fails with it.
    let results = process_dat_upload(
        &mut env.connection,
        &env.progress_bar,
        &zip,
        false,
        false,
        None,
    )
    .await;
    assert_eq!(1, results.len());
    let error = format!(
        "{:#}",
        results[0]
            .as_ref()
            .err()
            .expect("the extraction should have failed")
    );
    assert!(
        error.contains("Failed to create temp directory"),
        "the extraction failed, but not over the temp directory: {error}"
    );
    Ok(())
}

#[tokio::test]
async fn test_uploads_fail_when_tmp_directory_is_gone() -> Result<()> {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;

    // TMP_DIRECTORY set to a directory that then disappears, as when its
    // drive is unmounted. The unusable path used to send the upload to the
    // system directory, RAM on many machines, and overwrite the setting
    // with it. Now the setting stays: the upload fails at the path the
    // user chose, and works again once the drive returns.
    let gone = env.rom_directory.join("unmounted");
    tokio::fs::create_dir(&gone).await.unwrap();
    set_directory(&mut env.connection, "TMP_DIRECTORY", &gone, None).await;
    tokio::fs::remove_dir(&gone).await.unwrap();

    let rom_bytes = std::fs::read(env.fixture_source("Test Game (USA, Europe).rom")).unwrap();

    let matches = subcommand().get_matches_from(["server", "--port", "8015"]);
    let pool = env.pool.clone();
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let client = async move {
        sleep(Duration::from_millis(100)).await;
        let client = reqwest::Client::new();

        let (body, ct) = multipart(&[("file", Some("Test Game (USA, Europe).rom"), &rom_bytes)]);
        assert_eq!(post(&client, 8015, "/roms", body, ct).await, 400);
    };

    select! {
        _ = server => {}
        _ = client => {}
    }

    // then: the failed lookup left the setting alone.
    let setting = get_setting(&mut env.connection, "TMP_DIRECTORY", None)
        .await
        .expect("TMP_DIRECTORY was no longer set");
    assert_eq!(setting.value.unwrap(), gone.display().to_string());

    Ok(())
}
