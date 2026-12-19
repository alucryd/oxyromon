use super::*;

fn system(name: &str) -> System {
    System {
        id: 1,
        name: name.into(),
        custom_name: None,
        custom_extension: None,
        description: name.into(),
        version: String::new(),
        url: None,
        completion: 0,
        arcade: false,
        merging: 0,
        games_complete: 0,
        games_total: 0,
    }
}

fn recipe(platform: &str) -> Recipe {
    Recipe::parse(
        &format!(
            "version = 1\nname = \"t\"\nplatform = \"{platform}\"\n[[inputs]]\nsha1 = \"{}\"\n",
            "0".repeat(40)
        ),
        None,
    )
    .unwrap()
}

#[test]
fn test() {
    // a 3DS or DS card streams, whatever its system is called
    for platform in ["3ds", "nds", "dsi"] {
        assert!(
            streams(&recipe(platform), &system("Test 3DS")),
            "{platform}"
        );
    }
    // a cartridge ROM streams when its system names the cartridge
    assert!(streams(&recipe("gb"), &system("Nintendo - Game Boy")));
    // an image ore-rs reads only from a file is built as an image
    for (platform, name) in [
        ("switch", "Nintendo - Nintendo Switch"),
        ("vita", "Sony - PlayStation Vita"),
        ("ps2", "Sony - PlayStation 2"),
        ("gb", "Test Game Boy"),
    ] {
        assert!(!streams(&recipe(platform), &system(name)), "{platform}");
    }
}
