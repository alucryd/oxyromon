use super::*;

#[tokio::test]
async fn card_tree() {
    let mut env = TestEnv::new().await;
    let path = env.tmp_directory.join("card.3ds");
    let names = (0..12).map(|i| format!("item{i:02}")).collect::<Vec<_>>();
    let files = names
        .iter()
        .map(|name| (name.as_str(), vec![1; 42]))
        .collect::<Vec<_>>();
    let card = ::test_support::ctr::card(&[], &files);
    std::fs::write(&path, card.img).unwrap();
    let text = identify(&mut env, &path, false).await;
    assert!(
        text.contains("item00") && !text.contains("item11") && text.contains("more"),
        "{text}"
    );
    let text = identify(&mut env, &path, true).await;
    assert!(text.contains("item11"), "{text}");
}
