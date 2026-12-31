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

fn recipe(platform: &str, builder: &str, ops: &str) -> Recipe {
    Recipe::parse(
        &format!(
            "version = 1\nname = \"t\"\nplatform = \"{platform}\"\n{builder}[[inputs]]\nsha1 = \"{}\"\n{ops}",
            "0".repeat(40)
        ),
        None,
    )
    .unwrap()
}

#[test]
fn test() {
    let take = "[[ops]]\ntake = \"romfs/a\"\nfrom = 0\n";
    let image = "[[ops]]\nimage = \"fix.flux\"\n";
    let pinned = "builder = { name = \"image\", version = 1 }\n";
    // a card a card builder makes streams, whatever its system is called, an
    // image recipe of a card platform taking that builder unless it pins one
    assert!(streams(&recipe("3ds", "", take), &system("Test 3DS")));
    assert!(streams(&recipe("nds", "", take), &system("Test DS")));
    for platform in ["ps2", "psp"] {
        assert!(streams(&recipe(platform, "", take), &system("Test ISO")));
    }
    assert!(streams(
        &recipe("gamecube", "", take),
        &system("Nintendo - GameCube")
    ));
    assert!(streams(&recipe("3ds", "", image), &system("Test 3DS")));
    // a ROM of a system naming its cartridge streams, a patched image too
    assert!(streams(
        &recipe("gb", "", image),
        &system("Nintendo - Game Boy")
    ));
    assert!(streams(
        &recipe("3ds", pinned, image),
        &system("Nintendo - Nintendo 3DS (Decrypted)")
    ));
    // an image ore-rs reads only from a file is built as an image: a Vita
    // card, which its system names, a Switch dump, a disc, or an image
    // recipe pinning the image builder on a system naming no cartridge
    for (platform, name) in [
        ("vita", "Sony - PlayStation Vita (PSVgameSD)"),
        ("vita", "Sony - PlayStation Vita (VCI)"),
        ("switch", "Nintendo - Nintendo Switch"),
        ("ps2", "Sony - PlayStation 2"),
        ("3ds", "Test 3DS"),
        ("3ds", "Nintendo - Nintendo 3DS (Digital)"),
    ] {
        assert!(
            !streams(&recipe(platform, pinned, image), &system(name)),
            "{name}"
        );
    }
    // nor do the builders whose images ore-rs cannot stream
    for platform in ["wiiu", "switch"] {
        assert!(!streams(&recipe(platform, "", take), &system("Test ISO")));
    }
}
