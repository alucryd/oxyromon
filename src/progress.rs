use anyhow::Context;
use console::{Style, strip_ansi_codes};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::task::spawn_blocking;

// Re-export indicatif types so consumers of `progress::*` have them available
pub use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

const TICK_CHARS: &str = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏";
const PROGRESS_CHARS: &str = "━╸━";

const NONE_TEMPLATE: &str = "  {spinner:.cyan} {wide_msg}";
const COUNT_TEMPLATE: &str = "  {spinner:.cyan} {wide_msg}\n        {pos}/{len} [{bar:40.cyan/dim}] {per_sec} {elapsed_precise} (ETA {eta_precise})";
// a count whose end is unknown: no length, no bar, no ETA
const TALLY_TEMPLATE: &str =
    "  {spinner:.cyan} {wide_msg}\n        {pos} {per_sec} {elapsed_precise}";
const BYTES_TEMPLATE: &str = "  {spinner:.cyan} {wide_msg}\n        {bytes}/{total_bytes} [{bar:40.cyan/dim}] {bytes_per_sec} {elapsed_precise} (ETA {eta_precise})";

static MULTI_PROGRESS: LazyLock<MultiProgress> = LazyLock::new(MultiProgress::new);
// Prefixed styles, for stderr, where all messages go
static STYLE_HEADER: LazyLock<Style> = LazyLock::new(|| Style::new().for_stderr().bold().cyan());
static STYLE_SUBHEADER: LazyLock<Style> = LazyLock::new(|| Style::new().for_stderr().bold());
static STYLE_SUCCESS: LazyLock<Style> = LazyLock::new(|| Style::new().for_stderr().green());
static STYLE_WARNING: LazyLock<Style> = LazyLock::new(|| Style::new().for_stderr().yellow());
static STYLE_ERROR: LazyLock<Style> = LazyLock::new(|| Style::new().for_stderr().red().bold());
static STYLE_DIM: LazyLock<Style> = LazyLock::new(|| Style::new().for_stderr().dim());
// Set by `main`, see `set_plain_output`
static PLAIN_OUTPUT: AtomicBool = AtomicBool::new(false);

/// Returns the global MultiProgress instance.
/// All progress bars should be added to this instance.
pub fn get_multi_progress() -> &'static MultiProgress {
    &MULTI_PROGRESS
}

pub fn get_progress_bar(length: u64, style: ProgressStyle) -> ProgressBar {
    MULTI_PROGRESS.add(ProgressBar::new(length).with_style(style))
}

pub fn get_none_progress_style() -> ProgressStyle {
    ProgressStyle::default_bar()
        .tick_chars(TICK_CHARS)
        .template(NONE_TEMPLATE)
        .expect("Failed to create progress bar")
}

pub fn start_action(progress_bar: &ProgressBar, message: Option<&str>) {
    if let Some(message) = message {
        progress_bar.set_message(message.to_string());
    }
    progress_bar.set_style(get_none_progress_style());
    progress_bar.enable_steady_tick(Duration::from_millis(100));
}

pub fn stop_action(progress_bar: &ProgressBar) {
    progress_bar.set_message("");
    progress_bar.disable_steady_tick();
}

pub fn get_count_progress_style() -> ProgressStyle {
    ProgressStyle::default_bar()
        .tick_chars(TICK_CHARS)
        .template(COUNT_TEMPLATE)
        .expect("Failed to create progress bar")
        .progress_chars(PROGRESS_CHARS)
}

pub fn get_bytes_progress_style() -> ProgressStyle {
    ProgressStyle::default_bar()
        .tick_chars(TICK_CHARS)
        .template(BYTES_TEMPLATE)
        .expect("Failed to create progress bar")
        .progress_chars(PROGRESS_CHARS)
}

/// Run a format crate's conversion on the blocking pool, since it is
/// synchronous and CPU bound, as a bytes bar of `length` on `progress_bar`.
///
/// `work` gets the crate's progress callback, which reports the input bytes it
/// consumes: `length` is what they add up to.
pub async fn run_blocking<T, E>(
    progress_bar: &ProgressBar,
    length: u64,
    work: impl FnOnce(&mut dyn FnMut(u64)) -> Result<T, E> + Send + 'static,
) -> anyhow::Result<T>
where
    T: Send + 'static,
    E: std::error::Error + Send + Sync + 'static,
{
    let bar = progress_bar.clone();
    spawn_blocking(move || {
        // Unlike a subprocess, a library can say how far along it is
        bar.reset();
        bar.set_style(get_bytes_progress_style());
        bar.set_length(length);
        work(&mut |n| bar.inc(n))
    })
    .await
    .context("Conversion task failed")?
    .map_err(anyhow::Error::from)
}

