use super::strip_header_support::*;
use crate::test_support::{RecordingTerm, TestEnv, rom_entry};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let payload = payload_bytes();

    let header_xml = r#"<?xml version="1.0"?>
<detector>
  <name>Zero Header</name>
  <author>Test</author>
  <version>1.0</version>
  <rule start_offset="0">
    <data offset="0" value="4E4553" />
  </rule>
</detector>
"#;
    std::fs::write(env.tmp_directory.join("zero_header.xml"), header_xml).unwrap();

    let dat_xml = format!(
        "<?xml version=\"1.0\"?>\n<datafile>\n\t<header>\n\t\t<name>Zero Header System</name>\n\t\t<description>Zero Header System</description>\n\t\t<version>20261209</version>\n\t\t<clrmamepro header=\"zero_header.xml\" />\n\t</header>\n\t<game name=\"Zero Game (USA)\">\n\t\t<description>Zero Game (USA)</description>\n{}\t</game>\n</datafile>\n",
        rom_entry("Zero Game (USA).nes", &payload),
    );
    let dat_path = env.tmp_directory.join("zero_header.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let system = env.system().await;
    let rom_path = env.tmp_directory.join("Zero Game (USA).nes");
    std::fs::write(&rom_path, &payload).unwrap();
    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        rom_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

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

    assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 0);
    assert!(
        term.contents().contains("has no header defined, skipping"),
        "{}",
        term.contents()
    );
}
