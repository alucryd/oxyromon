use super::*;

fn pick(args: &[&str]) -> Result<String> {
    let args = ["export-roms", "-d", "out"].iter().chain(args);
    let matches = subcommand().try_get_matches_from(args)?;
    let (strip_header, patch) = (matches.get_flag("STRIP_HEADER"), matches.get_flag("PATCH"));
    pick_format(&matches, strip_header, patch).map(str::to_owned)
}

/// ROMs are only stripped or patched on their way to a format holding them as
/// they are.
#[test]
fn test() {
    assert_eq!(pick(&["-f", "CHD"]).unwrap(), "CHD");
    for option in ["--strip-header", "--patch"] {
        for format in STRIP_HEADER_FORMATS {
            assert_eq!(pick(&[option, "-f", format]).unwrap(), *format);
        }
        let error = pick(&[option, "-f", "CHD"]).unwrap_err().to_string();
        assert!(error.starts_with(option), "{error}");
    }
}
