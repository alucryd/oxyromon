use super::common::resolve_romfile_path;
use super::config::get_tmp_directory;
use super::database::*;
use super::import_dats::{ImportDatResult, process_dat_upload};
use super::import_irds;
use super::import_patches::{import_patch, parse_patch};
use super::import_roms::outcome::ImportSummary;
use super::mcp::WRITE_LOCK;
use super::mutation::Mutation;
use super::progress::*;
use super::query::{
    GameLoader, QueryRoot, RomfileLoader, ServerPathLoader, StoreIndexLoader, SystemLoader,
};
use super::util::{create_tmp_directory, create_tmp_directory_in};
use anyhow::{Context, Result, bail};
use async_graphql::dataloader::DataLoader;
use async_graphql::{EmptySubscription, Schema};
use async_graphql_axum::GraphQL;
use axum::{
    Router,
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, State},
    http::{Response, StatusCode, header},
    response::sse::{Event, KeepAlive, Sse},
    routing::{get, post, post_service},
    serve,
};
use clap::{Arg, ArgMatches, Command, value_parser};
use futures::stream::Stream;
use rust_embed::RustEmbed;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::sqlite::SqlitePool;
use std::collections::HashMap;
use std::convert::Infallible;
use std::future::Future;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio::{select, signal};
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;
#[cfg(debug_assertions)]
use tower_http::cors::{Any, CorsLayer};
// CORS is for the dev server only, but cargo can't gate a dependency on the profile
#[cfg(not(debug_assertions))]
use tower_http as _;

mod jobs;
pub use jobs::Jobs;
mod watcher;

#[derive(RustEmbed)]
#[folder = "target/assets"]
struct Assets;

/// Message structure for Server-Sent Events
///
/// # Example
/// ```
/// use oxyromon::server::SseMessage;
/// use tokio::sync::broadcast;
///
/// let (tx, _rx) = broadcast::channel::<SseMessage>(100);
///
/// // Send a message to all connected SSE clients
/// let _ = tx.send(SseMessage {
///     event: "progress".to_string(),
///     data: serde_json::json!({
///         "current": 50,
///         "total": 100,
///         "message": "Processing..."
///     }).to_string(),
/// });
/// ```
#[derive(Clone, Debug, Serialize)]
pub struct SseMessage {
    pub event: String,
    pub data: String,
}

/// Broadcast a message to every connected SSE client, ignoring a full or closed channel.
pub fn sse_send(tx: &broadcast::Sender<SseMessage>, event: &str, data: Value) {
    let _ = tx.send(SseMessage {
        event: event.to_string(),
        data: data.to_string(),
    });
}

/// Shared application state
///
/// Contains the database pool and SSE broadcast channel.
/// The `sse_tx` can be used to publish messages to all connected SSE clients.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub sse_tx: Jobs,
    pub cancel: CancellationToken,
}

pub fn subcommand() -> Command {
    Command::new("server")
        .about("Launch the backend server")
        .arg(
            Arg::new("ADDRESS")
                .short('a')
                .long("address")
                .help("Specify the server address")
                .required(false)
                .num_args(1)
                .default_value("127.0.0.1"),
        )
        .arg(
            Arg::new("PORT")
                .short('p')
                .long("port")
                .help("Specify the server port")
                .required(false)
                .num_args(1)
                .value_parser(value_parser!(u16))
                .default_value("8000"),
        )
}

async fn serve_index() -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(Assets::get("index.html").unwrap().data.to_vec()))
        .unwrap()
}

async fn serve_asset(Path(path): Path<String>) -> Response<Body> {
    match Assets::get(&path) {
        Some(file) => Response::builder()
            .header(header::CONTENT_TYPE, file.metadata.mimetype())
            .body(Body::from(file.data.to_vec()))
            .unwrap(),
        None => not_found(),
    }
}

async fn shutdown_signal(pool: SqlitePool, cancel: CancellationToken) {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    // Stop the watcher first, or the final checkpoint reads as one last change.
    cancel.cancel();
    optimize_database(pool).await;
}

