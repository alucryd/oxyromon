use super::*;

#[test]
fn test() {
    assert!(is_recipe("Game (Europe).toml"));
    assert!(is_recipe("Game (Europe).toml2"));
    assert!(is_recipe("Game (Europe).TOML1"));
    assert!(!is_recipe("Game (Europe).bps"));
    assert!(!is_recipe("Game (Europe).tomlx"));
    assert!(!is_recipe("Game (Europe)"));
}
