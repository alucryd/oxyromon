use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a folder with a sheet and a track
    let env = TestEnv::new().await;
    let folder = env.tmp_directory.join("dump");
    std::fs::create_dir(&folder).unwrap();
    for name in ["disc.gdi", "track01.bin"] {
        std::fs::write(folder.join(name), b"").unwrap();
    }
    assert_eq!(single_gdi_in_dir(&folder), Some(folder.join("disc.gdi")));

    // when a second sheet, a CHD or an archive sits beside them, then it is no GDI set's folder
    for name in ["other.gdi", "Game.chd", "Game.ZIP", "Game.7z"] {
        let path = folder.join(name);
        std::fs::write(&path, b"").unwrap();
        assert_eq!(single_gdi_in_dir(&folder), None, "{name}");
        std::fs::remove_file(&path).unwrap();
    }

    // nor when a folder does
    std::fs::create_dir(folder.join("Game")).unwrap();
    assert_eq!(single_gdi_in_dir(&folder), None);
}
