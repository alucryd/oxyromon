use super::*;
use crate::test_support::{RecordingTerm, TestEnv, dir_entry_names, snapshot};

const ISO: &[(&str, &str)] = &[("Game B.iso", "Test Game (USA).iso")];
const NSP: &[(&str, &str)] = &[("Game B.nsp", "Test Game (USA).nsp")];
const WUD: &[(&str, &str)] = &[("Game B.wud", "Test Game (USA).wud")];
const CUE_BIN: &[(&str, &str)] = &[
    (
        "Test Game (USA, Europe) (Multiple Tracks).cue",
        "Test Game (USA, Europe) (Multiple Tracks).cue",
    ),
    (
        "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
        "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
    ),
    (
        "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
        "Test Game (USA, Europe) (CUE BIN) (Track 02).bin",
    ),
];
const SYSTEM: &str = "Test System";
const ARCHIVES: &[&str] = &[SEVENZIP_EXTENSION, ZIP_EXTENSION];

/// Exports to `format`, from archives of these `extensions`, a "Game A" whose archive
/// has no entries, then one whose archive lacks its last ROM, and checks that the
/// game is skipped with one warning, nothing of it at the destination, that "Game B"
/// is exported as `exported`, and that the library is as it was.
async fn assert_skipped(
    format: &str,
    extensions: &[&str],
    game_a: &[&str],
    game_b: &[(&str, &str)],
    exported: &[&str],
) {
    let system = if format == "GDI" {
        "Sega - Dreamcast"
    } else {
        SYSTEM
    };
    for extension in extensions {
        for is_empty in [true, false] {
            // given
            let mut env =
                TestEnv::with_archive_without_rom(system, extension, game_a, game_b, is_empty)
                    .await;
            let system = env.system().await;
            let directory = env.system_directory(&system).await;
            let library = (snapshot(&directory), env.rows().await);
            let destination = env.tmp_directory.join("export");
            std::fs::create_dir(&destination).unwrap();
            let tmp_files = dir_entry_names(&env.tmp_directory);
            let (progress_bar, term) = RecordingTerm::progress_bar();
            env.progress_bar = progress_bar;

            // when
            let path = destination.to_str().unwrap();
            env.run(&["export-roms", "-s", "%", "-f", format, "-d", path])
                .await
                .unwrap();

            // then
            let output = term.contents();
            let context = format!("{extension}, empty: {is_empty}: {output}");
            let archive = directory.join(format!("Game A.{extension}"));
            let message = format!("in \"{}\", skipping", archive.display());
            assert_eq!(output.matches(&message).count(), 1, "{context}");
            let message = match is_empty {
                true => "⚠ Failed to find".to_string(),
                false => format!("⚠ Failed to find \"{}\"", game_a.last().unwrap()),
            };
            assert!(output.contains(&message), "{context}");
            let expected = exported.iter().map(|name| name.to_string()).collect();
            assert_eq!(dir_entry_names(&destination), expected, "{context}");
            assert_eq!(
                (snapshot(&directory), env.rows().await),
                library,
                "{context}"
            );
            assert_eq!(dir_entry_names(&env.tmp_directory), tmp_files, "{context}");
        }
    }
}

#[tokio::test]
async fn iso_to_chd() {
    assert_skipped("CHD", ARCHIVES, &["Game A.iso"], ISO, &["Game B.chd"]).await;
}

#[tokio::test]
async fn cue_bin_to_chd() {
    let game_a = ["Game A.cue", "Game A.bin"];
    assert_skipped("CHD", ARCHIVES, &game_a, ISO, &["Game B.chd"]).await;
}

#[tokio::test]
async fn iso_to_cso() {
    assert_skipped("CSO", ARCHIVES, &["Game A.iso"], ISO, &["Game B.cso"]).await;
}

#[tokio::test]
async fn cue_bin_to_gdi() {
    let exported = [
        "Test Game (USA, Europe) (CUE BIN) (Track 01).bin",
        "Test Game (USA, Europe) (CUE BIN) (Track 02).raw",
        "Test Game (USA, Europe) (Multiple Tracks).gdi",
    ];
    let game_a = ["Game A.cue", "Game A.bin"];
    assert_skipped("GDI", &[ZIP_EXTENSION], &game_a, CUE_BIN, &exported).await;
}

#[tokio::test]
async fn iso_to_iso() {
    assert_skipped("ISO", ARCHIVES, &["Game A.iso"], ISO, &["Game B.iso"]).await;
}

#[tokio::test]
async fn cue_bin_to_iso() {
    let game_a = ["Game A.cue", "Game A.bin"];
    assert_skipped("ISO", ARCHIVES, &game_a, ISO, &["Game B.iso"]).await;
}

#[tokio::test]
async fn nsp_to_nsz() {
    assert_skipped("NSZ", ARCHIVES, &["Game A.nsp"], NSP, &["Game B.nsz"]).await;
}

#[tokio::test]
async fn wud_to_nus() {
    assert_skipped("NUS", ARCHIVES, &["Game A.wud"], WUD, &["Game B"]).await;
}

#[tokio::test]
async fn to_original() {
    let game_a = ["Game A (Disk 1).bin", "Game A (Disk 2).bin"];
    assert_skipped("ORIGINAL", ARCHIVES, &game_a, ISO, &["Game B.iso"]).await;
}

#[tokio::test]
async fn iso_to_rvz() {
    assert_skipped("RVZ", ARCHIVES, &["Game A.iso"], ISO, &["Game B.rvz"]).await;
}

#[tokio::test]
async fn zip_to_sevenzip() {
    let game_a = ["Game A (Disk 1).bin", "Game A (Disk 2).bin"];
    assert_skipped("7Z", &[ZIP_EXTENSION], &game_a, ISO, &["Game B.7z"]).await;
}

#[tokio::test]
async fn iso_to_wbfs() {
    assert_skipped("WBFS", ARCHIVES, &["Game A.iso"], ISO, &["Game B.wbfs"]).await;
}

#[tokio::test]
async fn wud_to_wua() {
    assert_skipped("WUA", ARCHIVES, &["Game A.wud"], WUD, &["Game B.wua"]).await;
}

#[tokio::test]
async fn wud_to_wux() {
    assert_skipped("WUX", ARCHIVES, &["Game A.wud"], WUD, &["Game B.wux"]).await;
}

#[tokio::test]
async fn sevenzip_to_zip() {
    let game_a = ["Game A (Disk 1).bin", "Game A (Disk 2).bin"];
    assert_skipped("ZIP", &[SEVENZIP_EXTENSION], &game_a, ISO, &["Game B.zip"]).await;
}

#[tokio::test]
async fn iso_to_zso() {
    assert_skipped("ZSO", ARCHIVES, &["Game A.iso"], ISO, &["Game B.zso"]).await;
}
