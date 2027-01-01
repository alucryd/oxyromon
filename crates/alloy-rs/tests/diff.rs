//! Mods built by a recipe, then diffed: the recipe written builds them again.
use std::path::Path;

use alloy::{Op, Options, Recipe};
use test_support::{gcwii, nds, switch, vita, wiiu};

struct Mod {
    dir: tempfile::TempDir,
    platform: &'static str,
    inputs: usize,
}

impl Mod {
    fn new(platform: &'static str, images: &[&[u8]]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        for (i, image) in images.iter().enumerate() {
            std::fs::write(dir.path().join(format!("input{i}")), image).unwrap();
        }
        Self {
            dir,
            platform,
            inputs: images.len(),
        }
    }

    fn compile(&self, recipe: &Recipe, options: Options) -> Vec<u8> {
        let open = |i| std::fs::File::open(self.dir.path().join(format!("input{i}"))).unwrap();
        let files: Vec<_> = (0..self.inputs).map(open).collect();
        let lens: Vec<u64> = files.iter().map(|f| f.metadata().unwrap().len()).collect();
        let mut sources = alloy::Sources {
            inputs: files.into_iter().map(|f| Box::new(f) as _).collect(),
            payload: recipe.payload.clone(),
        };
        let layout =
            alloy::layout_with_options(recipe, &mut sources, &lens, &mut |_| {}, options).unwrap();
        let mut image = Vec::new();
        (sources.stream(&layout.extents, |bytes| {
            image.extend_from_slice(bytes);
            Ok(())
        }))
        .unwrap();
        image
    }

    /// The image `ops` build, each file of `payload` being one they name.
    fn build(&self, ops: &str, payload: &[(&str, &[u8])], options: Options) -> Vec<u8> {
        let dir = self.dir.path().join("payload");
        std::fs::create_dir(&dir).unwrap();
        for (name, data) in payload {
            std::fs::write(dir.join(name), data).unwrap();
        }
        let inputs = format!("[[inputs]]\nsha1='{}'\n", "0".repeat(40)).repeat(self.inputs);
        let text = format!(
            "version=1\nname='t'\nplatform='{}'\n{inputs}{ops}",
            self.platform
        );
        self.compile(&Recipe::parse(&text, Some(dir)).unwrap(), options)
    }

    fn diff(&self, modded: &Path, options: Options) -> alloy::Result<Recipe> {
        let inputs: Vec<_> = (0..self.inputs)
            .map(|i| self.dir.path().join(format!("input{i}")))
            .collect();
        let inputs: Vec<&Path> = inputs.iter().map(|path| &**path).collect();
        let output = self.dir.path().join("Mod v1.0.toml");
        alloy::diff(
            self.platform,
            &inputs,
            modded,
            &output,
            options,
            &mut |_| {},
        )?;
        // as it reads from the disk
        Recipe::open(&output)
    }

    /// The ops diffing `image` gives, which must build it byte for byte.
    fn round(&self, image: &[u8], options: Options) -> Vec<Op> {
        let modded = self.dir.path().join("modded");
        std::fs::write(&modded, image).unwrap();
        let recipe = self.diff(&modded, options).unwrap();
        assert!(self.compile(&recipe, options) == image);
        recipe.ops
    }
}

fn take(path: &str, from: usize, to: &str) -> Op {
    Op::Take {
        path: path.into(),
        from,
        to: to.into(),
    }
}

fn ds_cards() -> [Vec<u8>; 2] {
    let (a, b, c) = (
        wiiu::noise(900, 1),
        wiiu::noise(700, 2),
        wiiu::noise(5000, 3),
    );
    let (x, y, z) = (wiiu::noise(900, 4), wiiu::noise(800, 5), wiiu::noise(60, 6));
    [
        nds::card(
            1,
            &[("en/1", &a), ("en/sub/2", &b), ("text", &c), ("gone/x", &a)],
            0xFF,
            false,
        ),
        nds::card(
            1,
            &[("jp/1", &x), ("jp/sub/2", &y), ("jp/3", &z), ("other", &c)],
            0xFF,
            false,
        ),
    ]
}

