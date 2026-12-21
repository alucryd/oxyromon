//! An imported patch remains authoritative for export. Its verified delta
//! is a child romfile, never an additional step in the patch chain.

use super::*;
use crate::{
    archive::AsArchive,
    chd::{ChdType, ToRdsk, ToRiff},
    gdi::{is_gdi_name, order_gdi_track_roms},
    nsz::{AsNsz, ToNsp},
    ore::{AsOre, ore_to_files},
    rvz::AsRvz,
    transcode::romfile_as_chd,
    wux::disc_to_wud,
    xso::AsXso,
};
use alloy::delta::EXTENSION as FLUX_EXTENSION;
use anyhow::bail;

async fn source(
    connection: &mut SqliteConnection,
    bar: &ProgressBar,
    rom: &Rom,
    custom_extension: Option<&str>,
    dir: &Path,
) -> Result<PathBuf> {
    let id = rom.romfile_id.context("the source ROM is missing")?;
    let stored = find_romfile_by_id(connection, id).await;
    let file = stored.as_common(connection).await?;
    let extension = file
        .path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_lowercase();
    let original = match extension.as_str() {
        ZIP_EXTENSION | SEVENZIP_EXTENSION => {
            file.as_archive(bar, Some(rom))
                .await?
                .into_iter()
                .next()
                .context("ROM missing from its archive")?
                .to_common(bar, &dir)
                .await?
        }
        ORE_EXTENSION => {
            let ore = file.as_ore()?;
            let roms = find_roms_by_romfile_id(connection, id).await;
            let files = ore_to_files(bar, &ore, &roms, dir).await?;
            return crate::export_roms::resolve_ore_extracted_path(&files, dir, rom, roms.len());
        }
        CHD_EXTENSION => {
            let chd = romfile_as_chd(connection, &stored).await?;
            match chd.chd_type {
                ChdType::Dvd => chd.to_iso(bar, &dir).await?.romfile,
                ChdType::Hd => chd.to_rdsk(bar, &dir).await?.romfile,
                ChdType::Ld => chd.to_riff(bar, &dir).await?.romfile,
                ChdType::Cd => {
                    let tracks = find_roms_by_romfile_id(connection, id).await;
                    let mut tracks: Vec<&Rom> = tracks.iter().collect();
                    let game_roms = find_roms_by_game_id_no_parents(connection, rom.game_id).await;
                    let files = match game_roms.iter().find(|rom| is_gdi_name(&rom.name)) {
                        // a CUE/BIN extraction cuts a GDI set's tracks elsewhere, and only the
                        // sheet tells their order
                        Some(sheet) => {
                            let sheet_id = sheet
                                .romfile_id
                                .context("the game's GDI sheet is missing")?;
                            let sheet = find_romfile_by_id(connection, sheet_id)
                                .await
                                .as_common(connection)
                                .await?;
                            tracks = order_gdi_track_roms(&tracks, &sheet.path)?;
                            chd.to_gdi(bar, &dir, Some(sheet), &tracks, true)
                                .await?
                                .track_romfiles
                        }
                        None => {
                            chd.to_cue_bin(bar, &dir, None, &[], true)
                                .await?
                                .bin_romfiles
                        }
                    };
                    let index = tracks
                        .iter()
                        .position(|track| track.id == rom.id)
                        .context("track missing from its CHD")?;
                    files
                        .into_iter()
                        .nth(index)
                        .context("track missing from its CHD")?
                }
            }
        }
        NSZ_EXTENSION => file.as_nsz()?.to_nsp(bar, &dir).await?.romfile,
        WUX_EXTENSION | WUA_EXTENSION => {
            disc_to_wud(bar, file, &dir.join(&rom.name)).await?.romfile
        }
        RVZ_EXTENSION => file.as_rvz()?.to_iso(bar, &dir).await?.romfile,
        CSO_EXTENSION | ZSO_EXTENSION => file.as_xso().await?.to_iso(bar, &dir).await?.romfile,
        // a ROM is kept as it is under its own extension, or its system's
        _ if Path::new(&rom.name)
            .extension()
            .unwrap_or_default()
            .eq_ignore_ascii_case(OsStr::new(&extension))
            || custom_extension.is_some_and(|custom| custom.eq_ignore_ascii_case(&extension)) =>
        {
            file
        }
        _ => bail!("cannot extract {:?} from {}", rom.name, file),
    };
    Ok(original.path)
}

async fn convert(
    bar: &ProgressBar,
    source: &Path,
    patch: &Path,
    scratch: &Path,
) -> Result<(PathBuf, PathBuf)> {
    let (source, patch, scratch) = (source.to_owned(), patch.to_owned(), scratch.to_owned());
    let length = patch.metadata()?.len();
    run_blocking(bar, length, move |progress| {
        let delta = scratch.join("converted.flux");
        let target = alloy::convert::convert(&source, &patch, &delta, &scratch, progress)?;
        Ok::<_, alloy::Error>((delta, target))
    })
    .await
}

