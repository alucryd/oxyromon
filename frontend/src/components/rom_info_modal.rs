//! ROM info modal: what the ROM is, what it weighs, the hashes its DAT
//! declares, the ROM file it lives in and that file's format, all already
//! in the row it was opened from. When that file is an ORE, it also asks the
//! server what the ORE records about itself and what rebuilding it would
//! change.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{fetch_ore_details, report_error};
use crate::components::info::{InfoBytes, InfoPending, InfoRow, Mono, romfile_format};
use crate::model::{OreDetails, Rom};
use crate::state::AppState;
use crate::ui::Modal;

/// One hash, or nothing when the DAT does not declare it: some do not,
/// and a missing hash is a fact about the DAT, not an error.
#[component]
fn HashLine(label: &'static str, value: Option<String>) -> impl IntoView {
    value.map(|value| {
        view! {
            <InfoRow label=label>
                <Mono>{value}</Mono>
            </InfoRow>
        }
    })
}

/// A line of a list under a small heading: what it is on the left, its
/// figure on the right.
#[component]
fn ListLine(children: Children, bytes: Option<i64>) -> impl IntoView {
    view! {
        <div class="wa-split wa-gap-m">
            <small>{children()}</small>
            {bytes.map(|bytes| view! { <small><InfoBytes value=bytes/></small> })}
        </div>
    }
}

/// What an ORE records about itself: first whether rebuilding it today
/// would change it, then how it was written, how it stores what it holds,
/// what its writer did and the hashes it records.
fn ore_facts(details: OreDetails) -> impl IntoView {
    let OreDetails {
        tool,
        media,
        platform,
        file_name,
        profile,
        codec,
        level,
        group_size,
        chunker,
        size,
        file_size,
        records,
        store,
        file_index,
        decrypt_policy,
        ticket,
        areas,
        ledger,
        identity,
        outdated,
    } = details;
    let heading = |text: &'static str| {
        view! { <small class="wa-font-weight-semibold">{text}</small> }
    };
    view! {
        <div class="wa-stack wa-gap-m">
            {if outdated.is_empty() {
                view! {
                    <div class="wa-flank wa-gap-s wa-align-items-center">
                        <wa-icon name="circle-check"></wa-icon>
                        <small>"As it would be written today"</small>
                    </div>
                }
                    .into_any()
            } else {
                view! {
                    <wa-callout variant="warning" size="small">
                        <wa-icon slot="icon" name="triangle-exclamation"></wa-icon>
                        <strong>"Rebuilding it today would change it"</strong>
                        <ul style="margin: 0;">
                            {outdated.into_iter().map(|reason| view! { <li>{reason}</li> }).collect_view()}
                        </ul>
                    </wa-callout>
                }
                    .into_any()
            }}

            <div class="wa-stack wa-gap-xs">
                <InfoRow label="Writer"><Mono>{tool}</Mono></InfoRow>
                <InfoRow label="Holds">
                    {format!("{platform} {media}")}
                    {file_name.map(|name| view! { " " <Mono>{name}</Mono> })}
                </InfoRow>
                <InfoRow label="Size"><InfoBytes value=size/></InfoRow>
                <InfoRow label="Stored">
                    <InfoBytes value=file_size/>
                    {format!(", {records} records")}
                </InfoRow>
                <InfoRow label="Encoding">
                    {format!("{profile} profile, {codec} level {level}, ")}
                    <InfoBytes value=group_size/>
                    {format!(" groups, {chunker}")}
                </InfoRow>
                <InfoRow label="Store">
                    {match store {
                        Some(uuid) => view! { "Thin, in " <Mono>{uuid}</Mono> }.into_any(),
                        None => "Standalone".into_any(),
                    }}
                </InfoRow>
                <InfoRow label="File Index">{if file_index { "Yes" } else { "No" }}</InfoRow>
                {decrypt_policy
                    .map(|policy| view! { <InfoRow label="Encryption">{policy}</InfoRow> })}
                {ticket.map(|ticket| view! { <InfoRow label="Ticket"><Mono>{ticket}</Mono></InfoRow> })}
            </div>

            <div class="wa-stack wa-gap-3xs">
                {heading("Areas")}
                {areas
                    .into_iter()
                    .map(|area| {
                        let mut text = format!("{} \u{d7}{}", area.kind, area.count);
                        if let Some(codec) = area.codec {
                            text += &format!(", {codec}");
                        }
                        if let Some(key) = area.keyreq {
                            text += &format!(", needs {key}");
                        }
                        view! { <ListLine bytes=Some(area.bytes)><Mono>{text}</Mono></ListLine> }
                    })
                    .collect_view()}
            </div>

            <div class="wa-stack wa-gap-3xs">
                {heading("Writer Steps")}
                {ledger
                    .into_iter()
                    .map(|step| {
                        let verified = if step.verified { ", verified" } else { "" };
                        view! {
                            <ListLine bytes=step.bytes>
                                <Mono>{step.id}</Mono>
                                {verified}
                            </ListLine>
                        }
                    })
                    .collect_view()}
            </div>

            <div class="wa-stack wa-gap-3xs">
                {heading("Recorded Hashes")}
                {identity
                    .into_iter()
                    .map(|hash| {
                        view! {
                            <div class="wa-stack wa-gap-0">
                                <small style="color: var(--wa-color-text-quiet);">
                                    {format!("{} of {}", hash.algo, hash.view)}
                                </small>
                                // a BLAKE3 is wider than the dialog
                                <code style="font-size: var(--wa-font-size-xs); overflow-wrap: anywhere;">
                                    {hash.value}
                                </code>
                            </div>
                        }
                    })
                    .collect_view()}
            </div>
        </div>
    }
}

