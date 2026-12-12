use super::*;

#[test]
fn test() {
    for (path, title_id) in [
        ("app/PCSF00214/eboot.bin", Some("PCSF00214")),
        // a card of several partitions, each under its device
        ("gro0/app/PCSF00214/eboot.bin", Some("PCSF00214")),
        ("grw0/app/PCSF00214/sce_sys/param.sfo", Some("PCSF00214")),
        // the folder alone, and what lies elsewhere
        ("app/PCSF00214", None),
        ("gro0/app", None),
        ("addcont/PCSF00214/dlc.bin", None),
        ("gro0/data/app/PCSF00214/x", None),
    ] {
        assert_eq!(app_title_id(path).as_deref(), title_id, "{path}");
    }
}
