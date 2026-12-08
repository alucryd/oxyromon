//! Import oxyromon-metadata annotation files, which tell `sort-roms` the
//! languages and refresh rates a release ships when its DAT name says
//! nothing, or says otherwise. Entries are keyed by ROM SHA1, so a DAT that
//! renames a game leaves the annotations matching.

use super::database::*;
use super::import_clone_lists::{get_release_group, split_release_group};
use super::model::*;
use super::progress::*;
use anyhow::{Context, Result};
use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

/// The refresh rates an annotation may give a release: `50/60` is selectable,
/// the PAL60 case
const REFRESH_RATES: &[&str] = &["50", "60", "50/60"];

pub fn subcommand() -> Command {
    Command::new("import-metadata")
        .about("Import oxyromon-metadata annotations into oxyromon")
        .arg(
            Arg::new("METADATA")
                .help("Set the metadata files or directories to import")
                .required(true)
                .num_args(1..)
                .index(1)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("FORCE")
                .short('f')
                .long("force")
                .help("Force import of annotations already imported")
                .required(false)
                .action(ArgAction::SetTrue),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let force = matches.get_flag("FORCE");
    for path in matches.get_many::<PathBuf>("METADATA").unwrap() {
        for path in expand_directory(progress_bar, path)? {
            import_annotations(connection, progress_bar, &path, force).await?;
        }
    }
    Ok(())
}

/// The JSON files a metadata path holds: itself when it is a file, its JSON
/// files by name when it is a directory
fn expand_directory(progress_bar: &ProgressBar, path: &Path) -> Result<Vec<PathBuf>> {
    if !path.is_dir() {
        return Ok(vec![path.to_path_buf()]);
    }
    let entries = std::fs::read_dir(path)
        .with_context(|| format!("Failed to read directory \"{}\"", path.display()))?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            (path.is_file() && path.extension().is_some_and(|ext| ext == "json")).then_some(path)
        })
        .collect();
    files.sort();
    if files.is_empty() {
        print_skip(
            progress_bar,
            &format!("No JSON files in \"{}\", skipping", path.display()),
        );
    }
    Ok(files)
}

/// Import one annotation file for the system its name gives, replacing the
/// system's previous annotations. Returns the number of releases imported,
/// or None when the file was skipped.
async fn import_annotations(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &Path,
    force: bool,
) -> Result<Option<usize>> {
    print_header(progress_bar, &format!("Importing \"{}\"", path.display()));
    let file =
        File::open(path).with_context(|| format!("Failed to open \"{}\"", path.display()))?;
    let annotations: AnnotationsJson = serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("Failed to parse \"{}\"", path.display()))?;
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .with_context(|| format!("Failed to read the name of \"{}\"", path.display()))?;
    let version = &annotations.version;

    let (system_name, release_group) = split_release_group(name);
    let Some(system) = find_system_by_name(connection, system_name).await else {
        print_skip(
            progress_bar,
            &format!("No system is named \"{system_name}\", skipping"),
        );
        return Ok(None);
    };
    if let (Some(release_group), Some(system_release_group)) = (
        release_group,
        system.url.as_deref().and_then(get_release_group),
    ) && release_group != system_release_group
    {
        print_skip(
            progress_bar,
            &format!(
                "\"{}\" is a {release_group} annotation, but the system's DAT is from {system_release_group}, skipping",
                name
            ),
        );
        return Ok(None);
    }
    // the system and group belong to the file name: say when the file
    // repeats them differently, and go with the name
    if let Some(json_system) = annotations
        .system
        .as_deref()
        .filter(|json_system| *json_system != system_name)
    {
        print_warning(
            progress_bar,
            &format!("The file is named for \"{system_name}\", it names \"{json_system}\""),
        );
    }
    if let Some(json_group) = annotations
        .group
        .as_deref()
        .filter(|json_group| Some(*json_group) != release_group)
    {
        print_warning(
            progress_bar,
            &format!(
                "The file is named for {}, it names {json_group}",
                release_group.unwrap_or("no release group")
            ),
        );
    }
    if !force
        && find_annotation_version_by_system_id(connection, system.id)
            .await
            .as_ref()
            == Some(version)
    {
        print_skip(
            progress_bar,
            &format!("\"{name}\" ({version}) is already imported, skipping"),
        );
        return Ok(None);
    }

    let mut transaction = begin_transaction(connection).await;
    delete_annotation_by_system_id(&mut transaction, system.id).await;
    let annotation_id = create_annotation(
        &mut transaction,
        name,
        version,
        system.id,
        annotations.video_standard,
    )
    .await;
    let mut release_count = 0;
    let mut skipped_count = 0;
    for release in &annotations.releases {
        let sha1s: Vec<String> = release
            .sha1
            .iter()
            .map(|sha1| sha1.trim().to_lowercase())
            .collect();
        let refresh_rate = release
            .refresh_rate
            .as_deref()
            .filter(|refresh_rate| REFRESH_RATES.contains(refresh_rate));
        let languages: Vec<String> = release
            .languages
            .iter()
            .filter_map(|language| clean_language(language))
            .collect();
        // a release is its SHA1s: without one, or with one that isn't a
        // SHA1, there is nothing to match on, and a refresh rate that is
        // none of the three says nobody checked it
        if sha1s.is_empty()
            || sha1s
                .iter()
                .any(|sha1| sha1.len() != 40 || !sha1.bytes().all(|byte| byte.is_ascii_hexdigit()))
            || release.refresh_rate.is_some() != refresh_rate.is_some()
        {
            skipped_count += 1;
            continue;
        }
        // one row per SHA1: a release matches a game holding all of them
        for sha1 in &sha1s {
            create_annotation_release(
                &mut transaction,
                annotation_id,
                sha1,
                &release.name,
                &languages.join(","),
                refresh_rate,
            )
            .await;
        }
        release_count += 1;
    }
    commit_transaction(transaction).await;

    print_success(
        progress_bar,
        &format!("Imported {release_count} releases for \"{}\"", system.name),
    );
    if skipped_count > 0 {
        print_info(
            progress_bar,
            &format!(
                "Skipped {skipped_count} releases without a SHA1, with one we can't read or with an unknown refresh rate"
            ),
        );
    }
    Ok(Some(release_count))
}

/// An annotated language code as the DAT names write them, `En`: anything
/// that isn't two or three letters is left out
fn clean_language(language: &str) -> Option<String> {
    let language = language.trim();
    let letters = language.bytes().all(|byte| byte.is_ascii_alphabetic());
    if !letters || language.len() < 2 || language.len() > 3 {
        return None;
    }
    let mut cleaned = language[..1].to_ascii_uppercase();
    cleaned.push_str(&language[1..].to_ascii_lowercase());
    Some(cleaned)
}

#[cfg(test)]
mod tests;
