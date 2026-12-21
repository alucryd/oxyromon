use super::*;
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    for args in [
        &["import-roms", "-u", "skip", "-s", "Dreamcast Two"][..],
        &["import-roms", "-u", "first"],
    ] {
        // given a GDI game two systems list, in the library of the first
        let (mut env, folder) = gdi_game_of_two_systems().await;
        let before = romfiles_on_disk(&mut env).await;
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when its folder there is imported for the second
        let library = folder.parent().unwrap().to_str().unwrap();
        env.run(&[args, &[library]].concat()).await.unwrap();

        // then its files stay the first's
        assert_eq!(romfiles_on_disk(&mut env).await, before);
        let output = term.contents();
        assert!(output.contains("Already in database"), "{output}");
        env.run(&["check-roms", "-a"]).await.unwrap();
        assert_eq!(romfiles_on_disk(&mut env).await, before);
    }
}
