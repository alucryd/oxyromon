use super::*;

#[test]
fn unknown_completion_stays_visible_without_changing_named_counts() {
    let games = [-1, 3, 1 << 32, i64::MAX, 0, 1, 2, 2].map(|completion| Game {
        id: completion,
        name: "Signal Lake".into(),
        description: None,
        completion,
        sorting: 2,
        name_lower: "signal lake".into(),
    });
    assert_eq!(completion_counts(&games), [1, 1, 2]);

    let mut filter = GameFilter {
        completions: [false, true, false],
        releases: Releases::Ignored,
        needle: "lake".into(),
    };
    let matches = games.each_ref().map(|game| filter.keep(game));
    assert_eq!(matches, [true, true, true, true, false, true, false, false]);

    filter.releases = Releases::NotIgnored;
    assert!(!filter.keep(&games[0]));
    filter.releases = Releases::All;
    filter.needle = "harbor".into();
    assert!(!filter.keep(&games[1]));
}
