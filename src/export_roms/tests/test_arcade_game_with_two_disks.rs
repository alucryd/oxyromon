use super::*;

const SYSTEM: &str = "Arcade (MAME CHD)";

/// An arcade system of a game of two disks, then one of a single disk.
async fn arcade_disks(env: &mut TestEnv) {
    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir(&staging).unwrap();
    let mut machines = String::new();
    for (game, disks) in [("onetwo", &["one", "two"][..]), ("solo", &["three"])] {
        machines.push_str(&format!(
            "<machine name=\"{game}\"><description>{game}</description>"
        ));
        for disk in disks {
            let raw = env.tmp_directory.join("disk.raw");
            let chd = staging.join(format!("{disk}.chd"));
            std::fs::write(&raw, disk.repeat(64 * 512)).unwrap();
            chd_rs::create_hd(
                &raw,
                &chd,
                512,
                4096,
                [u32::from_be_bytes(*b"zlib"), 0, 0, 0],
                None,
                None,
                &mut |_| {},
            )
            .unwrap();
            let sha1 = chd_rs::Chd::open(&chd).unwrap().info().sha1.unwrap();
            machines.push_str(&format!(
                "<disk name=\"{disk}\" sha1=\"{}\" status=\"verified\"/>",
                chd_rs::sha1_hex(&sha1)
            ));
        }
        machines.push_str("</machine>");
    }
    let dat_path = env.tmp_directory.join("arcade.dat");
    std::fs::write(
        &dat_path,
        format!(
            "<?xml version=\"1.0\"?><datafile><header><name>{SYSTEM}</name>\
             <description>{SYSTEM}</description><version>1</version><author>Test</author>\
             <url>https://example.invalid</url></header>{machines}</datafile>"
        ),
    )
    .unwrap();
    env.run(&["import-dats", "-a", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[&staging]).await;
    assert_eq!(env.romfiles().await.len(), 3);
}

#[tokio::test]
async fn test() {
    for (format, expected) in [("ZIP", "solo.zip"), ("ORIGINAL", "three.rdsk")] {
        // given
        let mut env = TestEnv::new().await;
        arcade_disks(&mut env).await;
        let destination = env.tmp_directory.join("export");
        std::fs::create_dir(&destination).unwrap();
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when
        env.run(&[
            "export-roms",
            "-s",
            SYSTEM,
            "-f",
            format,
            "-d",
            destination.to_str().unwrap(),
        ])
        .await
        .unwrap();

        // then the game of two disks is skipped, and the other exported
        let output = term.contents();
        assert!(output.contains("Multiple CHDs found"), "{output}");
        assert_eq!(
            dir_entry_names(&destination),
            HashSet::from([expected.to_owned()])
        );
    }
}