pub(super) async fn companion(
    connection: &mut SqliteConnection,
    patch: &crate::model::Patch,
) -> Option<Romfile> {
    find_romfiles_by_parent_id(connection, patch.romfile_id)
        .await
        .into_iter()
        .find(|file| file.romfile_type == RomfileType::Patch as i64)
}

async fn store(
    connection: &mut SqliteConnection,
    bar: &ProgressBar,
    patch: &crate::model::Patch,
    parent: &CommonRomfile,
    delta: &Path,
    system_id: i64,
) -> Result<()> {
    let extension = if patch.index == 0 {
        FLUX_EXTENSION.to_owned()
    } else {
        format!("{FLUX_EXTENSION}{}", patch.index)
    };
    let path = parent.path.with_extension(extension);
    let child = companion(connection, patch).await;
    if path.try_exists()? {
        let Some(existing) = &child else {
            bail!("{} already exists", path.display())
        };
        if existing.as_common(connection).await?.path != path {
            bail!("{} already exists", path.display());
        }
    }
    let file = CommonRomfile::from_path(&delta)?
        .rename(bar, &path, false)
        .await?;
    if let Some(child) = child {
        file.update(connection, bar, child.id).await?;
    } else {
        let mut transaction = begin_transaction(connection).await;
        let id = file
            .create(&mut transaction, bar, RomfileType::Patch, Some(system_id))
            .await?;
        update_romfile_parent(&mut transaction, id, Some(patch.romfile_id)).await;
        commit_transaction(transaction).await;
    }
    Ok(())
}

/// Replay in export order. The reference decoder has already written the
/// next patch's source, so no intermediate image needs a second decode.
pub(super) async fn refresh(
    connection: &mut SqliteConnection,
    bar: &ProgressBar,
    rom: &Rom,
    system_id: i64,
    replaced: Option<i64>,
) -> Result<()> {
    let patches = find_patches_by_rom_id(connection, rom.id).await;
    // Replacing an earlier patch invalidates all later deltas, even if
    // the replacement cannot be decoded.
    if let Some(index) = replaced {
        for patch in patches.iter().filter(|p| p.index >= index) {
            // Recipe children are payload files, never derived deltas.
            let parent = find_romfile_by_id(connection, patch.romfile_id).await;
            if !is_recipe(Path::new(&parent.path))
                && let Some(file) = companion(connection, patch).await
            {
                let old = file.as_common(connection).await?;
                if old.path.try_exists()? {
                    old.delete(bar, true).await?;
                }
                delete_romfile_by_id(connection, file.id).await;
            }
        }
    }
    // A delta already on disk stays valid until its patch or an earlier one
    // is replaced, which deleted it above; replay only up to the last one
    // missing, the earlier targets still being its source.
    let mut chain = Vec::new();
    for patch in patches {
        let parent = find_romfile_by_id(connection, patch.romfile_id)
            .await
            .as_common(connection)
            .await?;
        if is_recipe(&parent.path) {
            continue;
        }
        let stored = match companion(connection, &patch).await {
            Some(file) => file.as_common(connection).await?.path.try_exists()?,
            None => false,
        };
        chain.push((patch, parent, stored));
    }
    let Some(last) = chain.iter().rposition(|(.., stored)| !stored) else {
        return Ok(());
    };
    chain.truncate(last + 1);
    let tmp = create_tmp_directory(connection).await?;
    let input = create_tmp_directory_in(tmp.path()).await?;
    let system = find_system_by_id(connection, system_id).await;
    let custom_extension = system.custom_extension.as_deref();
    let mut current = source(connection, bar, rom, custom_extension, input.path()).await?;
    let mut previous = None;
    for (patch, parent, stored) in chain {
        let scratch = create_tmp_directory_in(tmp.path()).await?;
        let (delta, target) = match convert(bar, &current, &parent.path, scratch.path()).await {
            Ok(delta) => delta,
            Err(error)
                if previous.is_none()
                    && matches!(
                        error.downcast_ref::<alloy::Error>(),
                        Some(alloy::Error::WrongSource(_))
                    ) =>
            {
                // Match export-roms' first-patch retry for headerless BPS.
                let Some(header) = find_header_by_system_id(connection, system_id).await else {
                    return Err(error);
                };
                let rules = find_rules_by_header_id(connection, header.id).await;
                let stripped = tmp.path().join("headerless");
                if !crate::export_roms::write_rom_file(
                    bar,
                    &current,
                    &stripped,
                    Some((&header, &rules)),
                    rom,
                    false,
                )
                .await?
                {
                    return Err(error);
                }
                convert(bar, &stripped, &parent.path, scratch.path()).await?
            }
            Err(error) => return Err(error),
        };
        // A filename collision here need not prevent the next conversion.
        if !stored
            && let Err(error) = store(connection, bar, &patch, &parent, &delta, system_id).await
        {
            print_warning(
                bar,
                &format!("Could not store delta for {parent}: {error:#}"),
            );
        }
        current = target;
        previous = Some(scratch);
    }
    Ok(())
}