/// The GraphQL schema: a loader per row type, one store index loader
/// shared by every request so a sizes query parses a store's index once,
/// the pool and the SSE channel.
fn build_schema(
    pool: SqlitePool,
    sse_tx: impl Into<Jobs>,
    store_index_loader: StoreIndexLoader,
) -> Schema<QueryRoot, Mutation, EmptySubscription> {
    Schema::build(QueryRoot, Mutation, EmptySubscription)
        .data(DataLoader::new(
            SystemLoader::new(pool.clone()),
            tokio::task::spawn,
        ))
        .data(DataLoader::new(
            GameLoader::new(pool.clone()),
            tokio::task::spawn,
        ))
        .data(DataLoader::new(
            RomfileLoader::new(pool.clone()),
            tokio::task::spawn,
        ))
        .data(DataLoader::new(
            ServerPathLoader { pool: pool.clone() },
            tokio::task::spawn,
        ))
        .data(DataLoader::new(store_index_loader, tokio::task::spawn))
        .data(pool)
        .data(sse_tx.into())
        .finish()
}

/// Listen on `address`, a host name or an IP address, IPv6 ones in brackets or not.
async fn listen(address: &str, port: u16) -> Result<TcpListener> {
    let host = address.trim_start_matches('[').trim_end_matches(']');
    TcpListener::bind((host, port)).await.map_err(|error| {
        let mut message = format!("Failed to listen on address {address}, port {port}");
        if error.kind() == ErrorKind::AddrInUse
            && let Some(next_port) = port.checked_add(1)
        {
            message.push_str(&format!(
                ". Another program uses this port, try another one: \
                 oxyromon server --port {next_port}"
            ));
        }
        anyhow::Error::new(error).context(message)
    })
}

/// Where a browser on this computer finds a server bound to `address`: a
/// wildcard address is one to listen on, not to open.
fn local_url(mut address: SocketAddr) -> String {
    match address.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => address.set_ip(Ipv4Addr::LOCALHOST.into()),
        IpAddr::V6(ip) if ip.is_unspecified() => address.set_ip(Ipv6Addr::LOCALHOST.into()),
        _ => (),
    }
    format!("http://{address}")
}

/// Say where the web UI is and how to stop the server, on a terminal or in a
/// log. Jobs report to the web UI, so plain output is only on for these lines.
fn print_startup(address: SocketAddr) {
    set_plain_output(get_multi_progress().is_hidden());
    let progress_bar = get_progress_bar(0, get_none_progress_style());
    print_success(
        &progress_bar,
        &format!("Web UI: {} (Ctrl+C to stop)", local_url(address)),
    );
    if !address.ip().is_loopback() {
        print_warning(
            &progress_bar,
            &format!(
                "Listening on {address}: other devices may reach the server, which has no sign-in. \
                 Anyone who can open it can change your library"
            ),
        );
    }
    progress_bar.finish_and_clear();
    set_plain_output(false);
}

pub async fn main(pool: SqlitePool, matches: &ArgMatches) -> Result<()> {
    // before anything is started, so that a taken port leaves nothing running
    let listener = listen(
        matches.get_one::<String>("ADDRESS").unwrap(),
        *matches.get_one::<u16>("PORT").unwrap(),
    )
    .await?;

    // Create broadcast channel for SSE
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let cancel = CancellationToken::new();

    // Tells the open pages of every change to the database, whoever makes it.
    tokio::spawn(watcher::watch_database(
        pool.connect_options(),
        sse_tx.clone(),
        cancel.clone(),
        watcher::WatchTimings::default(),
    ));

    let sse_tx = Jobs::from(sse_tx);
    let state = AppState {
        pool: pool.clone(),
        sse_tx: sse_tx.clone(),
        cancel: cancel.clone(),
    };

    let schema = build_schema(
        pool.clone(),
        sse_tx.clone(),
        StoreIndexLoader::new(pool.clone()),
    );

    let app = Router::new()
        .route("/graphql", post_service(GraphQL::new(schema)))
        .route("/events", get(sse_handler))
        .route("/dats", post(upload_dat).layer(DefaultBodyLimit::disable()))
        .route("/roms", post(upload_rom).layer(DefaultBodyLimit::disable()))
        .route(
            "/patches",
            post(upload_patch).layer(DefaultBodyLimit::disable()),
        )
        .route("/irds", post(upload_ird).layer(DefaultBodyLimit::disable()))
        .route("/romfiles/{id}", get(download_romfile))
        // the MCP server shares this listener; same-origin as the web app and
        // the same trust level as /graphql
        .nest_service(
            "/mcp",
            crate::mcp::mcp_http_service(pool.clone(), cancel.clone(), sse_tx.clone()),
        )
        .route("/{*path}", get(serve_asset))
        .route("/", get(serve_index))
        .with_state(state);

    #[cfg(debug_assertions)]
    let app = {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods(Any)
            .allow_headers(Any);
        app.layer(cors)
    };

    print_startup(
        listener
            .local_addr()
            .context("Failed to read the server's address")?,
    );

    serve(listener, app.into_make_service())
        .with_graceful_shutdown(shutdown_signal(pool, cancel))
        .await
        .context("The server stopped unexpectedly")?;

    Ok(())
}

