// End-to-end CLI tests driving the real compiled binary with stdin closed,
// verifying that repeated `--game-exact` runs non-interactively (outside
// `cfg!(test)`) and that combining `--game` and `--game-exact` is rejected.

use crc32fast::Hasher;
use digest::Digest;
use md5::Md5;
use sha1::Sha1;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn rom_entry(name: &str, data: &[u8]) -> String {
    let mut crc = Hasher::new();
    crc.update(data);
    let crc = format!("{:08x}", crc.finalize());
    let md5 = to_hex(&Md5::digest(data));
    let sha1 = to_hex(&Sha1::digest(data));
    format!(
        "\t\t<rom name=\"{name}\" size=\"{}\" crc=\"{crc}\" md5=\"{md5}\" sha1=\"{sha1}\" status=\"verified\" />\n",
        data.len()
    )
}

fn run_cli(data_dir: &Path, rom_dir: &Path, tmp_dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxyromon"))
        .args(args)
        .env("OXYROMON_DATA_DIRECTORY", data_dir)
        .env("OXYROMON_ROM_DIRECTORY", rom_dir)
        .env("OXYROMON_TMP_DIRECTORY", tmp_dir)
        .env("OXYROMON_LOG_LEVEL", "off")
        .stdin(Stdio::null())
        .output()
        .expect("run oxyromon binary")
}

#[test]
fn repeated_game_exact_runs_non_interactively_and_rejects_conflicts() {
    let root = tempfile::tempdir().unwrap();
    let data_dir = root.path().join("data");
    let rom_dir = root.path().join("roms");
    let tmp_dir = root.path().join("tmp");
    let export_dir = root.path().join("export");
    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::create_dir_all(&rom_dir).unwrap();
    std::fs::create_dir_all(&tmp_dir).unwrap();
    std::fs::create_dir_all(&export_dir).unwrap();

    let games: &[(&str, &[u8])] = &[
        ("Demo 100% Mix", b"cli-demo-100-percent-mix"),
        ("Demo 100X Mix", b"cli-demo-100x-mix"),
        ("Demo_A", b"cli-demo-underscore-a"),
        ("DemoXA", b"cli-demo-xa"),
    ];

    let mut xml = String::from(
        "<?xml version=\"1.0\"?>\n<datafile>\n\t<header>\n\t\t<name>System A</name>\n\t\t<description>System A</description>\n\t\t<version>20260101</version>\n\t</header>\n",
    );
    let mut rom_paths: Vec<PathBuf> = Vec::new();
    for (game_name, data) in games {
        let rom_name = format!("{game_name}.rom");
        xml.push_str(&format!(
            "\t<game name=\"{game_name}\">\n\t\t<description>{game_name}</description>\n{}\t</game>\n",
            rom_entry(&rom_name, data)
        ));
        let path = tmp_dir.join(&rom_name);
        std::fs::write(&path, data).unwrap();
        rom_paths.push(path);
    }
    xml.push_str("</datafile>\n");

    let dat_path = tmp_dir.join("System A.dat");
    std::fs::write(&dat_path, xml).unwrap();

    let out = run_cli(
        &data_dir,
        &rom_dir,
        &tmp_dir,
        &["import-dats", dat_path.to_str().unwrap()],
    );
    assert!(
        out.status.success(),
        "import-dats failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let mut import_args = vec!["import-roms"];
    let rom_strs: Vec<&str> = rom_paths.iter().map(|p| p.to_str().unwrap()).collect();
    import_args.extend(&rom_strs);
    let out = run_cli(&data_dir, &rom_dir, &tmp_dir, &import_args);
    assert!(
        out.status.success(),
        "import-roms failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Repeated --game-exact on export-roms executes both games without prompting.
    let out = run_cli(
        &data_dir,
        &rom_dir,
        &tmp_dir,
        &[
            "export-roms",
            "-f",
            "ZIP",
            "-s",
            "System A",
            "--game-exact",
            "Demo 100% Mix",
            "--game-exact",
            "Demo_A",
            "-d",
            export_dir.to_str().unwrap(),
        ],
    );
    assert!(
        out.status.success(),
        "export-roms failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut exported: Vec<String> = std::fs::read_dir(&export_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    exported.sort();
    assert_eq!(exported, ["Demo 100% Mix.zip", "Demo_A.zip"]);

    // Repeated --game-exact on convert-roms converts only the two exact titles without prompting.
    let out = run_cli(
        &data_dir,
        &rom_dir,
        &tmp_dir,
        &[
            "convert-roms",
            "-f",
            "ZIP",
            "-s",
            "System A",
            "--game-exact",
            "Demo 100% Mix",
            "--game-exact",
            "Demo_A",
        ],
    );
    assert!(
        out.status.success(),
        "convert-roms failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut rom_files: Vec<String> = std::fs::read_dir(rom_dir.join("System A"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name != "Trash")
        .collect();
    rom_files.sort();
    assert_eq!(
        rom_files,
        [
            "Demo 100% Mix.zip",
            "Demo 100X Mix.rom",
            "DemoXA.rom",
            "Demo_A.zip",
        ]
    );

    // Combining --game and --game-exact fails at argument parsing on both commands.
    for args in [
        vec![
            "convert-roms",
            "-f",
            "ZIP",
            "-s",
            "System A",
            "-g",
            "Demo%",
            "--game-exact",
            "Demo 100% Mix",
        ],
        vec![
            "export-roms",
            "-f",
            "ZIP",
            "-s",
            "System A",
            "-g",
            "Demo%",
            "--game-exact",
            "Demo 100% Mix",
            "-d",
            export_dir.to_str().unwrap(),
        ],
    ] {
        let out = run_cli(&data_dir, &rom_dir, &tmp_dir, &args);
        assert!(
            !out.status.success(),
            "expected conflict error for {args:?}"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("cannot be used with"),
            "unexpected stderr: {stderr}"
        );
    }
}
