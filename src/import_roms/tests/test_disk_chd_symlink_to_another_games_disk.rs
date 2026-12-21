use super::*;

#[tokio::test]
async fn test() {
    // given two games listing one CHD, the first listed matched first, and a
    // symlink in one's folder to the other's file: whatever order the folders
    // are read in, one of these reaches the symlink first and matches it to
    // the file's place, and another reaches the file first and matches it to
    // the symlink's
    for (games, file_game) in [
        (["gamea", "gameb"], "gamea"),
        (["gamea", "gameb"], "gameb"),
        (["gameb", "gamea"], "gamea"),
        (["gameb", "gamea"], "gameb"),
    ] {
        // when, then neither replaces the other
        assert_linked_disk_chd_stays(&games, file_game).await;
    }
}