/// Import a ROM, either uploaded or fetched from a URL.
///
/// Takes multipart with a `file` field or a `url` field, and an optional
/// `system` to narrow the search the way `import-roms -s` does. Returns as soon
/// as the work is queued; progress arrives over SSE.
///
/// Note the URL is fetched by the server, not the browser, which is what makes
/// it useful — the file never travels via the client — and also means it can
/// reach anything the server can. That is fine for the loopback default; think
/// twice before exposing this beyond it.
async fn upload_rom(State(state): State<AppState>, multipart: Multipart) -> Response<Body> {
    let names = ["url", "system", "unattended"];
    let any = |_: &str| true;
    let mut form = match read_upload_form("upload_rom", &state, multipart, &names, any).await {
        Ok(form) => form,
        Err(response) => return response,
    };
    let url = form.fields.remove("url");
    let system = form.fields.remove("system");
    let unattended = form.fields.remove("unattended");
    let source = match (form.file, url) {
        (Some((filename, directory)), _) => RomSource::Upload {
            filename,
            directory,
        },
        (_, Some(url)) => RomSource::Url(url),
        _ => return bad_request("No file or url provided".to_string()),
    };

    let label = source.label();
    let title = format!("\"{label}\"");
    let pool = state.pool.clone();
    queue_import(&state, "import_rom", label, title, async move {
        let mut connection = pool.acquire().await?;
        import_rom_source(
            &mut connection,
            &ProgressBar::hidden(),
            source,
            system.as_deref(),
            unattended.as_deref(),
        )
        .await
        .map(Some)
    })
}

/// Import a patch file for a specific ROM, uploaded by the client.
///
/// Takes multipart with a `file` field and a `rom` field (the id of the target
/// ROM). Returns as soon as the work is queued; progress arrives over SSE.
async fn upload_patch(State(state): State<AppState>, multipart: Multipart) -> Response<Body> {
    let form = match read_upload_form("upload_patch", &state, multipart, &["rom"], is_id).await {
        Ok(form) => form,
        Err(response) => return response,
    };
    let rom_id = form.id("rom");
    let Some((filename, directory)) = form.file else {
        return bad_request("No file provided".to_string());
    };
    let Some(rom_id) = rom_id else {
        return bad_request("No rom provided".to_string());
    };

    // Reject an unknown ROM up front so the client gets a 400 rather than a task
    // that only dies once it tries to resolve the id.
    {
        let mut connection = match state.pool.acquire().await {
            Ok(connection) => connection,
            Err(e) => return unavailable(e),
        };
        if find_rom_by_id_opt(&mut connection, rom_id).await.is_none() {
            return bad_request(format!("ROM {rom_id} not found"));
        }
    }

    let title = format!("patch \"{filename}\"");
    let pool = state.pool.clone();
    queue_import(
        &state,
        "import_patch",
        filename.clone(),
        title,
        async move {
            // Names `directory`, so the upload lives until the queued import finishes.
            let patch_path = directory.path().join(&filename);
            let mut connection = pool.acquire().await?;
            let patch_format = parse_patch(&patch_path)
                .await?
                .ok_or_else(|| anyhow::anyhow!("Unsupported patch format"))?;
            import_patch(
                &mut connection,
                &ProgressBar::hidden(),
                &patch_path,
                &patch_format,
                false,
                false,
                Some(rom_id),
            )
            .await?;
            Ok(None)
        },
    )
}

