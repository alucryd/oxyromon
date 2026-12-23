use super::*;
use crate::test_support::TestEnv;

/// Three games, the second's source corrupted since it was imported: however
/// the store is committed, the end of the run included, the other two
/// convert and the second is left as it was.
#[tokio::test]
async fn test() {
    for batch in [None, Some("game"), Some("run")] {
        // given
        let mut env = TestEnv::new().await;
        // ORE takes a cartridge by its header, so three of the real one
        let fixture = std::fs::read(env.fixture_source("Test Game (USA, Europe).gb")).unwrap();
        let roms: Vec<(String, Vec<u8>)> = (1..=3u8)
            .map(|i| {
                let mut bytes = fixture.clone();
                *bytes.last_mut().unwrap() ^= i;
                (format!("Game {i}"), bytes)
            })
            .collect();
        let mut dat = String::from(
            r#"<?xml version="1.0"?><datafile><header><name>Batch</name><description>Batch</description><version>1</version></header>"#,
        );
        let mut paths = Vec::new();
        for (name, bytes) in &roms {
            dat += &format!(
                r#"<game name="{name}"><description>{name}</description><rom name="{name}.gb" size="{}" crc="{:08x}"/></game>"#,
                bytes.len(),
                crc32fast::hash(bytes),
            );
            let path = env.tmp_directory.join(format!("{name}.gb"));
            std::fs::write(&path, bytes).unwrap();
            paths.push(path);
        }
        dat += "</datafile>";
        let dat_path = env.tmp_directory.join("batch.dat");
        std::fs::write(&dat_path, dat).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
        env.import_roms(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>())
            .await;
        let system = env.system().await;
        if let Some(batch) = batch {
            env.set_bool("ORE_STORE", true, system.id).await;
            env.set_string("ORE_STORE_BATCH", batch, system.id).await;
        }
        let directory = env.system_directory(&system).await;
        let corrupted = directory.join("Game 2.gb");
        env.corrupt(&corrupted).await;
        let kept = std::fs::read(&corrupted).unwrap();

        // when
        env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

        // then
        let romfiles = env.romfiles().await;
        assert_eq!(romfiles.len(), 3, "{batch:?}");
        for rom in env.roms_with_romfiles(&system).await {
            let romfile = romfiles
                .iter()
                .find(|romfile| Some(romfile.id) == rom.romfile_id)
                .unwrap();
            let source = directory.join(&rom.name);
            let ore = source.with_extension(ORE_EXTENSION);
            if rom.name == "Game 2.gb" {
                assert_eq!(env.romfile_path(romfile), source);
                assert!(std::fs::read(&source).unwrap() == kept);
                assert!(!ore.exists());
                continue;
            }
            assert_eq!(env.romfile_path(romfile), ore);
            assert!(!source.exists());
            let mut reader = ore_rs::Reader::open(&ore).unwrap();
            assert_eq!(reader.store_uuid().is_some(), batch.is_some());
            let mut bytes = vec![0; reader.size() as usize];
            reader.read_at(0, &mut bytes).unwrap();
            let (_, expected) = roms
                .iter()
                .find(|(name, _)| rom.name == format!("{name}.gb"))
                .unwrap();
            assert!(&bytes == expected);
        }
    }
}
