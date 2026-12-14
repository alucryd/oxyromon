use crate::test_support::TestEnv;
use std::path::{Path, PathBuf};

pub const PATCHES_DAT: &str = "Test System (20240908) (Patches).dat";
pub const ROM: &str = "Test Game (USA, Europe).rom";
pub const BPS: &str = "Test Game (USA, Europe).bps";
pub const XDELTA: &str = "Test Game (USA, Europe).xdelta";
pub const PATCHED: &str = "Test Game (USA, Europe) (patched).rom";

/// An IPS writing `byte` at `offset`: it records no source, so it applies to
/// anything, here after another patch.
pub fn write_ips(directory: &Path, name: &str, offset: u8, byte: u8) -> PathBuf {
    let path = directory.join(name);
    let mut ips = b"PATCH".to_vec();
    ips.extend_from_slice(&[0, 0, offset, 0, 1, byte]);
    ips.extend_from_slice(b"EOF");
    std::fs::write(&path, ips).unwrap();
    path
}

pub async fn import_patch(env: &mut TestEnv, rom_id: i64, patch: &Path) {
    env.run(&[
        "import-patches",
        patch.to_str().unwrap(),
        "--rom",
        &rom_id.to_string(),
        "--force",
    ])
    .await
    .unwrap();
}

/// Imports the patches DAT's one ROM, returning its system name and ROM id.
pub async fn import_rom(env: &mut TestEnv) -> (String, i64) {
    let path = env.fixture(ROM).await;
    env.import_roms(&[&path]).await;
    let system = env.system().await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id;
    (system.name, rom_id)
}

pub async fn export(env: &mut TestEnv, system: &str, format: &str, name: &str) -> PathBuf {
    let destination = env.tmp_directory.join(name);
    std::fs::create_dir_all(&destination).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        system,
        "-f",
        format,
        "--patch",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();
    destination
}