/// For a request that needs the database when every connection is taken.
fn unavailable(error: sqlx::Error) -> Response<Body> {
    log::error!("failed to acquire a database connection: {error}");
    Response::builder()
        .status(StatusCode::SERVICE_UNAVAILABLE)
        .body(Body::from(error.to_string()))
        .unwrap()
}

fn bad_request(message: String) -> Response<Body> {
    Response::builder()
        .status(StatusCode::BAD_REQUEST)
        .body(Body::from(message))
        .unwrap()
}

fn not_found() -> Response<Body> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .body(Body::empty())
        .unwrap()
}

/// Import an uploaded PlayStation 3 IRD against a given system.
async fn upload_ird(State(state): State<AppState>, multipart: Multipart) -> Response<Body> {
    let form = match read_upload_form("upload_ird", &state, multipart, &["system"], is_id).await {
        Ok(form) => form,
        Err(response) => return response,
    };
    let system_id = form.id("system");
    let Some((filename, directory)) = form.file else {
        return bad_request("No file provided".to_string());
    };
    let Some(system_id) = system_id else {
        return bad_request("No system provided".to_string());
    };

    // Reject an unknown system up front so the client gets a 400, and keep the
    // name the unattended import matches against.
    let system_name = {
        let mut connection = match state.pool.acquire().await {
            Ok(connection) => connection,
            Err(e) => return unavailable(e),
        };
        match find_system_by_id_opt(&mut connection, system_id).await {
            Some(system) => system.name,
            None => return bad_request(format!("System {system_id} not found")),
        }
    };

    let title = format!("IRD \"{filename}\"");
    let pool = state.pool.clone();
    queue_import(&state, "import_irds", filename.clone(), title, async move {
        // Names `directory`, so the upload lives until the queued import finishes.
        let ird_path = directory.path().join(&filename);
        // The IRD path is the single positional; `--system` keeps it unattended.
        let matches = import_irds::subcommand().try_get_matches_from([
            "import-irds".to_string(),
            ird_path.to_string_lossy().to_string(),
            "--system".to_string(),
            system_name,
        ])?;
        let mut connection = pool.acquire().await?;
        import_irds::main(&mut connection, &matches, &ProgressBar::hidden()).await?;
        Ok(None)
    })
}

/// Where a ROM to import came from.
enum RomSource {
    /// Already written to a temporary directory, which is carried along so it
    /// outlives the import rather than being cleaned up under it.
    Upload {
        filename: String,
        directory: tempfile::TempDir,
    },
    Url(String),
}

impl RomSource {
    /// What to call it in a notification.
    fn label(&self) -> String {
        match self {
            RomSource::Upload { filename, .. } => filename.clone(),
            RomSource::Url(url) => url_filename(url),
        }
    }
}

/// The configured `TMP_DIRECTORY`, resolved before an upload is streamed.
/// A ROM belongs on the drive the user set aside for temporary work, not
/// in the system directory, which is RAM on many machines. The connection
/// is borrowed for the lookup and released long before the upload lands.
async fn upload_directory(state: &AppState) -> std::result::Result<PathBuf, Response<Body>> {
    let mut connection = match state.pool.acquire().await {
        Ok(connection) => connection,
        Err(e) => return Err(unavailable(e)),
    };
    Ok(get_tmp_directory(&mut connection).await)
}

/// What a client sent to one of the import routes.
struct UploadForm {
    /// The `file` field: its name, and the temporary directory it was written to.
    file: Option<(String, tempfile::TempDir)>,
    /// The last valid value of each text field the route reads, trimmed.
    fields: HashMap<&'static str, String>,
}

impl UploadForm {
    fn id(&self, name: &str) -> Option<i64> {
        self.fields.get(name)?.parse().ok()
    }
}

