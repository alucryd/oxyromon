use crate::test_support::{RVZ_DAT, TestEnv, rom_hashes};

const HEADERED_DAT: &str = "Test System (20210402) (Headered).dat";
const ROM_DAT: &str = "Test System (20200721).dat";

/// Imports the library again for `system`, which lists the file imported
/// already under hashes the first system's DAT doesn't have. The file must stay
/// the first system's.
async fn check(env: &mut TestEnv, system: &str) {
    assert_eq!(env.romfiles().await.len(), 1);
    let library = env.rom_directory.clone();
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(&[flags, &["-s", system]].concat(), &library)
            .await;
    }
}

#[tokio::test]
async fn compressed_file_and_its_contents() {
    // given an RVZ imported as is, whose ISO another system lists
    let mut env = TestEnv::with_dat("Test System (20250126) (RVZ as-is).dat").await;
    let rvz = env.fixture("Test Game (USA).rvz").await;
    env.run(&["import-roms", "-u", "first", "-a", rvz.to_str().unwrap()])
        .await
        .unwrap();
    env.import_dat_replacing(RVZ_DAT, &[("Test System (RVZ)", "Other System")])
        .await;

    // when, then
    check(&mut env, "Other System").await;
}

#[tokio::test]
async fn with_and_without_its_header() {
    // given a file imported whole, which another system lists without its header
    let mut env = TestEnv::new().await;
    let rom = env.fixture("Test Game (USA, Europe) (Headered).rom").await;
    let (size, crc, md5, sha1) = rom_hashes(&std::fs::read(&rom).unwrap());
    env.import_dat_replacing(
        HEADERED_DAT,
        &[
            ("Test System (Headered)", "Whole System"),
            ("<clrmamepro header=\"header.xml\" />", ""),
            ("size=\"256\"", &format!("size=\"{size}\"")),
            ("cc721e14", &crc),
            ("c1fe7a7ed317bd069b0cb7bdbc40be01", &md5),
            ("4b3e49f0f22c7ce5f1eb7c30a2bbd6fb4fdc6f3d", &sha1),
        ],
    )
    .await;
    env.import_roms(&[&rom]).await;
    env.import_dats(&[HEADERED_DAT]).await;

    // when, then
    check(&mut env, "Test System (Headered)").await;
}

#[tokio::test]
async fn dats_without_a_hash_in_common() {
    // given a file one DAT lists by its CRC and another by its SHA-1
    let mut env = TestEnv::new().await;
    let [crc, md5, sha1] = [
        ("crc=\"", "no_crc=\""),
        ("md5=\"", "no_md5=\""),
        ("sha1=\"", "no_sha1=\""),
    ];
    env.import_dat_replacing(ROM_DAT, &[md5, sha1]).await;
    let rom = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom]).await;
    let system = env.system().await;
    let imported = env.roms_with_romfiles(&system).await;
    assert!(imported[0].crc.is_some());
    assert!(imported[0].md5.is_none() && imported[0].sha1.is_none());
    env.import_dat_replacing(
        ROM_DAT,
        &[
            crc,
            md5,
            (
                &format!("<name>{}</name>", system.name),
                "<name>Other System</name>",
            ),
        ],
    )
    .await;

    // when, then
    check(&mut env, "Other System").await;
}
