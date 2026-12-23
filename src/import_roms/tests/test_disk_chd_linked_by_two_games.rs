use super::*;

#[tokio::test]
async fn test() {
    // given three games listing one CHD, the first listed matched first, the
    // file in the last one's folder and a symlink to it in each other's. When
    // the folders are read in the order first, last, second, the first symlink
    // is imported in its own place, then the file is matched to the second
    // symlink's, and moving it there would leave the first leading nowhere.
    // Whatever order they are read in, it is that one in one of these
    for games in [
        ["gamea", "gameb", "gamec"],
        ["gamea", "gamec", "gameb"],
        ["gameb", "gamea", "gamec"],
        ["gameb", "gamec", "gamea"],
        ["gamec", "gamea", "gameb"],
        ["gamec", "gameb", "gamea"],
    ] {
        // when, then
        assert_linked_disk_chd_stays(&games, games[2]).await;
    }
}
