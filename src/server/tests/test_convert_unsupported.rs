use super::*;
use crate::test_support::TestEnv;

/// An arcade system takes ZIPs and loose files only: another format is refused
/// before a job starts, and is not offered.
#[tokio::test]
async fn test() {
    let (mut env, _) = TestEnv::with_staged_arcade_games(false).await;
    let id = env.system().await.id;
    let (sse_tx, mut events) = broadcast::channel::<SseMessage>(16);
    let schema = build_schema(
        env.pool.clone(),
        sse_tx,
        StoreIndexLoader::new(env.pool.clone()),
    );

    let mutation = format!("mutation {{ convertRoms(systemId: {id}, format: \"CHD\") }}");
    let response = schema.execute(mutation).await;

    assert_eq!(
        response.errors[0].message,
        "Arcade systems only convert to ORIGINAL or ZIP"
    );
    assert!(events.try_recv().is_err());
    let query = format!(
        "{{ conversionPlan(systemId: {id}) {{ directory incomplete largest \
         current {{ format games }} targets {{ format convertible already unsupported }} }} \
         exportFormats(systemId: {id}) \
         exportCommand(systemId: {id}, format: \"ZIP\", directory: \"/d\", shell: POWER_SHELL) }}"
    );
    let response = schema.execute(query).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    let targets = data["conversionPlan"]["targets"].as_array().unwrap();
    let formats: Vec<&Value> = targets.iter().map(|target| &target["format"]).collect();
    assert_eq!(formats, ["ORIGINAL", "ZIP"]);
    assert_eq!(data["exportFormats"], json!(["ORIGINAL", "ZIP"]));
}
