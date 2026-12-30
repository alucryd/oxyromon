//! The sort preferences of the web UI, with the query texts the web sends,
//! which `frontend/src/api.rs` keeps the same.

use super::*;
use crate::test_support::TestEnv;
use serde_json::json;

const PREVIEW: &str = "query SortPreview($systemId: Int, $gameId: Int, $proposed: SortRegions) { \
    sortPreview(systemId: $systemId, gameId: $gameId, proposed: $proposed) { \
    ungrouped example { system releases { id name owned destination why } } } }";
const SET: &str = "mutation SetSortRegions($regions: SortRegions!, $systemId: Int) { \
    setSortRegions(regions: $regions, systemId: $systemId) }";
const INHERIT: &str = "mutation InheritSetting($key: String!, $systemId: Int!) { \
    inheritSetting(key: $key, systemId: $systemId) }";

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let id = env.system().await.id;
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(
        env.pool.clone(),
        sse_tx,
        StoreIndexLoader::new(env.pool.clone()),
    );
    let execute = async |query: &str, variables: serde_json::Value| {
        let variables = async_graphql::Variables::from_json(variables);
        let request = async_graphql::Request::new(query).variables(variables);
        schema.execute(request).await
    };
    let regions = json!({ "one": ["US", "EU"], "all": ["ZZ"] });

    // when a goal is previewed, then applied to the system
    let variables = json!({ "systemId": id, "gameId": null, "proposed": regions });
    let response = execute(PREVIEW, variables).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let preview = &response.data.into_json().unwrap()["sortPreview"];
    assert_eq!(preview["example"]["releases"][0]["owned"], false);
    let response = execute(SET, json!({ "regions": regions, "systemId": id })).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);

    // then both lists are the system's, in order
    let connection = &mut env.connection;
    let one = crate::config::get_list(connection, "REGIONS_ONE", Some(id)).await;
    assert_eq!(one, ["US", "EU"]);
    let all = crate::config::get_list(connection, "REGIONS_ALL", Some(id)).await;
    assert_eq!(all, ["ZZ"]);

    // when one of the two is wrong, then neither changes
    let regions = json!({ "one": ["JP"], "all": ["nowhere"] });
    let response = execute(SET, json!({ "regions": regions, "systemId": id })).await;
    assert!(!response.errors.is_empty());
    let one = crate::config::get_list(connection, "REGIONS_ONE", Some(id)).await;
    assert_eq!(one, ["US", "EU"]);

    // when the system follows the global setting again
    let response = execute(INHERIT, json!({ "key": "REGIONS_ONE", "systemId": id })).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let one = crate::config::get_list(connection, "REGIONS_ONE", Some(id)).await;
    assert!(one.is_empty());
}
