use super::*;

#[test]
fn test() {
    // a subtitle as No-Intro writes it, and what no file name may hold dropped
    assert_eq!(switch_name("Test Game: Colour"), "Test Game - Colour");
    assert_eq!(switch_name("Test:Game"), "Test-Game");
    assert_eq!(switch_name("A/B\\C*D?E\"F<G>H|I\u{7}J "), "ABCDEFGHIJ");
    assert_eq!(switch_name("テストゲーム Ⅱ"), "テストゲーム Ⅱ");
}
