use super::*;
use crate::test_support::write_zip;

const P: &[u8] = b"The archive's first ROM";
const Q: &[u8] = b"The archive's second ROM";
const R: &[u8] = b"The loose game's ROM";

/// Writes a ZIP of `roms` at `name`, imports it, and returns its bytes.
async fn import_zip(env: &mut TestEnv, name: &str, roms: &[NamedFile<'_>]) -> Vec<u8> {
    let path = env.tmp_directory.join(name);
    write_zip(&path, roms, zip::CompressionMethod::Stored);
    let data = std::fs::read(&path).unwrap();
    env.import_roms(&[&path]).await;
    data
}

/// Imports a loose file `name` of these bytes.
async fn import_loose(env: &mut TestEnv, name: &str, data: &[u8]) {
    let path = env.tmp_directory.join(name);
    std::fs::write(&path, data).unwrap();
    env.import_roms(&[&path]).await;
}

/// The entries of the archive `name` of the library.
async fn entries(env: &mut TestEnv, name: &str) -> BTreeMap<String, Vec<u8>> {
    let system = env.system().await;
    let path = env.system_directory(&system).await.join(name);
    let mut archive = ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut entry = archive.by_index(index).unwrap();
            let mut data = vec![];
            io::Read::read_to_end(&mut entry, &mut data).unwrap();
            (entry.name().unwrap().into_owned(), data)
        })
        .collect()
}

#[tokio::test]
async fn two_archives() {
    for is_reversed in [false, true] {
        // given two games of two ROMs, each in an archive
        let mut env = TestEnv::new().await;
        let old: [GameRoms<'_>; 2] = [
            ("A", &[("a1.rom", P), ("a2.rom", Q)]),
            ("B", &[("b1.rom", R), ("b2.rom", b"more")]),
        ];
        env.import_games_dat("Test System", "20260101", &old).await;
        for (name, roms) in &old {
            import_zip(&mut env, &format!("{name}.zip"), roms).await;
        }

        // when
        let new: [GameRoms<'_>; 2] = [
            ("A", &[("a1.rom", R), ("a2.rom", b"more")]),
            ("B", &[("b1.rom", P), ("b2.rom", Q)]),
        ];
        update_games(&mut env, &new, is_reversed).await;

        // then each is renamed, its entries with it
        for (name, roms) in &new {
            let expected = roms.iter();
            let expected: BTreeMap<String, Vec<u8>> = expected
                .map(|(name, data)| ((*name).to_owned(), data.to_vec()))
                .collect();
            assert_eq!(entries(&mut env, &format!("{name}.zip")).await, expected);
        }
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        let files = ["A.zip", "B.zip"].map(|name| std::fs::read(directory.join(name)).unwrap());
        assert_complete(&mut env, &[("A.zip", &files[0]), ("B.zip", &files[1])]).await;
    }
}

/// An archive split between two games, one of its ROMs taking the place of a loose
/// one. Moved first, it waits in the trash, and stays there with a row once the
/// rest is extracted. Moved last, it is extracted at once, and stays where it was.
#[tokio::test]
async fn with_a_loose_game() {
    for is_reversed in [false, true] {
        // given
        let mut env = TestEnv::new().await;
        let old: [GameRoms<'_>; 2] = [
            ("A", &[("a1.rom", P), ("a2.rom", Q)]),
            ("B", &[("b.rom", R)]),
        ];
        env.import_games_dat("Test System", "20260101", &old).await;
        let archive = import_zip(&mut env, "A.zip", old[0].1).await;
        import_loose(&mut env, "b.rom", R).await;

        // when
        let new: [GameRoms<'_>; 3] = [
            ("C", &[("c.rom", Q)]),
            ("B", &[("b.rom", P)]),
            ("A", &[("a1.rom", R)]),
        ];
        update_games(&mut env, &new, is_reversed).await;

        // then
        for game in find_games(&mut env.connection).await {
            assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
        }
        let mut tracked: Vec<NamedFile<'_>> = vec![("a1.rom", R), ("b.rom", P), ("c.rom", Q)];
        let mut untracked: Vec<NamedFile<'_>> = vec![];
        if is_reversed {
            tracked.push(("Trash/A.zip", &archive));
        } else {
            untracked.push(("A.zip", &archive));
        }
        assert_files(&mut env, &tracked, &untracked).await;
    }
}
