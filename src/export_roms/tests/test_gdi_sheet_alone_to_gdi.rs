use super::*;
use crate::test_support::dir_entry_names;

/// `create-dats` lists every file as a game: a sheet by itself is copied as it is, and
/// no track is.
#[tokio::test]
async fn test() {
    // given
    let mut env = crate::test_support::TestEnv::new().await;
    let sheet: &[u8] = b"1\n1 0 4 2352 track01.bin 0\n";
    let track: &[u8] = &[1; 2352];
    env.import_games_dat(
        "Sega - Dreamcast",
        "1",
        &[
            ("disc", &[("disc.gdi", sheet)]),
            ("track01", &[("track01.bin", track)]),
        ],
    )
    .await;
    let source = new_destination(&env, "source");
    std::fs::write(source.join("disc.gdi"), sheet).unwrap();
    std::fs::write(source.join("track01.bin"), track).unwrap();
    env.import_roms(&[&source]).await;
    assert_eq!(env.romfiles().await.len(), 2);
    let destination = new_destination(&env, "export");

    // when
    export_gdi_games(&mut env, &["GDI"], &destination).await;

    // then
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from(["disc.gdi".to_owned()])
    );
    assert_eq!(std::fs::read(destination.join("disc.gdi")).unwrap(), sheet);
}
