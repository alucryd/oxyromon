use super::patch_support::*;
use crate::alloy::tests::{alloy_env, recipe, sha1_hex, write_recipe};

#[tokio::test]
async fn test() {
    // given: a card whose ROM carries an alloy's recipe
    let (mut env, inputs, output) = alloy_env().await;
    let path = write_recipe(&env, &recipe(&inputs, &output));
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // when
    let destination = export(&mut env, &system.name, "ORIGINAL", "destination").await;

    // then: the recipe patches nothing, the card is exported as it is
    let base = std::fs::read(destination.join("Game (Europe).3ds")).unwrap();
    let rom = env
        .roms_with_romfiles(&system)
        .await
        .into_iter()
        .find(|rom| rom.name == "Game (Europe).3ds")
        .unwrap();
    assert_eq!(sha1_hex(&base), rom.sha1.unwrap());
}
