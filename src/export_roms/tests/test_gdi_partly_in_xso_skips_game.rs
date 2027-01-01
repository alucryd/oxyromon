use super::*;
use crate::test_support::TestEnv;

/// A set with a track in a CSO or ZSO is skipped, and not the disc after it.
#[tokio::test]
async fn test() {
    for xso_type in [XsoType::Cso, XsoType::Zso] {
        let mut env = TestEnv::with_gdi_game_partly_in_xso_and_disc("disc.gdi", xso_type).await;
        for (format, name) in [("CHD", "z disc.chd"), ("ORIGINAL", "z disc.iso")] {
            let (exported, output) = export_system(&mut env, format).await;
            assert!(
                output.contains("One of its files is not in its original format, skipping"),
                "{output}"
            );
            assert_eq!(exported, HashSet::from([name.to_owned()]));
        }
    }
}
