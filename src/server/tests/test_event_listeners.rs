use regex::Regex;
use std::collections::BTreeSet;
use std::fs::read_to_string;
use std::path::Path;

/// Every job the server announces over SSE has its three listeners in the web
/// UI, which otherwise neither reports it nor refreshes, and every MCP action
/// that changes what the page shows announces itself.
#[test]
fn test() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read =
        |path: &str| read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    let calls =
        |source: &str, pattern: &str| Regex::new(pattern).unwrap().find_iter(source).count();
    let jobs = |source: &str, pattern: &str| -> BTreeSet<String> {
        Regex::new(pattern)
            .unwrap()
            .captures_iter(source)
            .map(|captures| captures[1].to_string())
            .collect()
    };

    let server = read("src/server.rs");
    let mutation = read("src/mutation.rs");
    let mcp = read("src/mcp/write.rs");
    let listeners = read("frontend/src/sse.rs");

    let literal = r#""([a-z_]+)_complete""#;
    let spawn_call = r#"spawn_cli_action\(\s*pool,\s*sse_tx,\s*"([a-z_]+)""#;
    let run_call = r#"Some\("([a-z_]+)"\),\s*ctx\.peer\.clone\(\)"#;
    let unannounced = calls(&mcp, r"None,\s*ctx\.peer\.clone\(\)");

    // A call written another way would be left out of the scans below without
    // a word, so each has to account for every call there is.
    assert_eq!(
        calls(&mutation, spawn_call),
        calls(&mutation, r"spawn_cli_action\(") - calls(&mutation, r"fn spawn_cli_action\("),
        "a spawn_cli_action call is not written as the scan expects"
    );
    assert_eq!(
        calls(&mcp, run_call) + unannounced,
        calls(&mcp, r"\.run_action\("),
        "a run_action call is not written as the scan expects"
    );

    for (scan, announced) in [
        ("server.rs literals", jobs(&server, literal)),
        ("mutation.rs literals", jobs(&mutation, literal)),
        ("spawn_cli_action calls", jobs(&mutation, spawn_call)),
        ("run_action calls", jobs(&mcp, run_call)),
    ] {
        assert!(
            !announced.is_empty(),
            "{scan}: found no job, has the source changed shape?"
        );
        for job in announced {
            for outcome in ["started", "complete", "error"] {
                assert!(
                    listeners.contains(&format!("\"{job}_{outcome}\"")),
                    "{scan}: frontend/src/sse.rs has no listener for {job}_{outcome}"
                );
            }
        }
    }

    assert_eq!(
        unannounced, 1,
        "only set_setting, which changes nothing the page shows, runs unannounced"
    );
}
