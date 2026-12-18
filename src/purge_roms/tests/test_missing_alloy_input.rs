use super::*;
use crate::alloy::tests::{alloy_env, recipe, write_recipe};
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given: an alloy built, then one of its inputs' files gone
    let (mut env, inputs, output) = alloy_env().await;
    let path = write_recipe(&env, &recipe(&inputs, &output));
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let japan = find_roms_with_romfile_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|rom| rom.name == "Game (Japan).3ds")
        .unwrap();
    let romfile = find_romfile_by_id(&mut env.connection, japan.romfile_id.unwrap()).await;
    std::fs::remove_file(env.rom_directory.join(&romfile.path)).unwrap();

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["purge-roms", "--missing"]).await.unwrap();

    // then
    assert!(term.contents().contains(
        "\"Game (Japan).3ds\" is an input of \"Game (Europe) (Undub)\", which can no longer be built"
    ));
}
