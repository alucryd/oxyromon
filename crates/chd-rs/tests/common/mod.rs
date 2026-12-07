//! Running `chdman` and `chdrs` from the tests, never for ever.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Far past any run the tests make, debug builds included.
const LIMIT: Duration = Duration::from_secs(120);

/// How many times a `chdman` run past [`LIMIT`] is tried again. chdman 0.289
/// can spin for ever while it walks a parent CHD, its main thread busy and its
/// workers asleep, more often the fewer CPUs it has: a CI runner, or a
/// machine running the whole suite. `chdrs` is never tried again, as a hang
/// of its own is a bug to see.
const CHDMAN_RETRIES: usize = 2;

/// Run `bin` with `args`, in `dir` when given, its stdin closed.
pub fn output(bin: &Path, dir: Option<&Path>, args: &[&str]) -> Output {
    // ours is known by its path; `$CHDMAN` may name chdman anything
    let chdrs = bin == Path::new(env!("CARGO_BIN_EXE_chdrs"));
    let retries = if chdrs { 0 } else { CHDMAN_RETRIES };
    for attempt in 0..=retries {
        let mut command = Command::new(bin);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = dir {
            command.current_dir(dir);
        }
        let mut child = command.spawn().expect("failed to run");
        // read as it runs, so a full pipe never stalls it
        let read = |mut pipe: Box<dyn Read + Send>| {
            std::thread::spawn(move || {
                let mut bytes = vec![];
                let _ = pipe.read_to_end(&mut bytes);
                bytes
            })
        };
        let stdout = read(Box::new(child.stdout.take().unwrap()));
        let stderr = read(Box::new(child.stderr.take().unwrap()));
        let deadline = Instant::now() + LIMIT;
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().expect("failed to wait") {
                return Output {
                    status,
                    stdout: stdout.join().unwrap(),
                    stderr: stderr.join().unwrap(),
                };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
        eprintln!(
            "{} {args:?} ran past {LIMIT:?}, attempt {} of {}",
            bin.display(),
            attempt + 1,
            retries + 1
        );
        // chdman refuses an output already there, as the killed run leaves it
        if let Some(index) = args.iter().position(|arg| *arg == "-o") {
            let path = Path::new(args[index + 1]);
            let _ = std::fs::remove_file(dir.map_or(path.to_path_buf(), |dir| dir.join(path)));
        }
    }
    panic!("{} {args:?} never finished", bin.display());
}
