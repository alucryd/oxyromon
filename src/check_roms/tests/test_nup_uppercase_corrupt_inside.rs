use super::check_nup;
use ::test_support::nup;

#[tokio::test]
async fn test() {
    // an uppercase extension: the DAT made from the corrupt file matches it, its files don't match
    // their SHA-256
    let mut bytes = nup::game(false);
    let at = bytes.windows(3).position(|w| w == b"dlc").unwrap();
    bytes[at] = b'X';
    assert!(!check_nup("GAME.NUP", bytes).await);
}
