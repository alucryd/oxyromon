pub use super::*;

pub use std::collections::BTreeMap;
pub use std::io::Cursor;
pub use std::path::Path;

pub use test_support::nds::{card, card_with};

pub use crate::layout::{ReadSeek, write};
pub use crate::recipe::Recipe;

mod test_add_delete_take;
mod test_arm9_footer;
mod test_capacity;
mod test_crafted_fnt;
mod test_damaged;
mod test_delta;
mod test_latin_1;
mod test_longer_file;
mod test_no_ops;
mod test_refused;
mod test_shared_data;

fn sources(images: &[&[u8]], payload: Option<&Path>) -> Sources<'static> {
    Sources {
        inputs: images
            .iter()
            .map(|img| Box::new(Cursor::new(img.to_vec())) as Box<dyn ReadSeek>)
            .collect(),
        payload: payload.map(Path::to_path_buf),
    }
}

fn sha1(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    crate::layout::hex(&Sha1::digest(bytes))
}

/// The image `ops` make from `images`.
fn build(images: &[&[u8]], ops: &str, payload: Option<&Path>) -> crate::Result<Vec<u8>> {
    let inputs: String = images
        .iter()
        .map(|img| format!("[[inputs]]\nsha1 = \"{}\"\n", sha1(img)))
        .collect();
    let recipe = Recipe::parse(
        &format!("version = 1\nname = \"t\"\nplatform = \"nds\"\n{inputs}{ops}"),
        payload.map(Path::to_path_buf),
    )
    .unwrap();
    let mut sources = sources(images, payload);
    let lens: Vec<u64> = images.iter().map(|img| img.len() as u64).collect();
    let layout = crate::layout(&recipe, &mut sources, &lens, &mut |_| {})?;
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.nds");
    write(&layout, &mut sources, &output, &|_| Ok(()), &mut |_| {})?;
    Ok(std::fs::read(output).unwrap())
}

fn read(img: &[u8]) -> Card {
    read_card(&mut sources(&[img], None), 0, img.len() as u64).unwrap()
}

/// `img`'s files, by path, with their bytes.
fn files(img: &[u8]) -> BTreeMap<String, Vec<u8>> {
    read(img)
        .tree
        .files
        .into_iter()
        .map(|(path, data)| match data {
            Data::Input { offset, len, .. } => {
                (path, img[offset as usize..(offset + len) as usize].to_vec())
            }
            Data::Payload { .. } | Data::Patched(_) => unreachable!(),
        })
        .collect()
}

const FILES: &[(&str, &[u8])] = &[
    ("b.bin", &[1; 0x300]),
    ("A.bin", &[2; 0x10]),
    ("_c.bin", &[3; 0x41]),
    ("empty", &[]),
    ("snd/jp/Voice.sdat", &[4; 0x1000]),
    ("snd/en/voice.sdat", &[5; 0x900]),
    ("snd/en/end", &[]),
];

fn fnt_of(img: &[u8]) -> &[u8] {
    let (at, len) = (le32(img, 0x40) as usize, le32(img, 0x44) as usize);
    &img[at..at + len]
}
