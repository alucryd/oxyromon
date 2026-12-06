use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0x55AA_1234u32;
    let parent_prog = with_target_crc32(b"parent-prog-same-crc--", target_crc);
    let clone_sub_prog = with_target_crc32(b"cloneS-prog-same-crc--", target_crc);
    assert_eq!(parent_prog.len(), clone_sub_prog.len());
    assert_eq!(
        crc32fast::hash(&parent_prog),
        crc32fast::hash(&clone_sub_prog)
    );
    assert_ne!(parent_prog, clone_sub_prog);

    let dat_path = write_custom_merged_arcade_dat(
        &env.tmp_directory,
        "FBNeo Export Collision",
        &parent_prog,
        &clone_sub_prog,
    );
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", &parent_prog),
            ("clone_sub/prog.rom", &clone_sub_prog),
            ("clone_only.rom", CLONE_ONLY_ROM),
            ("extra.rom", CLONE_SHARED_EXTRA_ROM),
        ],
    );
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let out_original = env.tmp_directory.join("out_original");
    std::fs::create_dir_all(&out_original).unwrap();
    env.run(&[
        "export-roms",
        "-f",
        "ORIGINAL",
        "-s",
        &system.name,
        "-d",
        out_original.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert_eq!(
        std::fs::read(out_original.join("parent").join("prog.rom")).unwrap(),
        parent_prog
    );
    assert_eq!(
        std::fs::read(out_original.join("parent").join("shared.rom")).unwrap(),
        SHARED_ROM
    );
    assert_eq!(
        std::fs::read(out_original.join("clone_sub").join("prog.rom")).unwrap(),
        clone_sub_prog
    );
    assert_eq!(
        std::fs::read(out_original.join("clone_sub").join("clone_only.rom")).unwrap(),
        CLONE_ONLY_ROM
    );
    assert_eq!(
        std::fs::read(out_original.join("clone_shared").join("clone_only.rom")).unwrap(),
        CLONE_ONLY_ROM
    );
    assert_eq!(
        std::fs::read(out_original.join("clone_shared").join("extra.rom")).unwrap(),
        CLONE_SHARED_EXTRA_ROM
    );

    let out_zip = env.tmp_directory.join("out_zip");
    std::fs::create_dir_all(&out_zip).unwrap();
    env.run(&[
        "export-roms",
        "-f",
        "ZIP",
        "-s",
        &system.name,
        "-d",
        out_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(out_zip.join("parent.zip")).unwrap(),
        std::fs::read(&parent_zip).unwrap()
    );
}