fn is_id(text: &str) -> bool {
    text.parse::<i64>().is_ok()
}

/// Read a form's `file` and the text fields in `names`, skipping any other and
/// the values that are not `valid`. One value is kept per field, as nothing
/// limits how many a client sends.
async fn read_upload_form(
    handler: &str,
    state: &AppState,
    mut multipart: Multipart,
    names: &[&'static str],
    valid: fn(&str) -> bool,
) -> std::result::Result<UploadForm, Response<Body>> {
    let tmp_directory = upload_directory(state).await?;
    let mut form = UploadForm {
        file: None,
        fields: HashMap::new(),
    };

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => return Ok(form),
            Err(e) => {
                log::error!("{handler}: multipart error: {e}");
                return Err(bad_request(e.to_string()));
            }
        };
        let field_name = field.name().unwrap_or_default().to_owned();

        if field_name == "file" {
            // Straight to disk, a chunk at a time: ROMs run to gigabytes, and
            // holding one in memory only to write it out afterwards is one
            // copy of a disc image too many.
            let filename = safe_filename(field.file_name().unwrap_or_default());
            match stream_field_to_directory(field, &filename, &tmp_directory).await {
                Ok(directory) => form.file = Some((filename, directory)),
                Err(e) => {
                    log::error!("{handler}: failed to store the upload: {e:#}");
                    return Err(bad_request(e.to_string()));
                }
            }
        } else if let Some(name) = names.iter().find(|name| **name == field_name) {
            match field.text().await {
                Ok(text) if text.trim().is_empty() => {}
                Ok(text) if valid(text.trim()) => {
                    form.fields.insert(name, text.trim().to_owned());
                }
                Ok(text) => log::warn!("{handler}: invalid {name} field: {text}"),
                Err(e) => log::warn!("{handler}: failed to read {name} field: {e}"),
            }
        } else {
            log::debug!("{handler}: skipping unknown field {field_name:?}");
            let _ = field.bytes().await;
        }
    }
}

/// Run `import` in the background once no other write does, and answer that it
/// is queued. Its progress goes out as `<job>_started`, then `<job>_complete` or
/// `<job>_error`, names the web UI listens for. `import` acquires its own
/// connection, so that failing to is reported like any other error. It gives
/// what became of each file, when it tells.
fn queue_import(
    state: &AppState,
    job: &'static str,
    name: String,
    title: String,
    import: impl Future<Output = Result<Option<ImportSummary>>> + Send + 'static,
) -> Response<Body> {
    let task = state.sse_tx.queue(job, format!("Importing {title}"));

    tokio::spawn(async move {
        task.send(
            &format!("{job}_started"),
            json!({ "name": name, "message": format!("Importing {title}") }),
        );

        let _write_guard = WRITE_LOCK.lock().await;
        task.running();
        match import.await {
            Ok(result) => {
                let mut report = match result {
                    Some(summary) => summary.report(),
                    None => json!({ "success": true, "message": format!("Imported {title}") }),
                };
                report["name"] = json!(name);
                let outcome = match report["success"] == true {
                    true => "complete",
                    false => "error",
                };
                task.finish(&format!("{job}_{outcome}"), report);
            }
            Err(e) => {
                log::error!("{job}: import failed: {e:#}");
                task.finish(
                    &format!("{job}_error"),
                    json!({
                        "name": name,
                        "success": false,
                        "error": format!("{e:#}"),
                        "message": format!("Failed to import {title}: {e:#}"),
                    }),
                );
            }
        }
    });

    Response::builder()
        .status(StatusCode::ACCEPTED)
        .body(Body::from("Import queued"))
        .unwrap()
}

