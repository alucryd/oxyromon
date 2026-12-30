mod api;
mod app;
mod components;
mod link;
mod model;
mod notify;
mod page;
mod sse;
mod state;
mod ui;

use leptos::prelude::*;

use crate::app::App;

fn main() {
    console_error_panic_hook::set_once();
    mount_to_body(|| view! { <App /> });
}
