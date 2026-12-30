//! The sort review of the web UI, with the query texts the web sends, which
//! `frontend/src/api.rs` keeps the same.

use super::*;
use crate::test_support::TestEnv;
use serde_json::json;

const PLAN: &str = "query SortPlan($systemId: Int) { sortPlan(systemId: $systemId) { \
    fingerprint systems { name unchanged moves { release from to destination copy restored why } } } }";
const SORT: &str = "mutation SortRoms($systemId: Int, $reviewed: String!) { \
    sortRoms(systemId: $systemId, reviewed: $reviewed) }";

#[tokio::test]
async fn test() {
    // given a game a changed preference sends to 1G1R
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).gb").await;
    env.import_roms(&[&romfile_path]).await;
    let system = env.system().await;
    crate::config::add_to_list(
        &mut env.connection,
        &env.progress_bar,
        "REGIONS_ONE",
        "US",
        None,
    )
    .await
    .unwrap();
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(
        env.pool.clone(),
        sse_tx,
        StoreIndexLoader::new(env.pool.clone()),
    );
    let request = |query: &str, variables: serde_json::Value| {
        async_graphql::Request::new(query).variables(async_graphql::Variables::from_json(variables))
    };

    // when the web asks for the plan
    let response = schema
        .execute(request(PLAN, json!({ "systemId": system.id })))
        .await;

    // then it reads as the web deserializes it
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let plan = &response.data.into_json().unwrap()["sortPlan"];
    let file = &plan["systems"][0]["moves"][0];
    assert_eq!(file["destination"], "ONE_REGION", "{plan}");
    assert_eq!(file["restored"], false);

    // and its fingerprint is what the sort takes
    let variables = json!({ "systemId": system.id, "reviewed": plan["fingerprint"] });
    let response = schema.execute(request(SORT, variables)).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
}