/// Write a multipart field to a fresh temporary directory under `parent`,
/// with the file under the given name.
async fn stream_field_to_directory(
    mut field: axum::extract::multipart::Field<'_>,
    filename: &str,
    parent: &std::path::Path,
) -> Result<tempfile::TempDir> {
    let directory = create_tmp_directory_in(parent).await?;
    let mut file = tokio::fs::File::create(directory.path().join(filename)).await?;
    while let Some(chunk) = field.chunk().await? {
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(directory)
}

/// The last path component of a name chosen by the client, with anything that
/// could climb out of the directory it gets joined onto removed.
fn safe_filename(name: &str) -> String {
    let name = name
        .rsplit(['/', '\\'])
        .find(|segment| !segment.is_empty() && *segment != "." && *segment != "..")
        .unwrap_or_default();
    if name.is_empty() {
        "download".to_string()
    } else {
        name.to_string()
    }
}

/// The last path segment of a URL, which is the closest thing it offers to a
/// file name. Falls back to something recognisable when there is none.
///
/// The segment is percent-decoded, so a link ending in `Game%20(USA).zip` lands
/// as `Game (USA).zip` rather than keeping the escapes in its name. Decoding can
/// itself introduce separators (`%2F`, or a `..`), and the result is joined onto
/// a directory, so anything that would climb out of it is dropped afterwards.
fn url_filename(url: &str) -> String {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    // Drop the scheme and authority first, or a URL with no path at all ends up
    // named after the host.
    let path = without_query
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(without_query)
        .split_once('/')
        .map(|(_, path)| path)
        .unwrap_or_default()
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or_default();
    let decoded = percent_encoding::percent_decode_str(path).decode_utf8_lossy();
    safe_filename(&decoded)
}

/// ROMs can be large, but not this large: the cap exists to stop a hostile or
/// misconfigured URL from filling the disk.
const MAX_ROM_DOWNLOAD_SIZE: u64 = 100 * 1024 * 1024 * 1024;

/// Land the ROM in a temporary directory and hand it to `import-roms`.
///
/// Unattended, because there is no one at a terminal to answer a prompt: a file
/// matching several games auto-selects by closest name rather than asking,
/// unless the caller chose to skip such files.
async fn import_rom_source(
    connection: &mut sqlx::SqliteConnection,
    progress_bar: &ProgressBar,
    source: RomSource,
    system: Option<&str>,
    unattended: Option<&str>,
) -> Result<ImportSummary> {
    // "first" when absent: it is the mode that resolves an ambiguous match on
    // its own, and this function is only ever called from the server, where no
    // one is at a terminal.
    let unattended = match unattended {
        Some(mode) if mode == "skip" || mode == "first" => mode,
        Some(mode) => bail!(
            "Invalid unattended mode '{}'; expected 'skip' or 'first'",
            mode
        ),
        None => "first",
    };
    // Held for the rest of the function: dropping it deletes the file being
    // imported.
    let (path, _tmp_directory) = match source {
        RomSource::Upload {
            filename,
            directory,
        } => {
            let path = directory.path().join(&filename);
            (path, directory)
        }
        RomSource::Url(url) => {
            // The server fetches this on the user's behalf, so it must not be
            // used to reach past the web: http(s) only, a connect timeout so a
            // dead host cannot hang the import, and a size cap so a hostile
            // or misconfigured host cannot fill the disk.
            if !url.starts_with("http://") && !url.starts_with("https://") {
                bail!("Only http:// and https:// URLs can be imported");
            }
            let directory = create_tmp_directory(connection).await?;
            let path = directory.path().join(url_filename(&url));
            let client = reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(30))
                .build()?;
            // Streamed for the same reason uploads are: the response is a ROM.
            let mut response = client.get(&url).send().await?.error_for_status()?;
            let mut file = tokio::fs::File::create(&path).await?;
            let mut written = 0u64;
            while let Some(chunk) = response.chunk().await? {
                written += chunk.len() as u64;
                if written > MAX_ROM_DOWNLOAD_SIZE {
                    bail!(
                        "Download exceeds the {} GiB limit",
                        MAX_ROM_DOWNLOAD_SIZE / 1024 / 1024 / 1024
                    );
                }
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
            (path, directory)
        }
    };

    // import-roms takes its argument as text
    let path = match path.into_os_string().into_string() {
        Ok(path) => path,
        Err(path) => bail!("Import path \"{}\" is not valid UTF-8", path.display()),
    };
    let mut arguments = vec![
        "import-roms".to_string(),
        "-u".to_string(),
        unattended.to_string(),
    ];
    if let Some(system) = system {
        arguments.push("-s".to_string());
        arguments.push(system.to_string());
    }
    arguments.push(path);

    let matches = super::import_roms::subcommand().try_get_matches_from(arguments)?;
    super::import_roms::import(connection, &matches, progress_bar).await
}

async fn download_romfile(Path(id): Path<i64>, State(state): State<AppState>) -> Response<Body> {
    let mut connection = match state.pool.acquire().await {
        Ok(connection) => connection,
        Err(e) => return unavailable(e),
    };

    // a stale page can still link to a romfile a purge has since removed
    let romfile = match find_romfile_by_id_opt(&mut connection, id).await {
        Ok(Some(romfile)) => romfile,
        Ok(None) => return not_found(),
        Err(e) => {
            log::error!("failed to find romfile {id}: {e}");
            return Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::from(e.to_string()))
                .unwrap();
        }
    };
    let file_path = resolve_romfile_path(&mut connection, romfile.system_id, &romfile.path).await;

    let file = match tokio::fs::File::open(&file_path).await {
        Ok(f) => f,
        Err(_) => return not_found(),
    };

    let filename = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download");

    let content_disposition = format!("attachment; filename=\"{}\"", filename);
    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_DISPOSITION, content_disposition)
        .body(body)
        .unwrap()
}