#[test]
fn an_undub_is_one_take_and_the_rest_is_carried() {
    let [eu, jp] = ds_cards();
    let options = Options::default();
    let game = Mod::new("nds", &[&eu, &jp]);
    let undub = "[[ops]]\ntake='data/jp/'\nfrom=1\nto='data/en/'\n";
    assert_eq!(
        game.round(&game.build(undub, &[], options), options),
        [take("data/jp/", 1, "data/en/")]
    );

    let game = Mod::new("nds", &[&eu, &jp]);
    let mut text = wiiu::noise(5000, 3);
    text.splice(2000..2010, *b"a longer text");
    let (new, small) = (wiiu::noise(300, 7), wiiu::noise(20, 8));
    let ops = format!(
        "{undub}[[ops]]\ndelete='data/gone/'\n[[ops]]\nreplace='data/text'\nfile='t'\n\
         [[ops]]\nadd='data/new/n'\nfile='n'\n[[ops]]\nreplace='banner.bin'\nfile='b'\n\
         [[ops]]\ntake='data/en/sub/2'\nfrom=0\nto='data/new/copy'"
    );
    let banner = {
        // the same version, its text changed
        let mut banner = nds_banner(&eu);
        banner[0x300] ^= 1;
        banner
    };
    let image = game.build(&ops, &[("t", &text), ("n", &new), ("b", &banner)], options);
    let ops = game.round(&image, options);
    let delta = |path: &str| Op::Delta {
        path: path.into(),
        file: format!("deltas/{path}.flux"),
    };
    assert_eq!(
        ops,
        [
            Op::Delete {
                path: "data/gone/".into()
            },
            take("data/jp/", 1, "data/en/"),
            take("data/en/sub/2", 0, "data/new/copy"),
            delta("banner.bin"),
            Op::Add {
                path: "data/new/n".into(),
                file: "files/data/new/n".into()
            },
            delta("data/text"),
        ]
    );
    // nothing but what the recipe names is left in its folder
    let payload = game.dir.path().join("Mod v1.0");
    assert_eq!(std::fs::read_dir(&payload).unwrap().count(), 2);
    assert!(
        payload
            .join("deltas/data/text.flux")
            .metadata()
            .unwrap()
            .len()
            < 200
    );

    // too small for a delta to be any smaller
    let game = Mod::new("nds", &[&eu]);
    let image = game.build(
        "[[ops]]\nreplace='data/text'\nfile='s'",
        &[("s", &small)],
        options,
    );
    assert_eq!(
        game.round(&image, options),
        [Op::Replace {
            path: "data/text".into(),
            file: "files/data/text".into()
        }]
    );
}

/// The card's banner, where its header says it is.
fn nds_banner(card: &[u8]) -> Vec<u8> {
    let at = u32::from_le_bytes(card[0x68..0x6C].try_into().unwrap()) as usize;
    card[at..at + 0x840].to_vec()
}

#[test]
fn a_file_may_become_a_folder() {
    let [eu, _] = ds_cards();
    let options = Options::default();
    let game = Mod::new("nds", &[&eu]);
    let new = wiiu::noise(300, 7);
    let ops = "[[ops]]\ndelete='data/text'\n[[ops]]\nadd='data/text/n'\nfile='n'\n\
               [[ops]]\ndelete='data/gone/'\n[[ops]]\nadd='data/gone'\nfile='m'";
    let image = game.build(ops, &[("n", &new), ("m", &new[..200])], options);
    assert_eq!(game.round(&image, options).len(), 4);
}

#[test]
fn a_layeredfs_folder_deletes_nothing() {
    let [eu, _] = ds_cards();
    let game = Mod::new("nds", &[&eu]);
    let folder = game.dir.path().join("folder");
    std::fs::create_dir_all(folder.join("data/en")).unwrap();
    // one the game has as it is, one new
    std::fs::write(folder.join("data/text"), wiiu::noise(5000, 3)).unwrap();
    std::fs::write(folder.join("data/en/new"), wiiu::noise(50, 9)).unwrap();
    let recipe = game.diff(&folder, Options::default()).unwrap();
    assert_eq!(
        recipe.ops,
        [Op::Add {
            path: "data/en/new".into(),
            file: "files/data/en/new".into()
        }]
    );
}

