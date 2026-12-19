use std::path::Path;

use sha1::{Digest, Sha1};
use test_support::ctr::card;

use super::*;

fn recipe(rest: &str) -> Recipe {
    Recipe::parse(
        &format!(
            "version = 1\nname = \"t\"\nplatform = \"3ds\"\n{rest}\n[[inputs]]\nsha1 = \"{}\"\n",
            "0".repeat(40)
        ),
        None,
    )
    .unwrap()
}

#[test]
fn a_recipe_gets_the_builder_it_asks_for_or_the_latest() {
    let latest = Builder {
        name: "ctr".into(),
        version: 1,
    };
    assert_eq!(builder(&recipe("")).unwrap(), latest);
    assert_eq!(
        builder(&recipe("builder = { name = \"ctr\", version = 1 }")).unwrap(),
        latest
    );
    for rest in [
        "builder = { name = \"ctr\", version = 2 }",
        "builder = { name = \"wii\", version = 1 }",
    ] {
        assert!(
            matches!(builder(&recipe(rest)), Err(Error::Unsupported(_))),
            "{rest}"
        );
    }
    let other = Recipe {
        platform: "n64".into(),
        ..recipe("")
    };
    assert!(matches!(builder(&other), Err(Error::Unsupported(_))));
}

#[test]
fn an_output_is_checked_against_what_the_recipe_says() {
    let hashes = Hashes {
        size: 4,
        crc32: "0000abcd".into(),
        sha1: "a".repeat(40),
    };
    let with = |output: &str| {
        recipe(&format!(
            "builder = {{ name = \"ctr\", version = 1 }}\n[output]\n{output}"
        ))
    };
    assert!(check_output(&recipe(""), &hashes).is_ok());
    assert!(check_output(&with(&format!("sha1 = \"{}\"", "A".repeat(40))), &hashes).is_ok());
    for output in [
        format!("sha1 = \"{}\"", "b".repeat(40)),
        format!("sha1 = \"{}\"\nsize = 5", "a".repeat(40)),
        format!("sha1 = \"{}\"\ncrc32 = \"0000abce\"", "a".repeat(40)),
    ] {
        assert!(matches!(
            check_output(&with(&output), &hashes),
            Err(Error::WrongSource(_))
        ));
    }
}

#[test]
fn a_recipe_compiles_from_files_and_its_output_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    let exefs = [(".code", vec![0xC0; 0x300])];
    let (eu, jp) = (
        card(&exefs, &[("voice.bin", vec![1; 300])]).img,
        card(&exefs, &[("voice.bin", vec![2; 900])]).img,
    );
    let (eu_path, jp_path) = (dir.path().join("eu.3ds"), dir.path().join("jp.3ds"));
    std::fs::write(&eu_path, &eu).unwrap();
    std::fs::write(&jp_path, &jp).unwrap();
    let text = |output: &str| {
        let sha1 = |img: &[u8]| layout::hex(&Sha1::digest(img));
        format!(
            "version = 1\nname = \"t\"\nplatform = \"3ds\"\nbuilder = {{ name = \"ctr\", version = 1 }}\n\
             [[inputs]]\nsha1 = \"{}\"\n[[inputs]]\nsha1 = \"{}\"\n\
             [[ops]]\ntake = \"romfs/voice.bin\"\nfrom = 1\n{output}",
            sha1(&eu),
            sha1(&jp)
        )
    };
    let inputs = [eu_path.as_path(), jp_path.as_path()];
    let output = dir.path().join("out.3ds");

    let mut reported = 0;
    let hashes = compile(
        &Recipe::parse(&text(""), None).unwrap(),
        &inputs,
        &output,
        &mut |bytes| reported += bytes,
    )
    .unwrap();
    assert_eq!(hashes.size, std::fs::metadata(&output).unwrap().len());
    // progress adds up to the inputs' sizes, as every crate's does
    assert_eq!(reported, (eu.len() + jp.len()) as u64);

    // pinned, it compiles to the same bytes again
    let pinned = Recipe::parse(
        &text(&format!("[output]\nsha1 = \"{}\"", hashes.sha1)),
        None,
    )
    .unwrap();
    assert_eq!(
        compile(&pinned, &inputs, &output, &mut |_| {}).unwrap(),
        hashes
    );

    // pinned to other bytes, it fails, and leaves no part behind
    let wrong = Recipe::parse(
        &text(&format!("[output]\nsha1 = \"{}\"", "0".repeat(40))),
        None,
    )
    .unwrap();
    let other = dir.path().join("other.3ds");
    assert!(matches!(
        compile(&wrong, &inputs, &other, &mut |_| {}),
        Err(Error::WrongSource(_))
    ));
    assert!(!Path::new(&format!("{}.part", other.display())).exists());

    // a source too few
    assert!(compile(&pinned, &inputs[..1], &output, &mut |_| {}).is_err());
}

