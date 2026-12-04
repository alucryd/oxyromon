use super::*;

#[test]
fn test() {
    // given no flag, every conversion runs the integrity check
    let matches = subcommand().get_matches_from(["convert-roms", "-f", "ORE", "-a"]);
    assert!(!matches.get_flag("NO_CHECK"));

    // when --no-check is given, the opt-out reaches the parse
    let matches = subcommand().get_matches_from(["convert-roms", "-f", "ORE", "-a", "--no-check"]);
    assert!(matches.get_flag("NO_CHECK"));

    // and the dropped -c is rejected, not reused with the inverse meaning
    assert!(
        subcommand()
            .try_get_matches_from(["convert-roms", "-f", "ORE", "-a", "-c"])
            .is_err()
    );
}
