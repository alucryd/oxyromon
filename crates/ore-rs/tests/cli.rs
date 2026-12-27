//! `orers` writes several inputs to a store in one run when given
//! `--parity`, a new store's or an existing one's, and checks a store given
//! as an input before them or after them.

// It runs orers
#![cfg(feature = "cli")]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// A cartridge's ROM of 64 KiB, its bytes from `seed`, taken whole as a
/// SNES ROM.
fn rom(dir: &Path, name: &str, seed: u64) -> PathBuf {
    let mut state = seed;
    let bytes: Vec<u8> = (0..64 << 10)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 56) as u8
        })
        .collect();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Run orers on `inputs`, writing to the store in `dir`, with `parity` if
/// given, and fail if it has not exited within a minute, as a run waiting
/// on a lock it holds itself never does.
fn orers(dir: &Path, parity: Option<&str>, inputs: &[&Path]) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_orers"));
    command.args(["--platform", "snes"]);
    if let Some(parity) = parity {
        command.args(["--parity", parity]);
    }
    let mut child = command
        .arg("--store")
        .arg(dir.join(".ore-store"))
        .arg("-o")
        .arg(dir)
        .args(inputs)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "orers {inputs:?}: {status}");
            return;
        }
        if start.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("orers {inputs:?} still running after a minute");
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Each ROM comes back out of its thin ORE as it went in.
fn check(dir: &Path, roms: &[PathBuf]) {
    let out = dir.join("out");
    std::fs::create_dir_all(&out).unwrap();
    for rom in roms {
        let ore = rom.with_extension("ore");
        let back = out.join(rom.file_name().unwrap());
        ore_rs::decompress(&ore, &back, &mut |_| {}).unwrap();
        assert_eq!(std::fs::read(&back).unwrap(), std::fs::read(rom).unwrap());
    }
}

#[test]
fn store_with_parity_takes_several_inputs() {
    let dir = TempDir::new().unwrap();
    let store = dir.path().join(".ore-store");
    let roms: Vec<PathBuf> = (1..=4)
        .map(|seed| rom(dir.path(), &format!("{seed}.sfc"), seed))
        .collect();

    // A new store, made with the parity asked for
    let inputs: Vec<&Path> = roms.iter().map(PathBuf::as_path).collect();
    orers(dir.path(), Some("8"), &inputs[..2]);
    check(dir.path(), &roms[..2]);
    assert!(!ore_rs::set_parity(&store, 8).unwrap());

    // An existing store, set to another parity
    orers(dir.path(), Some("0"), &inputs[2..]);
    check(dir.path(), &roms);
    assert!(!ore_rs::set_parity(&store, 0).unwrap());
}

#[test]
fn store_checked_before_the_inputs_is_set_up_for_them() {
    let dir = TempDir::new().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let first = rom(&a, "1.sfc", 1);
    orers(&a, None, &[&first]);

    // Another store checked first opens no batch, so the first ROM after it
    // still makes the new store, with the parity asked for
    let roms = [rom(&b, "2.sfc", 2), rom(&b, "3.sfc", 3)];
    orers(&b, Some("4"), &[&a.join(".ore-store"), &roms[0], &roms[1]]);
    check(&b, &roms);
    assert!(!ore_rs::set_parity(&b.join(".ore-store"), 4).unwrap());
}

#[test]
fn store_checked_after_the_inputs_written_to_it() {
    let dir = TempDir::new().unwrap();
    let store = dir.path().join(".ore-store");
    let roms = [rom(dir.path(), "1.sfc", 1), rom(dir.path(), "2.sfc", 2)];

    // Checking it takes its lock, which the open batch holds until committed
    orers(dir.path(), None, &[&roms[0], &store]);
    check(dir.path(), &roms[..1]);

    // And setting its parity first, too
    orers(dir.path(), Some("2"), &[&roms[1], &store]);
    check(dir.path(), &roms);
    assert!(!ore_rs::set_parity(&store, 2).unwrap());
}

#[test]
fn info_prints_what_an_ore_records_and_fails_on_anything_else() {
    let vector = Path::new(env!("CARGO_MANIFEST_DIR")).join("spec/vectors/files.ore");
    let dir = TempDir::new().unwrap();
    let store = dir.path().join(".ore-store");
    let output = Command::new(env!("CARGO_BIN_EXE_orers"))
        .arg("--info")
        .arg("--store")
        .arg(&store)
        .arg(&vector)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .arg(dir.path())
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{printed}");
    for line in [
        "Holds       nds cartridge Vector.nds, 128.00 KiB",
        "Store       standalone",
        "File index  yes",
        "crc-32      249e4c74 (logical)",
        "Cargo.toml: not an ORE",
        &format!("{}: not an ORE", dir.path().display()),
    ] {
        assert!(printed.contains(line), "{line} not in {printed}");
    }
    // a question: no store is made, nor a folder checked as one
    assert!(!store.exists());
}

