use super::{checked, synthetic_bytes, synthetic_cia};
use crate::test_support::TestEnv;

/// A CIA that its DAT lists beside its contents, and that is all their file, is
/// checked by its own hash.
#[tokio::test]
async fn test() {
    for is_damaged in [false, true] {
        // given
        let content = synthetic_bytes(0x400, 3, 1);
        let (mut cia, tmd) = synthetic_cia(&[&content]);
        let roms: [(&str, &[u8]); 3] = [("00000000", &content), ("Title", &cia), ("tmd.0", &tmd)];
        let mut env = TestEnv::new().await;
        env.import_games_dat("Test System", "1", &[("Title", &roms)])
            .await;
        let cia_path = env.tmp_directory.join("Title.cia");
        for flags in [&["--as-is"][..], &[]] {
            std::fs::write(&cia_path, &cia).unwrap();
            let args = [&["import-roms"], flags, &[cia_path.to_str().unwrap()]].concat();
            env.run(&args).await.unwrap();
        }
        let system = env.system().await;
        assert_eq!(env.roms_with_romfiles(&system).await.len(), 3);
        let romfile = env.single_romfile().await;
        if is_damaged {
            *cia.last_mut().unwrap() ^= 1;
            std::fs::write(env.romfile_path(&romfile), &cia).unwrap();
        }

        // when
        let report = checked(&mut env, &[]).await;

        // then
        assert_eq!(report.passed, usize::from(!is_damaged));
        let romfile = env.single_romfile().await;
        assert_eq!(romfile.path.contains("/Trash/"), is_damaged);
    }
}