/// Run a walk on the blocking pool as a count bar: `work` reports one unit
/// per step it takes, and how many steps there are is only known at the
/// last, so the bar counts up without a length.
pub async fn run_blocking_count<T>(
    progress_bar: &ProgressBar,
    work: impl FnOnce(&mut dyn FnMut(u64)) -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T>
where
    T: Send + 'static,
{
    let bar = progress_bar.clone();
    spawn_blocking(move || {
        bar.reset();
        // `reset` keeps the length, a commit's byte total just before
        bar.unset_length();
        bar.set_style(
            ProgressStyle::default_spinner()
                .tick_chars(TICK_CHARS)
                .template(TALLY_TEMPLATE)
                .expect("Failed to create progress bar"),
        );
        work(&mut |n| bar.inc(n))
    })
    .await
    .context("Counting task failed")?
}

// ── Categorized output helpers ──────────────────────────────────────────────

/// Print the lines below straight to stderr, without colors, rather than above
/// the progress bars. indicatif hides its bars when stderr is not a terminal,
/// and a hidden bar's `println` prints nothing, so a run in a pipe, a log file
/// or a service would print nothing but a fatal error.
pub fn set_plain_output(plain: bool) {
    PLAIN_OUTPUT.store(plain, Ordering::Relaxed);
}

/// Print a line above the progress bars, or to stderr in plain output.
pub fn print_line<I: AsRef<str>>(progress_bar: &ProgressBar, line: I) {
    if PLAIN_OUTPUT.load(Ordering::Relaxed) {
        eprintln!("{}", strip_ansi_codes(line.as_ref()));
    } else {
        progress_bar.println(line);
    }
}

/// Print a bold cyan header, e.g. system names or section titles.
/// Example: "◆ Processing \"Nintendo - Game Boy\""
pub fn print_header(progress_bar: &ProgressBar, message: &str) {
    print_line(
        progress_bar,
        format!(
            "  {} {}",
            STYLE_HEADER.apply_to("◆"),
            STYLE_HEADER.apply_to(message),
        ),
    );
}

/// Print a subheader for steps within a section.
/// Example: "  ▸ Processing games"
pub fn print_subheader(progress_bar: &ProgressBar, message: &str) {
    print_line(
        progress_bar,
        format!(
            "    {} {}",
            STYLE_SUBHEADER.apply_to("▸"),
            STYLE_SUBHEADER.apply_to(message),
        ),
    );
}

/// Print an informational message.
/// Example: "  ℹ System: Test System"
pub fn print_info(progress_bar: &ProgressBar, message: &str) {
    print_line(
        progress_bar,
        format!("    {} {}", STYLE_DIM.apply_to("ℹ"), message,),
    );
}

/// Print a success/completion message.
/// Example: "  ✔ Imported Test Game (USA)"
pub fn print_success(progress_bar: &ProgressBar, message: &str) {
    print_line(
        progress_bar,
        format!("    {} {}", STYLE_SUCCESS.apply_to("✔"), message,),
    );
}

tokio::task_local! {
    static WARNINGS: std::cell::RefCell<Vec<String>>;
}

/// Runs `work`, and gives what it warned about, skipped or failed at.
pub async fn with_warnings<F: Future>(work: F) -> (F::Output, Vec<String>) {
    WARNINGS
        .scope(Default::default(), async {
            let output = work.await;
            (output, WARNINGS.with(std::cell::RefCell::take))
        })
        .await
}

fn note_warning(message: &str) {
    let _ = WARNINGS.try_with(|warnings| warnings.borrow_mut().push(message.to_owned()));
}

/// Print a warning message.
/// Example: "  ⚠ Converted file doesn't match the original"
pub fn print_warning(progress_bar: &ProgressBar, message: &str) {
    note_warning(message);
    print_line(
        progress_bar,
        format!(
            "    {} {}",
            STYLE_WARNING.apply_to("⚠"),
            STYLE_WARNING.apply_to(message),
        ),
    );
}

/// Print an error message.
/// Example: "  ✖ Failed to parse DAT file"
pub fn print_error(progress_bar: &ProgressBar, message: &str) {
    note_warning(message);
    print_line(
        progress_bar,
        format!(
            "    {} {}",
            STYLE_ERROR.apply_to("✖"),
            STYLE_ERROR.apply_to(message),
        ),
    );
}

/// Print a skip/dim message.
/// Example: "  ↪ Already at version \"20200721\""
pub fn print_skip(progress_bar: &ProgressBar, message: &str) {
    note_warning(message);
    print_line(
        progress_bar,
        format!(
            "    {} {}",
            STYLE_DIM.apply_to("↪"),
            STYLE_DIM.apply_to(message),
        ),
    );
}

/// Print an action message for file operations (create, copy, move, delete, etc.)
/// Example: "  → Moving to \"/path/to/file\""
pub fn print_action(progress_bar: &ProgressBar, message: &str) {
    print_line(
        progress_bar,
        format!("    {} {}", STYLE_DIM.apply_to("→"), message,),
    );
}

/// Print a blank separator line.
pub fn print_separator(progress_bar: &ProgressBar) {
    print_line(progress_bar, "");
}
