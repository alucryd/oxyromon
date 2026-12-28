use regex::Regex;
use std::collections::BTreeSet;
use std::fs::read_to_string;
use std::path::Path;

/// Every job the server announces over SSE has its three listeners in the web
/// UI, which otherwise neither reports it nor refreshes, as has the database
/// watcher's event, and every MCP action that changes what the page shows
/// announces itself.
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
    let watcher = read("src/server/watcher.rs");
    let listeners = read("frontend/src/sse.rs");

    // The scans below read only these files, so nothing else may announce:
    // mcp/actions.rs sends the prefixes write.rs hands it, and tests are not served.
    let scanned = [
        "src/server.rs",
        "src/mutation.rs",
        "src/mcp/write.rs",
        "src/mcp/actions.rs",
        "src/server/watcher.rs",
        "src/server/jobs.rs",
    ];
    let announce = Regex::new(r"sse_send\(|spawn_cli_action\(|\.run_action\(").unwrap();
    for entry in walkdir::WalkDir::new(root.join("src")) {
        let path = entry.unwrap().into_path();
        let relative = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if path.extension().is_none_or(|e| e != "rs")
            || relative.contains("/tests/")
            || scanned.contains(&relative.as_str())
        {
            continue;
        }
        assert!(
            !announce.is_match(&read(&relative)),
            "{relative} announces jobs this test does not scan: add it to the scans"
        );
    }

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

    for event in ["active_jobs", "job_finished"] {
        assert!(
            listeners.contains(&format!("\"{event}\"")),
            "missing {event} listener"
        );
    }

    // The watcher's events stand alone, with no started or error to go with them.
    let events = jobs(&watcher, r#"sse_send\(\s*&sse_tx,\s*"([a-z_]+)""#);
    assert!(
        !events.is_empty(),
        "watcher.rs: found no event, has the source changed shape?"
    );
    for event in events {
        assert!(
            listeners.contains(&format!("\"{event}\"")),
            "watcher.rs: frontend/src/sse.rs has no listener for {event}"
        );
    }

    assert_eq!(
        unannounced, 1,
        "only set_setting, which changes nothing the page shows, runs unannounced"
    );
}