#[test]
fn a_layout_is_written_into_a_store_without_its_image() {
    let dir = tempfile::tempdir().unwrap();
    let exefs = [(".code", vec![0xC0; 0x300])];
    let (eu, jp) = (
        card(&exefs, &[("voice.bin", vec![1; 300])]).img,
        card(&exefs, &[("voice.bin", vec![2; 900])]).img,
    );
    let sha1 = |img: &[u8]| layout::hex(&Sha1::digest(img));
    let recipe = Recipe::parse(
        &format!(
            "version = 1\nname = \"t\"\nplatform = \"3ds\"\n\
             [[inputs]]\nsha1 = \"{}\"\n[[inputs]]\nsha1 = \"{}\"\n\
             [[ops]]\ntake = \"romfs/voice.bin\"\nfrom = 1\n",
            sha1(&eu),
            sha1(&jp)
        ),
        None,
    )
    .unwrap();
    let sources = || Sources {
        inputs: vec![
            Box::new(std::io::Cursor::new(eu.clone())),
            Box::new(std::io::Cursor::new(jp.clone())),
        ],
        payload: None,
    };
    let lens = [eu.len() as u64, jp.len() as u64];
    let layout = layout(&recipe, &mut sources(), &lens, &mut |_| {}).unwrap();
    // what the image route writes out
    let written = dir.path().join("t.3ds");
    let expected =
        layout::write(&layout, &mut sources(), &written, &|_| Ok(()), &mut |_| {}).unwrap();
    let image = std::fs::read(&written).unwrap();

    let store = dir.path().join(ore_rs::STORE_DIR);
    ore_rs::create_store(&store, &Default::default()).unwrap();
    let options = ore_rs::Options {
        platform: Some("3ds"),
        ..Default::default()
    };
    let write = |output: &std::path::Path, sha1: &str| {
        let mut batch = ore_rs::StoreBatch::open(&store, &options).unwrap();
        let mut read = 0;
        batch.compress_source(
            &mut Image::new(&layout, sources()),
            "t.3ds",
            output,
            &options,
            &|size, crc32, digest| {
                let hashes = Hashes {
                    size,
                    crc32: format!("{crc32:08x}"),
                    sha1: layout::hex(&digest),
                };
                assert_eq!(hashes.crc32, expected.crc32);
                (hashes.sha1 == sha1)
                    .then_some(())
                    .ok_or_else(|| ore_rs::Error::Corrupt("not the recipe's output".into()))
            },
            &mut |n| read += n,
        )?;
        assert_eq!(read, image.len() as u64);
        batch.commit(&mut |_| {})
    };

    // a check that fails leaves the store as it was, and no ORE
    let before = ore_rs::store_size(&store).unwrap();
    let wrong = dir.path().join("wrong.ore");
    assert!(write(&wrong, &"0".repeat(40)).is_err());
    assert!(!wrong.exists());
    assert_eq!(ore_rs::store_size(&store).unwrap(), before);

    let thin = dir.path().join("t.ore");
    write(&thin, &expected.sha1).unwrap();
    let mut reader = ore_rs::Reader::open(&thin).unwrap();
    let mut back = vec![0; reader.size() as usize];
    reader.read_at(0, &mut back).unwrap();
    assert!(back == image);
}
