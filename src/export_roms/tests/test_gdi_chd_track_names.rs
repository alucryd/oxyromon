use super::*;
use crate::test_support::SyntheticGdiSpec;

/// The tracks get the names the DAT gives them, in whatever order these sort.
#[tokio::test]
async fn test() {
    // given
    let spec = SyntheticGdiSpec {
        track_names: Some(["last.bin", "first.raw", "middle.bin"]),
        ..Default::default()
    };
    let (mut env, set) = gdi_sets_with("CHD", spec).await;

    for format in ["GDI", "ORIGINAL"] {
        // when
        let destination = new_destination(&env, format);
        export_gdi_games(&mut env, &[format], &destination).await;

        // then
        assert_gdi_folder_without(&destination.join("Game A"), &set.games[0], &[]);
    }
}
