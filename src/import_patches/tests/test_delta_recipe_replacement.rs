use super::*;
use crate::alloy::tests::{alloy_env, recipe, sha1_hex, write_recipe};

/// An IPS writing `bytes` at `offset`.
fn ips(offset: u32, bytes: &[u8]) -> Vec<u8> {
    let mut patch = b"PATCH".to_vec();
    patch.extend_from_slice(&offset.to_be_bytes()[1..]);
    patch.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    patch.extend_from_slice(bytes);
    patch.extend_from_slice(b"EOF");
    patch
}

#[tokio::test]
async fn a_recipe_replacing_a_patch_rebuilds_the_deltas_after_it() {
    let (mut env, inputs, output) = alloy_env().await;
    let system = env.system().await;
    let base = find_roms_with_romfile_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|rom| rom.name == "Game (Europe).3ds")
        .unwrap();
    // the first patch has the recipe's name, so the recipe replaces it
    for (name, offset) in [("Game (Europe) (Undub)", 0x10), ("Fix", 0x20)] {
        let path = env.tmp_directory.join(format!("{name}.ips"));
        std::fs::write(&path, ips(offset, b"ABCD")).unwrap();
        env.run(&[
            "import-patches",
            path.to_str().unwrap(),
            "--rom",
            &base.id.to_string(),
        ])
        .await
        .unwrap();
    }
    let patches = find_patches_by_rom_id(&mut env.connection, base.id).await;
    let first = find_romfiles_by_parent_id(&mut env.connection, patches[0].romfile_id).await;
    let first = env.rom_directory.join(&first[0].path);
    assert!(first.is_file());
    let source_sha1 = |env: &crate::test_support::TestEnv, romfile: &Romfile| -> String {
        let delta = std::fs::read(env.rom_directory.join(&romfile.path)).unwrap();
        delta[16..36].iter().map(|b| format!("{b:02x}")).collect()
    };
    let romfile = find_romfile_by_id(&mut env.connection, base.romfile_id.unwrap()).await;
    let card = sha1_hex(&std::fs::read(env.rom_directory.join(&romfile.path)).unwrap());
    // the fix's delta applies to the first patch's output
    let second = find_romfiles_by_parent_id(&mut env.connection, patches[1].romfile_id).await;
    assert_ne!(source_sha1(&env, &second[0]), card);

    let path = write_recipe(&env, &recipe(&inputs, &output));
    env.run(&["import-patches", "--force", path.to_str().unwrap()])
        .await
        .unwrap();

    // the recipe has no delta, and the fix's now applies to the card itself
    let patches = find_patches_by_rom_id(&mut env.connection, base.id).await;
    assert_eq!(patches.len(), 2);
    assert!(
        find_romfiles_by_parent_id(&mut env.connection, patches[0].romfile_id)
            .await
            .is_empty()
    );
    assert!(!first.exists());
    let second = find_romfiles_by_parent_id(&mut env.connection, patches[1].romfile_id).await;
    assert_eq!(source_sha1(&env, &second[0]), card);
}