async fn upload_dat(State(state): State<AppState>, mut multipart: Multipart) -> Response<Body> {
    log::info!("upload_dat: processing upload request");

    let mut filename = None;
    let mut data = None;
    let mut update = false;
    let mut arcade = false;
    let mut into: Option<String> = None;

    loop {
        let field = match multipart.next_field().await {
            Ok(Some(f)) => f,
            Ok(None) => break,
            Err(e) => {
                log::error!("upload_dat: multipart error: {}", e);
                return Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .body(Body::from(e.to_string()))
                    .unwrap();
            }
        };

        // Own name and file_name before consuming the field
        let field_name = field.name().map(|s| s.to_owned());
        let file_name = field.file_name().map(|s| s.to_owned());

        match field_name.as_deref() {
            Some("file") => {
                // the client's name is joined to the temp directory below
                filename = file_name.as_deref().map(safe_filename);
                match field.bytes().await {
                    Ok(bytes) => data = Some(bytes),
                    Err(e) => {
                        log::error!("upload_dat: failed to read file bytes: {}", e);
                        return Response::builder()
                            .status(StatusCode::BAD_REQUEST)
                            .body(Body::from(e.to_string()))
                            .unwrap();
                    }
                }
            }
            Some("update") => match field.text().await {
                Ok(text) => update = text.trim() == "true",
                Err(e) => log::warn!("upload_dat: failed to read update field: {}", e),
            },
            Some("arcade") => match field.text().await {
                Ok(text) => arcade = text.trim() == "true",
                Err(e) => log::warn!("upload_dat: failed to read arcade field: {}", e),
            },
            Some("into") => match field.text().await {
                Ok(text) => into = (!text.trim().is_empty()).then(|| text.trim().to_owned()),
                Err(e) => log::warn!("upload_dat: failed to read into field: {}", e),
            },
            other => {
                log::debug!("upload_dat: skipping unknown field {:?}", other);
                let _ = field.bytes().await;
            }
        }
    }

    let (filename, data) = match (filename, data) {
        (Some(f), Some(d)) => (f, d),
        _ => {
            log::warn!("upload_dat: no file field in request");
            return Response::builder()
                .status(StatusCode::BAD_REQUEST)
                .body(Body::from("No file uploaded"))
                .unwrap();
        }
    };

    log::info!(
        "upload_dat: queuing import for '{}' (update={}, arcade={}, into={:?})",
        filename,
        update,
        arcade,
        into
    );

    let task = state
        .sse_tx
        .queue("import_dat", format!("Importing '{filename}'"));
    let pool = state.pool.clone();

    tokio::spawn(async move {
        let progress_bar = ProgressBar::hidden();

        task.send(
            "import_dat_started",
            json!({
                "filename": filename,
                "message": format!("Importing '{}'", filename),
            }),
        );

        let _write_guard = WRITE_LOCK.lock().await;
        task.running();

        let mut connection = match pool.acquire().await {
            Ok(connection) => connection,
            Err(e) => {
                task.finish(
                    "import_dat_error",
                    json!({
                        "filename": filename,
                        "error": e.to_string(),
                        "message": format!("Failed to acquire a database connection: {}", e),
                    }),
                );
                return;
            }
        };

        let tmp_dir = match create_tmp_directory(&mut connection).await {
            Ok(d) => d,
            Err(e) => {
                task.finish(
                    "import_dat_error",
                    json!({
                        "filename": filename,
                        "error": e.to_string(),
                        "message": format!("{e:#}"),
                    }),
                );
                return;
            }
        };

        let upload_path = tmp_dir.path().join(&filename);
        if let Err(e) = tokio::fs::write(&upload_path, &data).await {
            task.finish(
                "import_dat_error",
                json!({
                    "filename": filename,
                    "error": e.to_string(),
                    "message": format!("Failed to save uploaded file: {}", e),
                }),
            );
            return;
        }

        let results = process_dat_upload(
            &mut connection,
            &progress_bar,
            &upload_path,
            update,
            arcade,
            into.as_deref(),
        )
        .await;

        let mut imported = 0;
        let mut up_to_date = 0;
        let mut not_in_library = 0;
        let mut failed = 0;
        for result in results {
            match result {
                Ok(ImportDatResult::Imported(summary)) => {
                    imported += 1;
                    task.send(
                        "import_dat_complete",
                        json!({
                            "system_name": summary.system_name,
                            "system_version": summary.system_version,
                            "game_count": summary.game_count,
                            "message": format!("Imported '{}' ({} games)", summary.system_name, summary.game_count),
                        }),
                    );
                }
                Ok(ImportDatResult::UpToDate(system_name)) => {
                    up_to_date += 1;
                    task.send(
                        "import_dat_complete",
                        json!({
                            "skipped": true,
                            "message": format!("'{}' is already up to date", system_name),
                        }),
                    );
                }
                Ok(ImportDatResult::Skipped) => not_in_library += 1,
                Err(e) => {
                    failed += 1;
                    task.send(
                        "import_dat_error",
                        json!({
                            "filename": filename,
                            "error": e.to_string(),
                            "message": format!("Failed to import '{}': {}", filename, e),
                        }),
                    );
                }
            }
        }
        task.dat_summary(&filename, imported, up_to_date, not_in_library, failed);
    });

    Response::builder()
        .status(StatusCode::ACCEPTED)
        .body(Body::empty())
        .unwrap()
}

