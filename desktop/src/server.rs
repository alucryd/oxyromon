//! Lifecycle management for the bundled `oxyromon server` sidecar.
//!
//! The desktop shell does not reimplement the backend: it spawns the regular
//! `oxyromon` binary in `server` mode on a loopback port and points
//! the webview straight at it. Because the window is then served *from* that
//! origin, the Leptos SPA keeps using same-origin relative URLs for
//! `/graphql`, `/events`, `/dats` and `/romfiles/{id}` — no CORS, and no
//! desktop-specific frontend build.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_shell::ShellExt;
use tauri_plugin_shell::process::{CommandChild, CommandEvent};

/// How long to wait for the sidecar to say it is listening.
const READY_TIMEOUT: Duration = Duration::from_secs(30);

/// Handle to the running sidecar, kept in Tauri's managed state so it can be
/// terminated when the app exits.
#[derive(Default)]
pub struct Server(Mutex<Option<CommandChild>>);

impl Server {
    /// Terminate the sidecar, if it is still running. Safe to call twice.
    pub fn shutdown(&self) {
        if let Some(child) = self.0.lock().unwrap().take()
            && let Err(e) = child.kill()
        {
            log_line(format!("failed to stop server: {e}"));
        }
    }
}

/// The port asked for first. The webview keeps what the page remembers, such as
/// the last selection and the theme, for one origin, port included. It is below
/// the ranges systems draw their own ports from.
const PORT: u16 = 28_473;

/// [`PORT`], or an unused loopback port when it is taken.
///
/// The listener is dropped before the sidecar binds it. When something else
/// takes the port in between, the sidecar stops, and [`start`] fails.
fn free_port() -> io::Result<u16> {
    let bind = |port| TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let listener = bind(PORT).or_else(|_| bind(0))?;
    listener.local_addr().map(|addr| addr.port())
}

fn log_line(message: impl AsRef<str>) {
    eprintln!("[oxyromon] {}", message.as_ref());
}

/// Spawn the sidecar and wait for it to become reachable.
///
/// Returns the port it is listening on.
pub fn start(app: &AppHandle) -> Result<u16, String> {
    let port = free_port().map_err(|e| format!("failed to reserve a port: {e}"))?;

    let command = app
        .shell()
        .sidecar("oxyromon")
        .map_err(|e| format!("failed to locate the bundled oxyromon binary: {e}"))?
        .args([
            "server",
            "--address",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ]);

    let (mut events, child) = command
        .spawn()
        .map_err(|e| format!("failed to start the oxyromon server: {e}"))?;

    app.state::<Server>().0.lock().unwrap().replace(child);

    // Surface the server's output on the desktop app's stderr for debugging. It
    // gives its address once it listens: a connection would not tell whether
    // it is this server that answers.
    let address = format!("http://127.0.0.1:{port}");
    let (listening, ready) = mpsc::channel();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = events.recv().await {
            match event {
                CommandEvent::Stdout(bytes) | CommandEvent::Stderr(bytes) => {
                    let line = String::from_utf8_lossy(&bytes);
                    log_line(line.trim_end());
                    if line.contains(&address) {
                        let _ = listening.send(());
                    }
                }
                CommandEvent::Error(e) => log_line(format!("server error: {e}")),
                CommandEvent::Terminated(status) => {
                    log_line(format!("server exited with {:?}", status.code))
                }
                _ => {}
            }
        }
    });

    // the sender goes with the server when it stops
    ready.recv_timeout(READY_TIMEOUT).map_err(|_| {
        // no window will close and stop it
        app.state::<Server>().shutdown();
        format!(
            "the oxyromon server stopped, or did not start listening on port {port} within {}s",
            READY_TIMEOUT.as_secs()
        )
    })?;
    Ok(port)
}
