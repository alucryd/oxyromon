use super::check_gamea_linked_to_gameb_chd;
use crate::model::Completion;

#[tokio::test]
async fn test() {
    // given, when, then: `gameb`, whose CHD it is, left out of the check as it
    // is incomplete
    check_gamea_linked_to_gameb_chd(
        &[("bonus", "0000000000000000000000000000000000000001")],
        Completion::Partial,
        &["check-roms", "-a"],
    )
    .await;
}