/// SSE endpoint handler
///
/// Handles Server-Sent Events connections at `/events`.
/// Clients can connect to this endpoint to receive real-time updates.
///
/// # Client Usage (JavaScript)
/// ```javascript
/// const eventSource = new EventSource('/events');
///
/// eventSource.addEventListener('active_jobs', (event) => {
///     const jobs = JSON.parse(event.data);
///     console.log('Active jobs', jobs);
/// });
///
/// eventSource.addEventListener('error', (event) => {
///     console.error('SSE error:', event);
/// });
/// ```
async fn sse_handler(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let mut rx = state.sse_tx.events.subscribe();
    let mut active = state.sse_tx.active.subscribe();
    let cancel = state.cancel.clone();

    let stream = async_stream::stream! {
        yield Ok(jobs::snapshot(&mut active));
        loop {
            select! {
                changed = active.changed() => {
                    if changed.is_err() { break; }
                    yield Ok(jobs::snapshot(&mut active));
                }
                msg = rx.recv() => {
                    match msg {
                        Ok(msg) => {
                            let event = Event::default()
                                .event(msg.event)
                                .data(msg.data);
                            yield Ok(event);
                        }
                        Err(broadcast::error::RecvError::Lagged(n)) => {
                            log::warn!("SSE client lagged by {} messages", n);
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            break;
                        }
                    }
                }
                _ = cancel.cancelled() => {
                    break;
                }
            }
        }
    };

    Sse::new(stream).keep_alive(KeepAlive::default())
}

#[cfg(test)]
mod tests;
