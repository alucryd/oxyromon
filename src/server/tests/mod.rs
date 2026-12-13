//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

pub fn build_multipart(filename: &str, data: &[u8]) -> (Vec<u8>, String) {
    let boundary = "boundary_oxyromon_test";
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\n",
            filename
        )
        .as_bytes(),
    );
    body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
    body.extend_from_slice(data);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
    (body, format!("multipart/form-data; boundary={}", boundary))
}

mod test_download_per_system_rom_directory;
mod test_download_unknown_romfile;
mod test_event_listeners;
mod test_import_rom_source;
mod test_info_fields;
mod test_library_stats;
mod test_library_stats_shared_store;
mod test_mutations;
mod test_queries;
mod test_safe_filename;
mod test_server;
mod test_store_index;
mod test_store_index_rewritten_mid_request;
mod test_upload_dat;
mod test_uploads;
mod test_url_filename;
mod test_watcher;
mod test_watcher_batch;
mod test_watcher_readings;
