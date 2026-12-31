use super::{checked, library_with_cia, synthetic_bytes, synthetic_cia};

/// Of two contents with the same bytes, each is checked: a sound one does not
/// stand for the damaged one.
#[tokio::test]
async fn test() {
    for is_damaged in [false, true] {
        // given
        let content = synthetic_bytes(0x400, 3, 1);
        let (cia, tmd) = synthetic_cia(&[&content, &content]);
        let roms: [(&str, &[u8]); 3] = [
            ("00000000", &content),
            ("00000001", &content),
            ("tmd.0", &tmd),
        ];
        let mut env = library_with_cia(&roms, &cia).await;
        let system = env.system().await;
        assert_eq!(env.roms_with_romfiles(&system).await.len(), 3);
        if is_damaged {
            let romfile = env.single_romfile().await;
            let mut bytes = cia;
            *bytes.last_mut().unwrap() ^= 1;
            std::fs::write(env.romfile_path(&romfile), bytes).unwrap();
        }

        // when
        let report = checked(&mut env, &[]).await;

        // then
        assert_eq!(report.passed, usize::from(!is_damaged));
        let romfile = env.single_romfile().await;
        assert_eq!(romfile.path.contains("/Trash/"), is_damaged);
    }
}