#[test]
fn what_gives_no_recipe_leaves_nothing() {
    let [eu, _] = ds_cards();
    let game = Mod::new("nds", &[&eu]);
    let left = |game: &Mod| {
        let mut names: Vec<_> = (std::fs::read_dir(game.dir.path()).unwrap())
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    // the same files
    let same = game.dir.path().join("input0");
    assert!(game.diff(&same, Options::default()).is_err());
    assert_eq!(left(&game), ["input0"]);
    // a path the builder has no place for
    let folder = game.dir.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("unknown"), b"x").unwrap();
    assert!(game.diff(&folder, Options::default()).is_err());
    assert_eq!(left(&game), ["folder", "input0"]);
    // a folder already there is not written into
    let taken = game.dir.path().join("Mod v1.0");
    std::fs::create_dir(&taken).unwrap();
    std::fs::write(taken.join("mine"), b"x").unwrap();
    assert!(game.diff(&folder, Options::default()).is_err());
    assert!(taken.join("mine").exists());
}

#[test]
fn switch_mods_are_diffed_under_the_base_s_nca_names() {
    let keys = alloy::hac::Keys::from_str(switch::KEYS, false).unwrap();
    let options = Options {
        switch_keys: Some(&keys),
        ..Options::default()
    };
    let (main, text, voice) = (
        wiiu::noise(9000, 1),
        wiiu::noise(5000, 2),
        wiiu::noise(20_000, 3),
    );
    let new = wiiu::noise(700, 4);
    for card in [false, true] {
        let base = switch::game(
            &[("main", &main)],
            &[("text", &text), ("jp/v", &voice), ("en/v", &text)],
            card,
        );
        let at = base.windows(4).position(|w| w == b".nca").unwrap() - 32;
        let nca = std::str::from_utf8(&base[at..at + 36]).unwrap();
        let game = Mod::new("switch", &[&base]);
        let ops = format!(
            "[[ops]]\ntake='{nca}/romfs/jp/v'\nfrom=0\nto='{nca}/romfs/en/v'\n\
             [[ops]]\nadd='{nca}/romfs/new'\nfile='n'"
        );
        let want = [
            take(
                &format!("{nca}/romfs/jp/v"),
                0,
                &format!("{nca}/romfs/en/v"),
            ),
            Op::Add {
                path: format!("{nca}/romfs/new"),
                file: format!("files/{nca}/romfs/new"),
            },
        ];
        let image = game.build(&ops, &[("n", &new)], options);
        assert_eq!(game.round(&image, options), want);

        // the same as a LayeredFS folder, which names no NCA
        let game = Mod::new("switch", &[&base]);
        let folder = game.dir.path().join("folder");
        std::fs::create_dir_all(folder.join("romfs/en")).unwrap();
        std::fs::write(folder.join("romfs/en/v"), &voice).unwrap();
        std::fs::write(folder.join("romfs/new"), &new).unwrap();
        let recipe = game.diff(&folder, options).unwrap();
        assert_eq!(recipe.ops, want);
        assert!(game.compile(&recipe, options) == image);
    }
}

#[test]
fn discs_and_vita_cards_round_trip() {
    let new = wiiu::noise(900, 7);
    let replace = |path: &str| format!("[[ops]]\nreplace='{path}'\nfile='n'");

    let game = Mod::new("gamecube", &[&gcwii::gamecube_disc(0x180000)]);
    let options = Options::default();
    let image = game.build(&replace("files/b"), &[("n", &new)], options);
    assert_eq!(game.round(&image, options).len(), 1);

    // encrypted: what is compared is its decrypted data
    let game = Mod::new("wii", &[&gcwii::wii_disc()]);
    let wii_keys = [gcwii::COMMON_KEY];
    let options = Options {
        wii_keys: &wii_keys,
        ..Options::default()
    };
    let image = game.build(&replace("files/b"), &[("n", &new)], options);
    assert_eq!(game.round(&image, options).len(), 1);

    let game = Mod::new(
        "vita",
        &[&vita::game_card(&[("voice".into(), vec![1; 1000])]).img],
    );
    let options = Options::default();
    let image = game.build(&replace("voice"), &[("n", &new)], options);
    assert_eq!(game.round(&image, options).len(), 1);
}
