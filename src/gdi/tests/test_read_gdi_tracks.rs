use super::*;

/// The names of the tracks `sheet` lists.
fn names(sheet: &str) -> Vec<String> {
    let tracks = read_gdi_tracks(sheet).unwrap();
    tracks.into_iter().map(|track| track.name).collect()
}

#[test]
fn test_order_of_the_numbers() {
    let sheet = "\
3

3 45000 4 2048 track03.iso 0
1 0 4 2352 track01.bin 0

2 450 0 2352 \"track 02.raw\" 0
";
    assert_eq!(names(sheet), ["track01.bin", "track 02.raw", "track03.iso"]);
}

#[test]
fn test_either_quote_around_the_other() {
    let sheet = "\
2
1 0 4 2352 'track \"01\".bin' 0
2 450 0 2352 \"track '02'.raw\" 0
";
    assert_eq!(names(sheet), ["track \"01\".bin", "track '02'.raw"]);
}

#[test]
fn test_crlf_and_tabs() {
    let sheet = "2\r\n1\t0\t4\t2352\ttrack01.bin\t0\r\n2\t450\t0\t2352\t\"track 02.raw\"\t0\r\n";
    assert_eq!(names(sheet), ["track01.bin", "track 02.raw"]);
}

#[test]
fn test_unreadable() {
    for (label, sheet) in [
        ("non-numeric number", "1\none 0 4 2352 track01.bin 0\n"),
        ("unclosed quote", "1\n1 0 4 2352 \"track01.bin 0\n"),
        ("non-numeric sector", "1\n1 x 4 2352 track01.bin 0\n"),
        ("too few fields", "1\n1 0 4 2352 track01.bin\n"),
        ("too many fields", "1\n1 0 4 2352 track 01.bin 0\n"),
    ] {
        assert!(read_gdi_tracks(sheet).is_none(), "{label}");
    }
}
