use super::check_nup;
use ::test_support::nup;

#[tokio::test]
async fn test() {
    assert!(check_nup("game.nup", nup::game(true)).await);
}
