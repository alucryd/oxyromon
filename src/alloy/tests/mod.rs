pub use super::*;

mod test_is_recipe;
mod test_streams;
mod test_unpack;

use crate::test_support::TestEnv;
use sha1::{Digest, Sha1};
use test_support::ctr::card;

pub fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// An undub recipe on two synthetic 3DS cards, `inputs` its `[[inputs]]`
/// and `rest` what follows them.
pub fn recipe(inputs: &str, rest: &str) -> String {
    format!(
        "version = 1\nname = \"Game (Europe) (Undub)\"\nplatform = \"3ds\"\n\
         builder = {{ name = \"ctr\", version = 1 }}\n{inputs}\n\
         [[ops]]\ntake = \"romfs/voice.bin\"\nfrom = 1\n{rest}"
    )
}

/// A system of two synthetic 3DS cards, both imported; the recipe's
/// `[[inputs]]` naming them, and the `[output]` the recipe builds.
pub async fn alloy_env() -> (TestEnv, String, String) {
    let mut env = TestEnv::new().await;
    let exefs = [(".code", vec![0xC0; 0x300])];
    let cards = [
        (
            "Game (Europe)",
            card(&exefs, &[("voice.bin", vec![1; 300])]).img,
        ),
        (
            "Game (Japan)",
            card(&exefs, &[("voice.bin", vec![2; 900])]).img,
        ),
    ];
    let mut games = String::new();
    let mut inputs = String::new();
    let mut paths = Vec::new();
    for (name, img) in &cards {
        let sha1 = sha1_hex(img);
        games.push_str(&format!(
            "<game name=\"{name}\"><description>{name}</description>\
             <rom name=\"{name}.3ds\" size=\"{}\" crc=\"{:08x}\" sha1=\"{sha1}\"/></game>",
            img.len(),
            crc32fast::hash(img)
        ));
        inputs.push_str(&format!(
            "[[inputs]]\nname = \"{name}\"\nsha1 = \"{sha1}\"\n"
        ));
        let path = env.tmp_directory.join(format!("{name}.3ds"));
        std::fs::write(&path, img).unwrap();
        paths.push(path);
    }

    // what the recipe gives, built from the cards as they are
    let built = env.tmp_directory.join("built.3ds");
    let hashes = alloy::compile(
        &alloy::Recipe::parse(&recipe(&inputs, ""), None).unwrap(),
        &[paths[0].as_path(), paths[1].as_path()],
        &built,
        &mut |_| {},
    )
    .unwrap();
    std::fs::remove_file(&built).unwrap();
    let output = format!(
        "[output]\nsha1 = \"{}\"\ncrc32 = \"{}\"\nsize = {}\n",
        hashes.sha1, hashes.crc32, hashes.size
    );

    let dat = env.tmp_directory.join("Test 3DS (20261216).dat");
    std::fs::write(
        &dat,
        format!(
            "<?xml version=\"1.0\"?><datafile><header><name>Test 3DS</name>\
             <description>Test 3DS</description><version>20261216</version></header>\
             {games}</datafile>"
        ),
    )
    .unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let paths: Vec<&std::path::Path> = paths.iter().map(|path| path.as_path()).collect();
    env.import_roms(&paths).await;
    (env, inputs, output)
}

/// `text` written as a recipe, in a folder of its own.
pub fn write_recipe(env: &TestEnv, text: &str) -> std::path::PathBuf {
    let directory = env.tmp_directory.join("recipes");
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("Game (Europe) (Undub).toml");
    std::fs::write(&path, text).unwrap();
    path
}

pub fn payload_recipe(inputs: &str, output: &str) -> String {
    recipe(inputs, output).replace(
        "take = \"romfs/voice.bin\"\nfrom = 1",
        "replace = \"romfs/voice.bin\"\nfile = \"sound/voice.bin\"",
    )
}

pub fn bundle(path: &Path, text: &str, name: &str) {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("Undub.toml", options).unwrap();
    zip.write_all(text.as_bytes()).unwrap();
    zip.start_file(name, options).unwrap();
    zip.write_all(&[2; 900]).unwrap();
    zip.finish().unwrap();
}
