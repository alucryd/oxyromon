use super::*;
use crate::test_support::{TestEnv, chd_sha1, logiqx_dat};

/// The seeds of the GDI set of "Game A" and of the one whose CHD is the disk it
/// lists too.
const SET: u8 = 61;
const OTHER_SET: u8 = 62;

/// Makes the files of a GDI set from a seed.
type MakeSet = fn(u8) -> [(&'static str, Vec<u8>); 4];

/// A [`gdi_only_set`] with a gap between tracks 1 and 2, which a CUE/BIN
/// extraction of its CHD gives back too.
fn cue_bin_too_set(seed: u8) -> [(&'static str, Vec<u8>); 4] {
    let mut files = gdi_only_set(seed);
    files[1].1.truncate(16 * 2048);
    files
}

/// A DAT whose "Game A" lists a GDI set and, as a disk, the CHD of the set made
/// from `disk_seed`, imported, then the CHDs of the sets made from `seeds`, in
/// that order, imported with `-t`. `make_set` makes the sets. Returns the
/// environment, the game's CHD and the paths the CHDs were imported from.
async fn import(
    make_set: MakeSet,
    disk_seed: u8,
    seeds: &[u8],
) -> (TestEnv, PathBuf, Vec<PathBuf>) {
    let mut env = TestEnv::new().await;
    let mut paths = vec![];
    for (index, seed) in seeds.iter().enumerate() {
        paths.push(gdi_only_chd(&env, &make_set(*seed), &format!("dump {index}")).await);
    }
    let disk_index = seeds.iter().position(|seed| *seed == disk_seed).unwrap();
    let sha1 = chd_sha1(&paths[disk_index]).await;
    let files = make_set(SET);
    let roms = files
        .each_ref()
        .map(|(name, bytes)| (*name, bytes.as_slice()));
    let dat = logiqx_dat("Sega - Dreamcast", &[("Game A", roms.as_slice())]).replace(
        "\t</game>\n",
        &format!("\t\t<disk name=\"cdrom\" sha1=\"{sha1}\" status=\"verified\" />\n\t</game>\n"),
    );
    let dat_path = env.tmp_directory.join("Sega - Dreamcast.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    for path in &paths {
        env.run(&["import-roms", "-t", "-u", "skip", path.to_str().unwrap()])
            .await
            .unwrap();
    }
    let system = env.system().await;
    let chd_path = env.system_directory(&system).await.join("Game A.chd");
    (env, chd_path, paths)
}

/// Checks that `chd_path` is the only file imported, that it holds the ROMs
/// `names`, and that the CHD at `left_path` stayed there.
async fn assert_first_kept(
    env: &mut TestEnv,
    chd_path: &Path,
    left_path: &Path,
    sha1: &str,
    names: &[&str],
) {
    let romfile = env.single_romfile().await;
    assert_eq!(env.romfile_path(&romfile), chd_path);
    assert_eq!(chd_sha1(chd_path).await, sha1);
    assert!(left_path.is_file());
    assert_ne!(chd_sha1(left_path).await, sha1);
    let roms = find_roms_by_romfile_id(&mut env.connection, romfile.id).await;
    let linked: Vec<&str> = roms.iter().map(|rom| rom.name.as_str()).collect();
    assert_eq!(linked, names);
}

/// Checks that the CHD of a set made by `make_set` does not replace the disk's,
/// which has its place.
async fn assert_disk_kept(make_set: MakeSet) {
    // given, when
    let (mut env, chd_path, paths) = import(make_set, OTHER_SET, &[OTHER_SET, SET]).await;

    // then
    let other = gdi_only_chd(&env, &make_set(OTHER_SET), "other").await;
    let sha1 = chd_sha1(&other).await;
    assert_first_kept(&mut env, &chd_path, &paths[1], &sha1, &["cdrom"]).await;
}

#[tokio::test]
async fn test_after_the_disk() {
    assert_disk_kept(gdi_only_set).await;
}

#[tokio::test]
async fn test_after_the_disk_matched_as_cue_bin() {
    assert_disk_kept(cue_bin_too_set).await;
}

#[tokio::test]
async fn test_before_the_disk() {
    // given, when
    let (mut env, chd_path, paths) = import(gdi_only_set, OTHER_SET, &[SET, OTHER_SET]).await;

    // then the disk's CHD does not replace the set's, which has its place
    let set = gdi_only_chd(&env, &gdi_only_set(SET), "set").await;
    let sha1 = chd_sha1(&set).await;
    let tracks = ["track01.iso", "track02.raw", "track03.iso"];
    assert_first_kept(&mut env, &chd_path, &paths[1], &sha1, &tracks).await;
}

#[tokio::test]
async fn test_one_chd_for_both() {
    // given, when a second copy of the disk's CHD, which holds the set too, is imported
    let (mut env, chd_path, paths) = import(gdi_only_set, SET, &[SET, SET]).await;

    // then it is both the disk's and the tracks'
    assert!(paths.iter().all(|path| !path.exists()));
    let romfile = env.single_romfile().await;
    assert_eq!(env.romfile_path(&romfile), chd_path);
    assert!(chd_path.is_file());
    let roms = find_roms_by_romfile_id(&mut env.connection, romfile.id).await;
    assert_eq!(roms.len(), 4);
}
