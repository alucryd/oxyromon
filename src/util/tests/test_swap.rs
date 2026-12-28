use super::*;
use crate::test_support::dir_entry_names;
use std::fs::{read, write};

/// A directory with an `old` file, and a `new` one staged in it.
fn directory() -> (TempDir, TempPath) {
    let directory = TempDir::new().unwrap();
    write(directory.path().join("old"), "old").unwrap();
    let staged = create_part_file(directory.path()).unwrap().into_temp_path();
    write(&staged, "new").unwrap();
    (directory, staged)
}

fn assert_holds(directory: &TempDir, name: &str, content: &str) {
    assert_eq!(dir_entry_names(directory.path()), [name.to_owned()].into());
    assert_eq!(
        read(directory.path().join(name)).unwrap(),
        content.as_bytes()
    );
}

#[test]
fn kept_or_put_back() {
    for name in ["old", "other"] {
        for keep in [true, false] {
            let (directory, staged) = directory();
            let mut swap = Swap::default();
            swap.set_aside(&directory.path().join("missing"), directory.path())
                .unwrap();
            swap.set_aside(&directory.path().join("old"), directory.path())
                .unwrap();
            swap.place(staged, &directory.path().join(name)).unwrap();
            assert_eq!(read(directory.path().join(name)).unwrap(), b"new");
            if keep {
                swap.keep(&ProgressBar::hidden());
                assert_holds(&directory, name, "new");
            } else {
                drop(swap);
                assert_holds(&directory, "old", "old");
            }
        }
    }
}

#[test]
fn a_file_that_cannot_be_placed() {
    let (directory, staged) = directory();
    let mut swap = Swap::default();
    swap.set_aside(&directory.path().join("old"), directory.path())
        .unwrap();
    let taken = directory.path().join("taken");
    std::fs::create_dir(&taken).unwrap();
    assert!(swap.place(staged, &taken).is_err());
    std::fs::remove_dir(taken).unwrap();
    drop(swap);
    assert_holds(&directory, "old", "old");
}

#[test]
fn a_file_is_never_overwritten() {
    let (directory, staged) = directory();
    let mut swap = Swap::default();
    let error = swap.place(staged, &directory.path().join("old"));
    assert!(error.unwrap_err().to_string().contains("already exists"));
    drop(swap);
    assert_holds(&directory, "old", "old");
}

/// The file set aside is left under its private name, not lost.
#[test]
fn a_file_that_cannot_be_put_back() {
    let (directory, _staged) = directory();
    let old = directory.path().join("old");
    let mut swap = Swap::default();
    swap.set_aside(&old, directory.path()).unwrap();
    std::fs::create_dir(&old).unwrap();
    drop(swap);
    let contents = std::fs::read_dir(directory.path())
        .unwrap()
        .filter_map(|entry| read(entry.unwrap().path()).ok());
    assert!(contents.into_iter().any(|content| content == b"old"));
}

/// A file takes the place of a folder, or a folder that of a file, and back.
#[test]
fn a_folder_and_a_file_of_one_name() {
    let (directory, staged) = directory();
    let root = directory.path();
    let mut swap = Swap::default();
    swap.set_aside(&root.join("old"), root).unwrap();
    swap.place(staged, &root.join("old/deeper/new")).unwrap();
    assert_eq!(read(root.join("old/deeper/new")).unwrap(), b"new");
    drop(swap);
    assert_holds(&directory, "old", "old");

    std::fs::remove_file(root.join("old")).unwrap();
    std::fs::create_dir(root.join("old")).unwrap();
    std::fs::create_dir(root.join("old/empty")).unwrap();
    let mut permissions = std::fs::metadata(root.join("old/empty"))
        .unwrap()
        .permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(root.join("old/empty"), permissions.clone()).unwrap();
    write(root.join("old/file"), "old").unwrap();
    let staged = create_part_file(root).unwrap().into_temp_path();
    let mut swap = Swap::default();
    swap.set_aside(&root.join("old/file"), root).unwrap();
    swap.remove_directory(&root.join("old/empty")).unwrap();
    swap.remove_directory(&root.join("old")).unwrap();
    swap.place(staged, &root.join("old")).unwrap();
    assert!(root.join("old").is_file());
    drop(swap);
    assert_eq!(dir_entry_names(root), ["old".to_owned()].into());
    assert_eq!(read(root.join("old/file")).unwrap(), b"old");
    let restored = std::fs::metadata(root.join("old/empty")).unwrap();
    assert_eq!(restored.permissions(), permissions);
}
