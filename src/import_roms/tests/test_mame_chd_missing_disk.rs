use super::*;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given a MAME DAT, one of its games with two disks
    let mut env = TestEnv::new().await;
    let gamea_chd = "Test Game (USA, Europe) (ISO).chd";
    let gameb_chd = "Test Game (USA, Europe) (RDSK).chd";
    let gamea_sha1 = chd_sha1(&env.fixture_source(gamea_chd)).await;
    let gameb_sha1 = chd_sha1(&env.fixture_source(gameb_chd)).await;
    env.import_mame_disk_dat(
        "Test System (MAME)",
        &[
            (
                "gamea",
                None,
                &[
                    ("held", &gamea_sha1),
                    ("missing", "0000000000000000000000000000000000000001"),
                ],
            ),
            ("gameb", None, &[("gamebdisk", &gameb_sha1)]),
        ],
    )
    .await;

    // when one of the two is imported, then another game, which computes the
    // completion of the first again
    for fixture in [gamea_chd, gameb_chd] {
        let chd_path = env.fixture(fixture).await;
        env.import_roms(&[&chd_path]).await;
    }

    // then the other disk is missing, with no empty file in its place
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let held_path = system_directory.join("gamea").join("held.chd");
    let files: Vec<PathBuf> = std::fs::read_dir(system_directory.join("gamea"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files, [held_path.as_path()]);
    let mut paths: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            env.stored_path(&held_path),
            env.stored_path(&system_directory.join("gameb").join("gamebdisk.chd")),
        ]
    );
    let game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|game| game.name == "gamea")
        .unwrap();
    assert_eq!(game.completion, Completion::Partial as i64);
}