/// The ORE a ROM lives in, asked when the modal shows that ROM: each
/// opening shows it anew, so its answer is never another ROM's.
#[component]
fn OreSection(rom_id: i64) -> impl IntoView {
    let state = expect_context::<AppState>();
    let details = RwSignal::new(Option::<OreDetails>::None);
    let failed = RwSignal::new(false);
    spawn_local(async move {
        match fetch_ore_details(rom_id).await {
            // gone with the ROM it was asked for: a reopen asks again
            Ok(Some(fetched)) => _ = details.try_set(Some(fetched)),
            Ok(None) => _ = failed.try_set(true),
            Err(e) => {
                _ = failed.try_set(true);
                report_error(state.notifier, "Loading ORE information", &e);
            }
        }
    });
    view! {
        <wa-divider></wa-divider>
        <div class="wa-stack wa-gap-xs">
            <div class="wa-flank wa-gap-s wa-align-items-center">
                <wa-icon name="database"></wa-icon>
                <span class="wa-font-weight-semibold">"ORE"</span>
            </div>
            {move || match details.get() {
                Some(details) => ore_facts(details).into_any(),
                None => view! { <InfoPending failed=failed/> }.into_any(),
            }}
        </div>
    }
}

/// The modal itself, driven by `open` and `target`.
#[component]
pub fn RomInfoModal(open: RwSignal<bool>, target: RwSignal<Option<Rom>>) -> impl IntoView {
    view! {
        <Modal
            open=open
            title=Signal::derive(move || {
                target
                    .with(|rom| rom.as_ref().map(|rom| rom.name.clone()).unwrap_or_default())
            })
            // wide enough for an ORE's store and hashes
            size="md"
        >
            {move || {
                target.get().map(|rom| {
                    let missing = rom.romfile.is_none();
                    let crc = rom.crc.clone();
                    let md5 = rom.md5.clone();
                    let sha1 = rom.sha1.clone();
                    let is_ore = rom
                        .romfile
                        .as_ref()
                        .is_some_and(|romfile| romfile.path.ends_with(".ore"));
                    let rom_id = rom.id;
                    view! {
                        <div class="wa-stack wa-gap-l">
                            <div class="wa-stack wa-gap-xs">
                                <InfoRow label="Size"><InfoBytes value=rom.size/></InfoRow>
                                <HashLine label="CRC" value=crc/>
                                <HashLine label="MD5" value=md5/>
                                <HashLine label="SHA1" value=sha1/>
                            </div>

                            <wa-divider></wa-divider>

                            <Show
                                when=move || !missing
                                fallback=move || {
                                    view! {
                                        <div class="wa-flank wa-gap-s wa-align-items-center">
                                            <wa-icon name="circle-exclamation"></wa-icon>
                                            <span>
                                                "No ROM file holds it: this ROM is still wanted."
                                            </span>
                                        </div>
                                    }
                                }
                            >
                                <div class="wa-stack wa-gap-xs">
                                    <div class="wa-flank wa-gap-s wa-align-items-center">
                                        <wa-icon name="folder-open"></wa-icon>
                                        <span class="wa-font-weight-semibold">"ROM File"</span>
                                    </div>
                                    {rom
                                        .romfile
                                        .clone()
                                        .map(|romfile| {
                                            let format = romfile_format(&romfile.path);
                                            view! {
                                                <div class="wa-stack wa-gap-xs">
                                                    <InfoRow label="Path"><Mono>{romfile.server_path.unwrap_or(romfile.path)}</Mono></InfoRow>
                                                    <InfoRow label="Format">
                                                        <wa-badge appearance="outlined" pill="">
                                                            {format}
                                                        </wa-badge>
                                                    </InfoRow>
                                                    <InfoRow label="File Size">
                                                        <InfoBytes value=romfile.size/>
                                                    </InfoRow>
                                                </div>
                                            }
                                        })}
                                </div>
                            </Show>
                            {(!missing).then(|| view! { <Identify rom_id=rom_id/> })}
                            {is_ore.then(|| view! { <OreSection rom_id=rom_id/> })}
                        </div>
                    }
                })
            }}
        </Modal>
    }
}

/// Hashing a disc can take minutes. Only start when asked.
#[component]
fn Identify(rom_id: i64) -> impl IntoView {
    let busy = RwSignal::new(false);
    let result = RwSignal::new(String::new());
    let inspect = move |_| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        result.set(String::new());
        spawn_local(async move {
            let text = crate::api::identify(rom_id)
                .await
                .unwrap_or_else(|e| format!("Identification failed — {e}"));
            _ = result.try_set(text);
            _ = busy.try_set(false);
        });
    };
    view! {
        <wa-button on:click=inspect prop:loading=move || busy.get()>"Identify stored file"</wa-button>
        <Show when=move || result.with(|s| !s.is_empty())>
            <pre style="white-space:pre-wrap;overflow-wrap:anywhere">{move || result.get()}</pre>
        </Show>
    }
}
