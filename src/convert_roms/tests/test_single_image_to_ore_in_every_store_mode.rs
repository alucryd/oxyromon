use super::*;
use crate::test_support::{RVZ_DAT, TestEnv, WUD_DAT};

const GB_DAT: &str = "Test System (20261114) (Game Boy).dat";

/// Convert `fixture`, holding the image `raw`, with no store, one committed
/// a game at a time and one a run at a time: a conversion failing its check
/// leaves the source as it was, one passing replaces it.
async fn run(dat: &str, fixture: &str, raw: &str) {
    for batch in [None, Some("game"), Some("run")] {
        // given
        let mut env = TestEnv::with_dat(dat).await;
        let path = env.fixture(fixture).await;
        env.import_roms(&[&path]).await;
        let system = env.system().await;
        if let Some(batch) = batch {
            env.set_bool("ORE_STORE", true, system.id).await;
            env.set_string("ORE_STORE_BATCH", batch, system.id).await;
        }
        let imported = env.single_romfile().await;
        let source = env.romfile_path(&imported);
        let bytes = std::fs::read(&source).unwrap();

        // when the database expects another image
        sqlx::query("CREATE TABLE hashes AS SELECT id, crc, md5, sha1 FROM roms")
            .execute(&mut *env.connection)
            .await
            .unwrap();
        sqlx::query("UPDATE roms SET crc = '0', md5 = '0', sha1 = '0'")
            .execute(&mut *env.connection)
            .await
            .unwrap();
        env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

        // then the source is kept, and no ORE is
        let romfile = env.single_romfile().await;
        assert_eq!(
            (romfile.id, &romfile.path),
            (imported.id, &imported.path),
            "{fixture}, {batch:?}"
        );
        assert!(std::fs::read(&source).unwrap() == bytes);
        let ore = env
            .system_directory(&system)
            .await
            .join(raw)
            .with_extension(ORE_EXTENSION);
        assert!(!ore.exists());

        // when it expects this one
        sqlx::query(
            "UPDATE roms SET (crc, md5, sha1) =
            (SELECT crc, md5, sha1 FROM hashes WHERE hashes.id = roms.id)",
        )
        .execute(&mut *env.connection)
        .await
        .unwrap();
        env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

        // then its row points at an ORE of the same bytes, in place of it
        let romfile = env.single_romfile().await;
        assert_eq!(romfile.id, imported.id);
        assert_eq!(env.romfile_path(&romfile), ore);
        assert!(!source.exists());
        assert_eq!(
            env.roms_with_romfiles(&system).await[0].romfile_id,
            Some(romfile.id)
        );
        let mut reader = ore_rs::Reader::open(&ore).unwrap();
        assert_eq!(reader.store_uuid().is_some(), batch.is_some());
        let mut image = vec![0; reader.size() as usize];
        reader.read_at(0, &mut image).unwrap();
        assert!(image == std::fs::read(env.fixture_source(raw)).unwrap());
    }
}

#[tokio::test]
async fn iso() {
    run(RVZ_DAT, "Test Game (USA).iso", "Test Game (USA).iso").await;
}

#[tokio::test]
async fn rvz() {
    run(RVZ_DAT, "Test Game (USA).rvz", "Test Game (USA).iso").await;
}

#[tokio::test]
async fn wux() {
    run(WUD_DAT, "Test Game (USA).wux", "Test Game (USA).wud").await;
}

#[tokio::test]
async fn cartridge() {
    let rom = "Test Game (USA, Europe).gb";
    run(GB_DAT, rom, rom).await;
}

#[tokio::test]
async fn archive() {
    let rom = "Test Game (USA, Europe).gb";
    run(GB_DAT, "Test Game (USA, Europe).gb.7z", rom).await;
}
