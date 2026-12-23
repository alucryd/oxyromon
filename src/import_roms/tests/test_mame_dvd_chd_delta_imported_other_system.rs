use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a MAME DVD CHD and its clone's delta CHD
    let mut env = TestEnv::new().await;
    let (parent_chd, clone_chd) = create_parent_and_delta_dvd(&env);

    // when, then
    assert_imported_lone_delta_stays(&mut env, &parent_chd, &clone_chd).await;
}
