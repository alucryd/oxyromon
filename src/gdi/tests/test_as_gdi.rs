use super::*;
use crate::common::FromPath;

#[test]
fn as_gdi_accepts_bin_raw_iso_case_insensitive() {
    let gdi = CommonRomfile::from_path(&"disc.gdi").unwrap();
    let tracks = vec![
        CommonRomfile::from_path(&"track01.bin").unwrap(),
        CommonRomfile::from_path(&"track02.raw").unwrap(),
        CommonRomfile::from_path(&"track03.iso").unwrap(),
    ];
    let parsed = gdi.as_gdi(tracks).unwrap();
    assert_eq!(parsed.track_romfiles.len(), 3);

    let gdi_upper = CommonRomfile::from_path(&"DISC.GDI").unwrap();
    let tracks_upper = vec![
        CommonRomfile::from_path(&"TRACK01.BIN").unwrap(),
        CommonRomfile::from_path(&"TRACK02.RAW").unwrap(),
        CommonRomfile::from_path(&"TRACK03.ISO").unwrap(),
    ];
    let parsed_upper = gdi_upper.as_gdi(tracks_upper).unwrap();
    assert_eq!(parsed_upper.track_romfiles.len(), 3);
}

#[test]
fn as_gdi_rejects_invalid_extensions_without_panicking() {
    let bad_gdi = CommonRomfile::from_path(&"disc.cue").unwrap();
    assert!(bad_gdi.as_gdi(vec![]).is_err());

    let no_ext_gdi = CommonRomfile::from_path(&"disc").unwrap();
    assert!(no_ext_gdi.as_gdi(vec![]).is_err());

    let gdi_txt = CommonRomfile::from_path(&"disc.gdi").unwrap();
    assert!(
        gdi_txt
            .as_gdi(vec![CommonRomfile::from_path(&"track01.txt").unwrap()])
            .is_err()
    );

    let gdi_no_ext = CommonRomfile::from_path(&"disc.gdi").unwrap();
    assert!(
        gdi_no_ext
            .as_gdi(vec![CommonRomfile::from_path(&"track01").unwrap()])
            .is_err()
    );
}
