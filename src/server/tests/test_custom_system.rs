//! Which systems are custom, and marking one, through the query text the web
//! sends.

use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let system = env.system().await;
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(
        env.pool.clone(),
        sse_tx,
        StoreIndexLoader::new(env.pool.clone()),
    );
    // verbatim from `frontend/src/api.rs`: `fetch_systems`
    let query = "{ systems { id name description completion merging arcade custom gamesComplete gamesTotal } }";
    let set = |system_id: String| {
        format!(
            "mutation {{ setBool(key: \"CUSTOM_SYSTEM\", value: true, systemId: {system_id}) }}"
        )
    };

    for custom in [false, true] {
        let response = schema.execute(query).await;
        assert!(response.errors.is_empty(), "{:?}", response.errors);
        let data = response.data.into_json().unwrap();
        assert_eq!(data["systems"][0]["custom"], custom);
        let response = schema.execute(set(system.id.to_string())).await;
        assert!(response.errors.is_empty(), "{:?}", response.errors);
    }

    // never all systems at once
    let response = schema.execute(set("null".to_owned())).await;
    assert_eq!(response.errors.len(), 1);
}
