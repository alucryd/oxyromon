use super::*;

#[test]
fn parse_gdi_tracks_valid_out_of_order_and_quoted() {
    let content = "\
3

3 45000 4 2048 track03.iso 0
1 0 4 2352 track01.bin 0

2 450 0 2352 \"track 02.raw\" 0
";
    let tracks = parse_gdi_tracks(content).unwrap();
    assert_eq!(tracks, vec!["track01.bin", "track 02.raw", "track03.iso"]);
}

#[test]
fn parse_gdi_tracks_supports_crlf_and_tabs() {
    let content = "2\r\n1\t0\t4\t2352\ttrack01.bin\t0\r\n2\t450\t0\t2352\t\"track 02.raw\"\t0\r\n";
    let tracks = parse_gdi_tracks(content).unwrap();
    assert_eq!(tracks, vec!["track01.bin", "track 02.raw"]);
}

#[test]
fn parse_gdi_tracks_supports_the_sector_sizes_of_chd_rs() {
    let content = "\
4
1 0 4 2352 track01.bin 0
2 450 4 2048 track02.iso 0
3 45000 0 2352 track03.raw 0
4 46000 0 2448 track04.raw 0
";
    let tracks = parse_gdi_tracks(content).unwrap();
    assert_eq!(
        tracks,
        vec!["track01.bin", "track02.iso", "track03.raw", "track04.raw"]
    );
}

#[test]
fn parse_gdi_tracks_errors() {
    let cases = [
        ("blank", ""),
        ("whitespace only", "   \n  \n"),
        ("track count zero", "0\n"),
        (
            "non-numeric track count",
            "three\n1 0 4 2352 track01.bin 0\n",
        ),
        ("too many tracks", "101\n"),
        (
            "missing track number",
            "3\n1 0 4 2352 track01.bin 0\n3 45000 4 2048 track03.iso 0\n",
        ),
        (
            "duplicate track number",
            "2\n1 0 4 2352 track01.bin 0\n1 450 0 2352 track02.raw 0\n",
        ),
        ("track number zero", "1\n0 0 4 2352 track01.bin 0\n"),
        (
            "track number above count",
            "2\n1 0 4 2352 track01.bin 0\n3 450 0 2352 track03.raw 0\n",
        ),
        ("unclosed double quote", "1\n1 0 4 2352 \"track 01.raw 0\n"),
        ("too few fields", "1\n1 0 4 2352 track01.bin\n"),
        ("too many fields", "1\n1 0 4 2352 track01.bin 0 extra\n"),
        ("empty quoted filename", "1\n1 0 4 2352 \"\" 0\n"),
        ("data sector size", "1\n1 0 4 2336 track01.bin 0\n"),
        ("audio sector size zero", "1\n1 0 0 0 track01.raw 0\n"),
        ("track type", "1\n1 0 1 2352 track01.bin 0\n"),
        ("non-numeric track type", "1\n1 0 data 2352 track01.bin 0\n"),
        ("non-numeric sector size", "1\n1 0 4 2352b track01.bin 0\n"),
    ];

    for (label, content) in cases {
        assert!(
            parse_gdi_tracks(content).is_err(),
            "expected error for case: {label}"
        );
    }
}
