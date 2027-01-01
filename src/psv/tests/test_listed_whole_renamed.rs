use super::*;

const SYSTEM: &str = "Sony - PlayStation Vita (VCI)";

/// When a DAT update renames the game of a dump that it lists whole, the dump
/// or its ORE follows it.
#[tokio::test]
async fn test() {
    for (extension, magic) in [("psv", b"PSV\0"), ("vci", b"VCI\0")] {
        for is_ore in [false, true] {
            // given
            let mut env = TestEnv::new().await;
            let bytes = vita::psv(&vita::card().img, magic);
            let old = format!("Old.{extension}");
            env.import_games_dat(SYSTEM, "20260101", &[("Old", &[(&old, &bytes)])])
                .await;
            let dump = stage(&env, &format!("dump.{extension}"), &bytes);
            env.run(&["import-roms", "--as-is", dump.to_str().unwrap()])
                .await
                .unwrap();
            if is_ore {
                env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
            }

            // when
            let new = format!("New.{extension}");
            env.import_games_dat(SYSTEM, "20260102", &[("New", &[(&new, &bytes)])])
                .await;

            // then
            let romfile = env.single_romfile().await;
            let new = if is_ore { "New.ore" } else { &new };
            assert!(
                romfile.path.ends_with(&format!("/{new}")),
                "{}",
                romfile.path
            );
            assert!(!romfile.path.contains("/Trash/"), "{}", romfile.path);
            let system = env.system().await;
            assert_eq!(env.roms_with_romfiles(&system).await.len(), 1, "{new}");
        }
    }
}
