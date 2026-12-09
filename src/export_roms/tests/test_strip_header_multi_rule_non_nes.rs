use crate::test_support::{TestEnv, rom_entry};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let payload: Vec<u8> = (0u8..=255u8).collect();
    let mut headered = vec![0u8; 128];
    headered[0x01..0x0A].copy_from_slice(b"ATARI7800");
    headered[0x64..0x6A].copy_from_slice(b"ACTUAL");
    headered.extend_from_slice(&payload);
    assert_eq!(headered.len(), 384);

    let header_xml = r#"<?xml version="1.0"?>
<detector>
  <name>Atari 7800 Header</name>
  <author>Test</author>
  <version>1.0</version>
  <rule start_offset="80">
    <data offset="01" value="415441524937383030" />
    <data offset="64" value="41435455414C" />
  </rule>
</detector>
"#;
    std::fs::write(env.tmp_directory.join("atari7800_header.xml"), header_xml).unwrap();

    let dat_xml = format!(
        "<?xml version=\"1.0\"?>\n<datafile>\n\t<header>\n\t\t<name>Atari - 7800</name>\n\t\t<description>Atari - 7800</description>\n\t\t<version>20261209</version>\n\t\t<clrmamepro header=\"atari7800_header.xml\" />\n\t</header>\n\t<game name=\"Generic Game (USA)\">\n\t\t<description>Generic Game (USA)</description>\n{}\t</game>\n</datafile>\n",
        rom_entry("Generic Game (USA).a78", &payload),
    );
    let dat_path = env.tmp_directory.join("atari7800.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let system = env.system().await;
    let rom_path = env.tmp_directory.join("Generic Game (USA) (Headered).a78");
    std::fs::write(&rom_path, &headered).unwrap();
    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        rom_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ORIGINAL",
        "--strip-header",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert_eq!(
        std::fs::read(destination.join("Generic Game (USA).a78")).unwrap(),
        payload
    );
}
