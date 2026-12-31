use super::*;

#[test]
fn ignored_games_are_listed_apart() {
    // kept, picked by a 1G1R sort, ignored
    let games = [0, 1, 2].map(|sorting| Game {
        id: sorting,
        name: "Signal Lake".into(),
        description: None,
        completion: 2,
        sorting,
        name_lower: "signal lake".into(),
    });
    assert_eq!(completion_counts(&games, false), (2, [0, 0, 2]));
    assert_eq!(completion_counts(&games, true), (1, [0, 0, 1]));

    let mut filter = GameFilter {
        completion: None,
        one_region: false,
        needle: "lake".into(),
    };
    let kept = |filter: &GameFilter| games.each_ref().map(|game| filter.keep(game));
    let ignored = |filter: &GameFilter| games.each_ref().map(|game| filter.keep_ignored(game));
    assert_eq!(kept(&filter), [true, true, false]);

    filter.one_region = true;
    filter.completion = Some(0);
    assert_eq!(ignored(&filter), [false, false, true]);
    filter.completion = None;
    assert_eq!(kept(&filter), [false, true, false]);

    filter.needle = "harbor".into();
    assert_eq!(ignored(&filter), [false; 3]);
}
