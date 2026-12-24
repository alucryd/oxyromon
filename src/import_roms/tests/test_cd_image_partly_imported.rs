use super::*;
use crate::test_support::{TestEnv, logiqx_dat, rom_hashes};

/// Imports with `flag` a CD's CHD or ORE, named `image`, into a library that has its second track
/// and whose DAT lists CRCs alone, so that its other hashes match nothing: checks that the image,
/// which holds the only copy of its first track, stays.
async fn assert_image_kept(image: &str, flag: &str) {
    // given
    let mut env = TestEnv::new().await;
    let [track1, track2] = ["01", "02"].map(|track| {
        std::fs::read(env.fixture_source(&format!(
            "Test Game (USA, Europe) (CUE BIN) (Track {track}).bin"
        )))
        .unwrap()
    });
    let mut dat = logiqx_dat(
        "Test System",
        &[(
            "Game",
            &[("1.bin", track1.as_slice()), ("2.bin", track2.as_slice())],
        )],
    );
    for track in [&track1, &track2] {
        let (_, _, md5, sha1) = rom_hashes(track);
        dat = dat.replace(&format!(" md5=\"{md5}\" sha1=\"{sha1}\""), "");
    }
    assert!(!dat.contains("md5=") && !dat.contains("sha1="));
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let track2_path = env.tmp_directory.join("2.bin");
    std::fs::write(&track2_path, &track2).unwrap();
    env.import_roms(&[&track2_path]).await;
    assert_eq!(env.romfiles().await.len(), 1);

    let image_path = env.tmp_directory.join(image);
    if image.ends_with(".ore") {
        ore_rs::compress(
            &env.fixture_source("Test Game (USA, Europe) (Multiple Tracks).cue"),
            &image_path,
            &ore_rs::Options::default(),
            &[],
            &mut |_| {},
        )
        .unwrap();
    } else {
        env.fixture(image).await;
    }

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        flag,
        image_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert!(image_path.is_file());
    assert_eq!(romfiles_on_disk(&mut env).await, 1);
}

#[tokio::test]
async fn test_chd_trash() {
    assert_image_kept("Test Game (USA, Europe) (Multiple Tracks).chd", "-t").await;
}

#[tokio::test]
async fn test_chd_delete() {
    assert_image_kept("Test Game (USA, Europe) (Multiple Tracks).chd", "-d").await;
}

#[tokio::test]
async fn test_ore_trash() {
    assert_image_kept("Test Game (USA, Europe) (Multiple Tracks).ore", "-t").await;
}

#[tokio::test]
async fn test_ore_delete() {
    assert_image_kept("Test Game (USA, Europe) (Multiple Tracks).ore", "-d").await;
}
