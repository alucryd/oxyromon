use super::*;
use crate::config::{get_integer, get_string};
use crate::query::QueryRoot;
use crate::test_support::TestEnv;
use async_graphql::{EmptySubscription, Schema};

/// The ORE settings take what the parser accepts, and nothing else.
#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let schema = Schema::build(QueryRoot, Mutation, EmptySubscription)
        .data(env.pool.clone())
        .finish();

    let ok = |query: &str| {
        let schema = &schema;
        let query = query.to_owned();
        async move { schema.execute(query).await.errors.is_empty() }
    };
    assert!(ok("mutation { setOreStoreParity(value: 0) }").await);
    assert!(ok("mutation { setOreStoreParity(value: 16) }").await);
    assert!(ok("mutation { setOreStoreParity(value: 8) }").await);
    assert!(!ok("mutation { setOreStoreParity(value: 17) }").await);
    assert!(ok(r#"mutation { setOreStoreBatch(value: "game") }"#).await);
    assert!(!ok(r#"mutation { setOreStoreBatch(value: "segment") }"#).await);
    assert!(ok(r#"mutation { setOreProfile(value: "archive") }"#).await);
    assert!(!ok(r#"mutation { setOreProfile(value: "Archive") }"#).await);
    assert!(ok(r#"mutation { setOreCompressionAlgorithm(value: "lzma2") }"#).await);
    assert!(!ok(r#"mutation { setOreCompressionAlgorithm(value: "xz") }"#).await);

    let mut connection = env.pool.acquire().await.unwrap();
    assert_eq!(
        get_integer(&mut connection, "ORE_STORE_PARITY", None).await,
        Some(8)
    );
    assert_eq!(
        get_string(&mut connection, "ORE_STORE_BATCH", None).await,
        Some("game".to_string())
    );
    assert_eq!(
        get_string(&mut connection, "ORE_COMPRESSION_ALGORITHM", None).await,
        Some("lzma2".to_string())
    );
    assert_eq!(
        get_string(&mut connection, "ORE_PROFILE", None).await,
        Some("archive".to_string())
    );
}
