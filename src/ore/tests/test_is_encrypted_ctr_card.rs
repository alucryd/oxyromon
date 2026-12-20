use super::*;
use crate::test_support::TestEnv;
use test_support::{ctr, ctr_title};

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let card = ctr::card(&[(".code", vec![1; 0x900])], &[("a.bin", vec![3; 0x2345])]);
    let encrypted = ctr_title::encrypt_card(&card.img);
    // a card asks for the keys only when its partition is encrypted, and
    // what is no card never does
    for (name, bytes, expected) in [
        ("plain.3ds", &card.img[..], false),
        ("encrypted.3ds", &encrypted[..], true),
        ("short.3ds", &encrypted[..0x100], false),
    ] {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(is_encrypted_ctr_card(&path), expected, "{name}");
    }
}
