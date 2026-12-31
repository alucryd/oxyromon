use super::*;

#[test]
fn test() {
    for (name, title, region, languages) in [
        (
            "Game - Part [2] [0100000000010000] (USA) (En,Fr)",
            "Game - Part [2]",
            " (USA)",
            " (En,Fr)",
        ),
        (
            "Game (Demo) [0100000000010000] (USA)",
            "Game (Demo)",
            " (USA)",
            "",
        ),
        // as No-Intro or a dump's owner names it
        ("Game (USA) (En,Fr)", "Game", " (USA)", " (En,Fr)"),
        ("dump (USA) [foo]", "dump", " (USA)", ""),
        ("dump [foo]", "dump", "", ""),
        ("dump", "dump", "", ""),
    ] {
        let expected = (title.to_owned(), region.to_owned(), languages.to_owned());
        assert_eq!(parse_switch_base_name(name), expected, "{name}");
    }
}
