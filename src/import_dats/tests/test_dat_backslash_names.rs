use super::*;
use crate::test_support::TestEnv;
use md5::{Digest, Md5};
use sha1::Sha1;

#[tokio::test]
async fn test() {
    // given a DAT from a Windows tool, its ROMs' folders separated by `\`
    let mut env = TestEnv::new().await;
    let files: [(&str, &[u8]); 2] = [
        ("TEST00001\\eboot.bin", b"eboot"),
        ("TEST00001\\sce_sys\\param.sfo", b"param"),
    ];
    let roms: String = files
        .iter()
        .map(|(name, bytes)| {
            format!(
                r#"<rom name="{name}" size="{}" crc="{:08x}" md5="{}" sha1="{}"/>"#,
                bytes.len(),
                crc32fast::hash(bytes),
                to_hex(&Md5::digest(bytes)),
                to_hex(&Sha1::digest(bytes)),
            )
        })
        .collect();
    let dat = env.tmp_directory.join("NoNpDrm.dat");
    std::fs::write(
        &dat,
        format!(
            r#"<?xml version="1.0"?>
<datafile>
	<header><name>Sony - PlayStation Vita (NoNpDrm)</name><description>Sony - PlayStation Vita (NoNpDrm)</description><version>20261206</version></header>
	<game name="Test Game (USA)"><description>Test Game (USA)</description>{roms}</game>
</datafile>
"#
        ),
    )
    .unwrap();

    // when it is imported, then its ROMs' names separate with `/`
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let mut names: Vec<String> = find_roms(&mut env.connection)
        .await
        .into_iter()
        .map(|rom| rom.name)
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["TEST00001/eboot.bin", "TEST00001/sce_sys/param.sfo"]
    );

    // and their files go in the folders the names give
    for (i, (_, bytes)) in files.iter().enumerate() {
        let path = env.tmp_directory.join(format!("file{i}"));
        std::fs::write(&path, bytes).unwrap();
        env.import_roms(&[&path]).await;
    }
    env.run(&["check-roms", "-a"]).await.unwrap();
    let mut paths: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 2);
    for (path, name) in paths
        .iter()
        .zip(["TEST00001/eboot.bin", "TEST00001/sce_sys/param.sfo"])
    {
        assert!(path.ends_with(name), "{path}");
        assert!(env.rom_directory.join(path).is_file(), "{path}");
    }
}
