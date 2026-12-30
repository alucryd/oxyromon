//! Where a ROM's file is on the server, through the query text the web sends:
//! under the global ROM directory, and under a system's own.

use super::*;
use crate::test_support::TestEnv;
use std::path::PathBuf;

/// Verbatim from `frontend/src/api.rs::fetch_roms`.
const QUERY: &str = "{ roms(gameId: 1) { id name size crc md5 sha1 romfile { id path serverPath size } ignored(systemId: 1) } }";

async fn server_path(env: &TestEnv) -> String {
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(
        env.pool.clone(),
        sse_tx,
        StoreIndexLoader::new(env.pool.clone()),
    );
    let response = schema.execute(QUERY).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    let path = &data["roms"][0]["romfile"]["serverPath"];
    path.as_str().unwrap().to_owned()
}

#[tokio::test]
async fn test_global_directory() {
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let source = env.fixture("Test Game (USA, Europe).gb").await;
    env.import_roms(&[&source]).await;

    let path = PathBuf::from(server_path(&env).await);

    assert!(path.starts_with(&env.rom_directory), "{path:?}");
    assert!(path.is_file());
}

#[tokio::test]
async fn test_directory_of_the_system() {
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let system = env.system().await;
    let own = env.sibling_directory("own");
    env.set_system_rom_directory(&system, &own).await;
    let source = env.fixture("Test Game (USA, Europe).gb").await;
    env.import_roms(&[&source]).await;

    let path = PathBuf::from(server_path(&env).await);

    assert!(path.starts_with(&own), "{path:?}");
    assert!(path.is_file());
}
