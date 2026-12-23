use super::check_gamea_linked_to_gameb_chd;
use crate::model::Completion;

#[tokio::test]
async fn test() {
    // given, when, then: `gameb`, whose CHD it is, left out of the check by `-g`
    check_gamea_linked_to_gameb_chd(&[], Completion::Full, &["check-roms", "-a", "-g", "gamea"])
        .await;
}
