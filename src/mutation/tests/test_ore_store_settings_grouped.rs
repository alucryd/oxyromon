use super::*;
use crate::config::get_integer;
use crate::query::QueryRoot;
use crate::test_support::TestEnv;
use async_graphql::{EmptySubscription, Schema};

/// A grouped subsystem's store settings are written to, and shown from, its
/// base system, whose store it shares.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    env.import_dats(&[
        "Test System (20200721).dat",
        "Test System (20261025) (CDN).dat",
    ])
    .await;
    let systems = find_systems(&mut env.connection).await;
    let base = systems.iter().find(|s| s.name == "Test System").unwrap();
    let cdn = systems
        .iter()
        .find(|s| s.name == "Test System (CDN)")
        .unwrap();
    let schema = Schema::build(QueryRoot, Mutation, EmptySubscription)
        .data(env.pool.clone())
        .finish();

    let response = schema
        .execute(format!(
            "mutation {{ setOreStoreParity(value: 4, systemId: {}) }}",
            cdn.id
        ))
        .await;
    assert!(response.errors.is_empty());
    assert_eq!(
        get_integer(&mut env.connection, "ORE_STORE_PARITY", Some(base.id)).await,
        Some(4)
    );

    let response = schema
        .execute(format!(
            "{{ systemSettings(systemId: {}) {{ key value }} }}",
            cdn.id
        ))
        .await;
    let settings = response.data.into_json().unwrap();
    let parity = settings["systemSettings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "ORE_STORE_PARITY")
        .unwrap();
    assert_eq!(parity["value"], "4");
}
