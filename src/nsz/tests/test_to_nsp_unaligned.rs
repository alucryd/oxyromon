// An NSP whose header nxdumptool would have padded otherwise comes back from
// NSZ as it went in, so its hashes hold.

use super::*;
use crate::test_support::TestEnv;
use nsz_rs::format::nacp::Language;
use nsz_rs::pipeline::{Compression, compress_nsp};
use test_support::switch::{self, APPLICATION, nsp};

#[tokio::test]
async fn test() {
    // given an NSP whose header ends on 0x10, not 0x20, compressed
    let env = TestEnv::new().await;
    let nsp_bytes = nsp(&switch::Title {
        title_id: 0x0100_0000_0001_0000,
        application_id: 0x0100_0000_0001_0000,
        version: 0,
        title_type: APPLICATION,
        nacp: Some((&[(Language::AmericanEnglish, "Test Game")], "1.0.0")),
        languages: &[],
        rated: &[],
    });
    let first_offset = 0x10
        + u32::from_le_bytes(nsp_bytes[4..8].try_into().unwrap()) as usize * 0x18
        + u32::from_le_bytes(nsp_bytes[8..12].try_into().unwrap()) as usize;
    assert_eq!(first_offset % 0x20, 0x10);
    let nsp_path = env.tmp_directory.join("Test Game.nsp");
    std::fs::write(&nsp_path, &nsp_bytes).unwrap();
    let nsz_directory = env.tmp_directory.join("nsz");
    std::fs::create_dir(&nsz_directory).unwrap();
    let nsz_path = nsz_directory.join("Test Game.nsz");
    let compression = Compression {
        level: 3,
        ldm: false,
        block_size_exponent: None,
    };
    compress_nsp(
        &nsp_path,
        &nsz_path,
        || Ok(switch::keys()),
        &compression,
        false,
        &mut |_| {},
    )
    .unwrap();

    // when
    let nsp = CommonRomfile::from_path(&nsz_path)
        .unwrap()
        .as_nsz()
        .unwrap()
        .to_nsp(&env.progress_bar, &nsz_directory)
        .await
        .unwrap();

    // then it is the NSP that went in
    assert!(std::fs::read(&nsp.romfile.path).unwrap() == nsp_bytes);
}
