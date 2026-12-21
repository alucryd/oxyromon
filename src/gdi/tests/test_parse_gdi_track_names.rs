use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let gdi_path = env.tmp_directory.join("disc.gdi");
    std::fs::write(
        &gdi_path,
        "2\n1 0 4 2352 track01.bin 0\n2 450 0 2352 \"track 02.raw\" 0\n",
    )
    .unwrap();

    let tracks = parse_gdi_track_names(&gdi_path).unwrap();
    assert_eq!(tracks, vec!["track01.bin", "track 02.raw"]);

    // a sheet no CHD can be made of still names the files of its set
    std::fs::write(&gdi_path, "1\n1 0 4 2336 track01.bin 0\n").unwrap();
    assert_eq!(
        parse_gdi_track_names(&gdi_path).unwrap(),
        vec!["track01.bin"]
    );

    let missing = env.tmp_directory.join("missing.gdi");
    assert!(parse_gdi_track_names(&missing).is_err());
}
