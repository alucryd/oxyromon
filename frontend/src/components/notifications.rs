//! Notifications bell + popover.

use leptos::prelude::*;

use crate::model::{FileReport, ImportReport, ImportedFile};
use crate::state::{AppState, ImportAction};
use crate::ui::locale;

/// Ties the popover to its trigger. Only one bell exists, in the navbar.
const TRIGGER_ID: &str = "notifications-trigger";

/// A ROM import's next step and, when it had several files, what became of each.
#[component]
fn ImportDetails(import: ImportReport) -> impl IntoView {
    let state = expect_context::<AppState>();
    let action = ImportAction::of(&import).map(|action| {
        view! {
            <div>
                <wa-button size="small" data-popover="close" on:click=move |_| action.run(state)>
                    {action.label()}
                </wa-button>
            </div>
        }
    });
    let unmatched = import.is_missing_dat().then_some(
        "No imported DAT lists what has no match. Check that you have the DAT of its system, and a recent one.",
    );
    let show_details = import.file_count > 1 || import.member_count > 1 || import.game_count > 1;
    let games = (import.game_count > 1).then(|| {
        import
            .games
            .iter()
            .map(|game| {
                let show = ImportAction::ShowGame {
                    system_id: game.system_id,
                    game_id: game.id,
                };
                let state_word = match (game.new, game.complete) {
                    (true, _) => " · New game",
                    (false, true) => "",
                    (false, false) => " · Incomplete",
                };
                view! {
                    <li>
                        <wa-button
                            size="small"
                            appearance="plain"
                            data-popover="close"
                            on:click=move |_| show.run(state)
                        >
                            "Show " {game.name.clone()}
                        </wa-button>
                        {state_word}
                    </li>
                }
            })
            .collect_view()
    });
    let details = show_details.then(|| {
        view! {
            <details class="import-details">
                <summary>"Details"</summary>
                <ul>{games} {import.files.iter().map(file_line).collect_view()}</ul>
                {omitted(import.game_count, import.games.len(), "games")}
                {omitted(import.file_count, import.files.len(), "files")}
            </details>
        }
    });
    view! {
        {unmatched.map(|hint| view! { <small>{hint}</small> })}
        {action}
        {details}
    }
}

/// "and 12 more files", when the server listed only some of them.
fn omitted(count: usize, listed: usize, noun: &str) -> Option<AnyView> {
    let omitted = count.saturating_sub(listed);
    (omitted > 0).then(|| view! { <div>{format!("and {omitted} more {noun}")}</div> }.into_any())
}

/// The files of a check that need a look, with what to do about them.
#[component]
fn ReportDetails(report: FileReport) -> impl IntoView {
    report
        .sections
        .into_iter()
        .map(|section| {
            let omitted = omitted(section.count, section.files.len(), "files");
            let files = section.files.into_iter().map(|file| {
                view! { <li><code>{file.path}</code> " · " {file.reason}</li> }
            });
            view! {
                <details class="import-details">
                    <summary>{format!("{} ({})", section.label, section.count)}</summary>
                    <ul>{files.collect_view()}</ul>
                    {omitted}
                </details>
                <small>{section.next_step}</small>
            }
        })
        .collect_view()
}

fn file_line(file: &ImportedFile) -> AnyView {
    let reason = file.reason.as_ref().map(|reason| format!(": {reason}"));
    let members = (file.members.len() > 1).then(|| {
        view! {
            <ul>{file.members.iter().map(file_line).collect_view()}</ul>
            {omitted(file.member_count, file.members.len(), "files in it")}
        }
    });
    view! {
        <li>
            {file.name.clone()} " · " {file.outcome.label()} {reason}
            {members}
        </li>
    }
    .into_any()
}

#[component]
pub fn NotificationsButton() -> impl IntoView {
    let state = expect_context::<AppState>();
    let notifications = state.notifier.notifications;

    let jobs = state.active_jobs;
    let active = move || jobs.with(Vec::len);
    let count = move || notifications.with(Vec::len);
    let has_any = move || count() != 0;
    let title = move || {
        jobs.with(|jobs| {
            let Some(job) = jobs.iter().find(|job| job.running).or_else(|| jobs.first()) else {
                return "Notifications".to_string();
            };
            let status = if job.running { "Running" } else { "Queued" };
            format!("{status} #{} · {}", job.id, job.label)
        })
    };

    view! {
        <div class="notifications">
            <wa-button id=TRIGGER_ID appearance="plain" title=title aria-label=title>
                <Show when=move || active() != 0 fallback=|| view! { <wa-icon name="bell" label="Notifications"></wa-icon> }>
                    <wa-spinner label="Active jobs"></wa-spinner>
                    <span class="active-count" aria-live="polite">
                        {move || format!("{} {}", active(), if active() == 1 { "job" } else { "jobs" })}
                    </span>
                </Show>
            </wa-button>
            <Show when=move || has_any() && active() == 0>
                <wa-badge class="notifications-count" variant="danger" pill="">
                    {move || if count() > 99 { "99+".to_string() } else { count().to_string() }}
                </wa-badge>
            </Show>
        </div>

        // Anchoring to the trigger by id lets the popover open, close on an
        // outside click and position itself. It also renders in the top layer,
        // which is what keeps it out of the navbar's `overflow-x: auto` clip.
        <wa-popover
            class="notifications-popover"
            for=TRIGGER_ID
            placement="bottom-end"
            without-arrow=""
        >
            <div class="panel-header">
                <span>Notifications</span>
                <Show when=move || has_any()>
                    <wa-button
                        appearance="plain"
                        size="small"
                        on:click=move |_| notifications.set(Vec::new())
                    >
                        Clear history
                    </wa-button>
                </Show>
            </div>
            <div class="notifications-list">
                <For each=move || jobs.get() key=|job| job.clone() let:job>
                    <div class="notification active-job">
                        <div>
                            <strong>{if job.running { "Running" } else { "Queued" }} " #" {job.id}</strong>
                            <div>{job.label}</div>
                        </div>
                    </div>
                </For>
                <Show
                    when=move || has_any() || active() != 0
                    fallback=|| {
                        view! {
                            <p style="padding: var(--wa-space-m); text-align: center; color: var(--wa-color-text-quiet);">
                                No notifications
                            </p>
                        }
                    }
                >
                    <For each=move || notifications.get() key=|n| n.id let:notification>
                        <div class="notification">
                            <wa-icon
                                name=notification.kind.icon()
                                style=format!(
                                    "color: var(--wa-color-{}-fill-loud); margin-block-start: 0.25rem;",
                                    notification.kind.variant(),
                                )
                            ></wa-icon>
                            <div class="wa-stack wa-gap-3xs">
                                <span>{notification.message.clone()}</span>
                                {notification.import.clone().map(|import| view! { <ImportDetails import /> })}
                                {notification.report.clone().map(|report| view! { <ReportDetails report /> })}
                                <small style="color: var(--wa-color-text-quiet);">
                                    // `sync` keeps it counting up while the
                                    // panel is open, so a list left on screen
                                    // does not go stale.
                                    <wa-relative-time
                                        lang=locale()
                                        date=notification.time.clone()
                                        sync=""
                                    ></wa-relative-time>
                                </small>
                            </div>
                        </div>
                    </For>
                </Show>
            </div>
        </wa-popover>
    }
}
