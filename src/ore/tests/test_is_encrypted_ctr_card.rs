use super::*;
use crate::test_support::TestEnv;
use test_support::{ctr, ctr_title};

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let card = ctr::card(&[(".code", vec![1; 0x900])], &[("a.bin", vec![3; 0x2345])]);
    let encrypted = ctr_title::encrypt_card(&card.img);
    // A plaintext game can have an encrypted manual.
    let mut mixed = card.img.clone();
    let offset = (mixed.len() / ctr::UNIT) as u32;
    mixed[0x128..0x12c].copy_from_slice(&offset.to_le_bytes());
    mixed.copy_within(0x124..0x128, 0x12c);
    mixed.extend_from_slice(&encrypted[ctr::PARTITION..]);
    for (name, bytes, expected) in [
        ("plain.3ds", &card.img[..], false),
        ("encrypted.3ds", &encrypted[..], true),
        ("mixed.3ds", &mixed[..], true),
        ("short.3ds", &encrypted[..0x100], false),
    ] {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(is_encrypted_ctr_card(&path), expected, "{name}");
    }
}
