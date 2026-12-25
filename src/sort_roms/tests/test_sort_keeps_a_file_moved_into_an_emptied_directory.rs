use super::*;
use std::future::poll_fn;
use std::pin::pin;
use std::sync::{Arc, Mutex};

/// Another run moves a file into the directory the sort has just emptied, once
/// the sort has looked into it and before it deletes it. File operations run on
/// a thread of their own: with a single one, held while the sort's code runs,
/// the other file is there for each operation and gone for each look.
#[test]
fn test() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        // given
        let (mut env, _term) = library(&[("Alpha (USA)", "a", "Old/1.rom")]).await;
        let system = env.system().await;
        let old = env.system_directory(&system).await.join("Old");
        let other = old.join("other.rom");
        let is_emptied = || old.read_dir().is_ok_and(|mut files| files.next().is_none());

        // when
        let file_thread = Arc::new(Mutex::new(()));
        let mut is_there = false;
        let mut is_lost = false;
        let mut sort = pin!(env.run(&["sort-roms", "-a", "-y"]));
        let result = poll_fn(|context| {
            let held = file_thread.lock().unwrap();
            let file_thread = Arc::clone(&file_thread);
            tokio::task::spawn_blocking(move || drop(file_thread.lock()));
            is_lost |= is_there && std::fs::remove_file(&other).is_err();
            let poll = sort.as_mut().poll(context);
            is_there = is_emptied() && std::fs::write(&other, b"other").is_ok();
            drop(held);
            poll
        })
        .await;

        // then
        result.unwrap();
        assert!(!is_lost);
        assert!(is_there);
    });
}