#[test]
fn an_ore_comes_back_as_its_rom_and_a_set_as_its_folder() {
    let dir = TempDir::new().unwrap();
    let set = dir.path().join("Set v1.0");
    std::fs::create_dir(&set).unwrap();
    let roms = [
        rom(dir.path(), "1.sfc", 1),
        rom(&set, "a.bin", 2),
        rom(&set, "b.bin", 3),
        rom(dir.path(), "disc", 4),
    ];
    let (ores, back) = (dir.path().join("ores"), dir.path().join("back"));
    let run = |output: &Path, inputs: &[&Path]| {
        let status = Command::new(env!("CARGO_BIN_EXE_orers"))
            .args(["--platform", "snes", "-o"])
            .arg(output)
            .args(inputs)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{inputs:?}");
    };
    for output in [&ores, &back] {
        std::fs::create_dir(output).unwrap();
    }
    run(&ores, &[&roms[0], &set, &roms[3]]);
    let made = ["1.ore", "Set v1.0.ore", "disc.ore"].map(|name| ores.join(name));
    run(&back, &[&made[0], &made[1], &made[2]]);
    // a ROM without an extension comes back as an ISO
    for (rom, path) in roms
        .iter()
        .zip(["1.sfc", "Set v1.0/a.bin", "Set v1.0/b.bin", "disc.iso"])
    {
        assert_eq!(
            std::fs::read(back.join(path)).unwrap(),
            std::fs::read(rom).unwrap()
        );
    }
}

#[test]
fn keys_that_cannot_be_read_stop_the_conversion() {
    let dir = TempDir::new().unwrap();
    let rom = rom(dir.path(), "1.sfc", 1);
    for option in ["--keys", "--switch-keys", "--vita-keys", "--3ds-keys"] {
        let output = Command::new(env!("CARGO_BIN_EXE_orers"))
            .args(["--platform", "snes", option])
            .arg(dir.path().join("missing.keys"))
            .arg(&rom)
            .output()
            .unwrap();
        assert!(!output.status.success(), "{option}");
        let printed = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        assert!(printed.contains("missing.keys: "), "{option}: {printed}");
        assert!(!rom.with_extension("ore").exists(), "{option}");
    }
}

#[test]
fn a_3ds_title_is_stored_decrypted_with_its_keys_file() {
    let dir = TempDir::new().unwrap();
    let title = dir.path().join("Title");
    std::fs::create_dir(&title).unwrap();
    test_support::ctr_title::title(&title);
    let keys = dir.path().join("aes_keys.txt");
    std::fs::write(&keys, test_support::ctr_title::KEYS).unwrap();
    let size = |name: &str, options: &[&Path]| {
        let output = dir.path().join(name);
        std::fs::create_dir(&output).unwrap();
        let status = Command::new(env!("CARGO_BIN_EXE_orers"))
            .args(options)
            .arg("-o")
            .arg(&output)
            .arg(&title)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{name}");
        std::fs::metadata(output.join("Title.ore")).unwrap().len()
    };
    // Its contents only compress once decrypted
    let kept = size("kept", &[]);
    let decrypted = size("decrypted", &[Path::new("--3ds-keys"), &keys]);
    assert!(decrypted * 3 < kept, "{decrypted} decrypted, {kept} kept");
}

#[test]
fn an_ore_is_attached_to_a_store_and_detached_again() {
    let dir = TempDir::new().unwrap();
    let [alone, thin, back] = ["alone", "thin", "back"].map(|name| dir.path().join(name));
    for folder in [&alone, &thin, &back] {
        std::fs::create_dir(folder).unwrap();
    }
    let rom = rom(dir.path(), "1.sfc", 1);
    let run = |output: &Path, extra: &[&Path], input: &Path| {
        let status = Command::new(env!("CARGO_BIN_EXE_orers"))
            .args(["--platform", "snes", "-o"])
            .arg(output)
            .args(extra)
            .arg(input)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{input:?}");
    };
    let in_store = |ore: &Path| {
        let details = ore_rs::Reader::inspect(ore).unwrap().details();
        details.store.is_some()
    };

    run(&alone, &[], &rom);
    assert!(!in_store(&alone.join("1.ore")));
    let store = dir.path().join(".ore-store");
    run(&thin, &[Path::new("--store"), &store], &alone.join("1.ore"));
    assert!(in_store(&thin.join("1.ore")));
    run(&back, &[Path::new("--detach")], &thin.join("1.ore"));
    assert!(!in_store(&back.join("1.ore")));

    // It needs its store no more
    std::fs::remove_dir_all(&store).unwrap();
    let out = dir.path().join("1.out");
    ore_rs::decompress(&back.join("1.ore"), &out, &mut |_| {}).unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&rom).unwrap());
}
