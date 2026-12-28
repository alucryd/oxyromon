//! Notifications bell + popover.

use leptos::prelude::*;

use crate::state::AppState;

/// Ties the popover to its trigger. Only one bell exists, in the navbar.
const TRIGGER_ID: &str = "notifications-trigger";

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
                                <small style="color: var(--wa-color-text-quiet);">
                                    // `sync` keeps it counting up while the
                                    // panel is open, so a list left on screen
                                    // does not go stale.
                                    <wa-relative-time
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
