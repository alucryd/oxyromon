use super::strip_header_support::*;
use super::*;

#[test]
fn test() {
    let tmp_dir = Path::new("/tmp/ore-extract");
    let extracted_path = tmp_dir.join("extracted-under-different-name.nes");
    let extracted = [CommonRomfile {
        path: extracted_path.clone(),
        system_id: None,
    }];
    let rom = make_rom(
        "Expected Name.nes",
        256,
        PAYLOAD_CRC,
        PAYLOAD_MD5,
        PAYLOAD_SHA1,
    );

    let resolved = resolve_ore_extracted_path(&extracted, tmp_dir, &rom, 1).unwrap();
    assert_eq!(resolved, extracted_path);
}
