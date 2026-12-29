//! Per-file tests for this module. The re-export keeps each
//! file's `use super::*;` pointing at the subcommand's namespace.
pub use super::*;

// (field name, optional filename, bytes). A None filename makes a text field.
pub fn multipart(fields: &[(&str, Option<&str>, &[u8])]) -> (Vec<u8>, String) {
    let boundary = "boundary_oxyromon_test";
    let mut body = Vec::new();
    for (name, filename, data) in fields {
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        match filename {
            Some(f) => body.extend_from_slice(
                format!(
                    "Content-Disposition: form-data; name=\"{name}\"; filename=\"{f}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            ),
            None => body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
            ),
        }
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (body, format!("multipart/form-data; boundary={boundary}"))
}

pub async fn post(
    client: &reqwest::Client,
    port: u16,
    path: &str,
    body: Vec<u8>,
    content_type: String,
) -> u16 {
    client
        .post(format!("http://127.0.0.1:{port}{path}"))
        .header("Content-Type", content_type)
        .body(body)
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

mod test_dat_job;
mod test_download_per_system_rom_directory;
mod test_download_unknown_romfile;
mod test_event_listeners;
mod test_import_rom_source;
mod test_info_fields;
mod test_job_snapshots;
mod test_library_stats;
mod test_library_stats_shared_store;
mod test_mutations;
mod test_ore_details;
mod test_queries;
mod test_safe_filename;
mod test_server;
mod test_sort_plan;
mod test_startup;
mod test_store_index;
mod test_store_index_rewritten_mid_request;
mod test_tmp_directory;
mod test_upload_alloy;
mod test_upload_dat;
mod test_upload_ird;
mod test_upload_rom_outcome;
mod test_uploads;
mod test_url_filename;
mod test_watcher;
mod test_watcher_batch;
mod test_watcher_readings;
