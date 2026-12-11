use super::strip_header_support::*;
use super::*;

#[test]
fn test() {
    let tmp_dir = Path::new("/tmp/ore-extract");
    let extracted = [
        CommonRomfile {
            path: tmp_dir.join("other-a.nes"),
            system_id: None,
        },
        CommonRomfile {
            path: tmp_dir.join("other-b.nes"),
            system_id: None,
        },
    ];
    let rom = make_rom(
        "Expected Name.nes",
        256,
        PAYLOAD_CRC,
        PAYLOAD_MD5,
        PAYLOAD_SHA1,
    );

    let err = resolve_ore_extracted_path(&extracted, tmp_dir, &rom, 2).unwrap_err();
    assert!(
        err.to_string().contains("Expected Name.nes"),
        "unexpected error: {}",
        err
    );
}
