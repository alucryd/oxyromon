use super::*;

#[test]
fn test() {
    // Sony's own titles and others' each have a prefix per region
    for (title_id, region) in [
        ("PCSA00017", Some("USA")),
        ("PCSE00120", Some("USA")),
        ("PCSB00245", Some("Europe")),
        ("PCSF00214", Some("Europe")),
        ("PCSC00001", Some("Japan")),
        ("PCSG00102", Some("Japan")),
        ("PCSD00006", Some("Asia")),
        ("PCSH00021", Some("Asia")),
        // a prefix of no region, and too short an ID
        ("TEST00001", None),
        ("PCS", None),
    ] {
        assert_eq!(title_id_region(title_id), region, "{title_id}");
    }
}
