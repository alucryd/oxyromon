use crate::test_support::{RecordingTerm, TestEnv};

/// A CD the DAT lists no cue sheet for, a hard disk, and last a DVD: games
/// export in the order of their ROMs' names.
const CHD_DAT: &str = r#"<?xml version="1.0"?>
<datafile>
	<header>
		<name>Test System</name>
		<description>Test System</description>
		<version>20261222</version>
	</header>
	<game name="Test Game 1 (USA) (CD)">
		<description>Test Game 1 (USA) (CD)</description>
		<rom name="Test Game 1 (USA) (CD).bin" size="20309520" crc="9fe63aa2" md5="d4b799c30a4e1939fd02686c4deb8ab8" sha1="c19c6189ffc93a266d13b25e72368037b4a6ad1e" />
	</game>
	<game name="Test Game 2 (USA) (HD)">
		<description>Test Game 2 (USA) (HD)</description>
		<rom name="Test Game 2 (USA) (HD).rdsk" size="40960000" crc="da0de5b5" md5="2e4c9dd839cd3804713138ea1bad2236" sha1="55ac36114df79ad9711799eca66d352c8cd64af0" />
	</game>
	<game name="Test Game 3 (USA) (DVD)">
		<description>Test Game 3 (USA) (DVD)</description>
		<rom name="Test Game 3 (USA) (DVD).iso" size="358400" crc="68b66ab6" md5="08b3b81e017d1c562c3252598aff275c" sha1="762a227d4d157c20e671b53041741ba6c22c552b" />
	</game>
</datafile>
"#;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(&dat_path, CHD_DAT).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let cd_path = env
        .fixture("Test Game (USA, Europe) (Single Track).chd")
        .await;
    let hd_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    let dvd_path = env.fixture("Test Game (USA, Europe) (ISO).chd").await;
    env.import_roms(&[&cd_path, &hd_path, &dvd_path]).await;
    assert_eq!(env.romfiles().await.len(), 3);

    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir(&destination).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&[
        "export-roms",
        "--system",
        "Test System",
        "--format",
        "ISO",
        "--directory",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    let exported: Vec<String> = std::fs::read_dir(&destination)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(exported, ["Test Game 3 (USA) (DVD).iso"]);
    assert!(term.contents().contains("No CUE file found"));
}
