//! Small reusable UI building blocks: the modal dialog, and the windowing used
//! to keep long lists cheap to draw.

use leptos::prelude::*;
use wasm_bindgen::JsValue;

/// Read a `value` property off the element that raised an event.
///
/// Web Awesome's form controls re-dispatch the native `input` and `change`
/// events from the custom element itself, so the target is a `<wa-*>` rather
/// than the `<input>` inside its shadow root — which is why `event_target_value`
/// comes back empty for them.
pub fn control_value(event: &web_sys::Event) -> String {
    event
        .target()
        .and_then(|target| js_sys::Reflect::get(&target, &JsValue::from_str("value")).ok())
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}

/// As [`control_value`], for the `checked` property of a switch or checkbox.
pub fn control_checked(event: &web_sys::Event) -> bool {
    event
        .target()
        .and_then(|target| js_sys::Reflect::get(&target, &JsValue::from_str("checked")).ok())
        .and_then(|checked| checked.as_bool())
        .unwrap_or(false)
}

/// As [`control_value`], for a numeric property such as a split panel's
/// `position`.
pub fn control_number(event: &web_sys::Event, property: &str) -> Option<f64> {
    event
        .target()
        .and_then(|target| js_sys::Reflect::get(&target, &JsValue::from_str(property)).ok())
        .and_then(|value| value.as_f64())
}

/// As [`control_value`], for the tags of a tag input. None when the value is
/// not a list of tags: read as an empty one, it would remove every tag.
pub fn control_tags(event: &web_sys::Event) -> Option<Vec<String>> {
    let value = event
        .target()
        .and_then(|target| js_sys::Reflect::get(&target, &JsValue::from_str("value")).ok())
        .filter(js_sys::Array::is_array)?;
    let tags = js_sys::Array::from(&value);
    Some(tags.iter().filter_map(|tag| tag.as_string()).collect())
}

/// A reactive `matchMedia` query.
///
/// Media queries belong in the stylesheet; this exists for the one case CSS
/// cannot express — swapping the panes between a stack and a set of nested
/// split panels, which is a different tree, not different rules.
pub fn use_media_query(query: &str) -> Signal<bool> {
    let matches = RwSignal::new(false);
    if let Some(list) = web_sys::window()
        .and_then(|window| window.match_media(query).ok())
        .flatten()
    {
        matches.set(list.matches());
        let listener =
            wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::MediaQueryListEvent)>::new(
                move |event: web_sys::MediaQueryListEvent| matches.set(event.matches()),
            );
        let _ = list.add_event_listener_with_callback(
            "change",
            wasm_bindgen::JsCast::unchecked_ref(listener.as_ref()),
        );
        // The app lives for as long as the page does, and so does the query.
        listener.forget();
    }
    matches.into()
}

use crate::state::ROW_HEIGHT;

/// Tracks how far a scroll container has been scrolled and how tall it is, so a
/// long list can draw only the rows that are actually on screen.
///
/// Rows are a fixed [`ROW_HEIGHT`], which is what makes the arithmetic — and
/// therefore a correctly sized scrollbar — possible without measuring anything.
#[derive(Clone, Copy)]
pub struct ScrollWindow {
    scroll_top: RwSignal<f64>,
    viewport: RwSignal<f64>,
}

/// Rows to draw above and below the visible range, so scrolling does not expose
/// blank space before the next render lands.
const OVERSCAN: usize = 8;

impl ScrollWindow {
    pub fn new() -> Self {
        Self {
            scroll_top: RwSignal::new(0.0),
            viewport: RwSignal::new(0.0),
        }
    }

    /// Record the geometry of the scroll container. Call from `on:scroll`, and
    /// once the element exists so the first render is not an empty window. A
    /// hidden container measures nothing, and keeps its place.
    pub fn measure(&self, element: &web_sys::Element) {
        if element.client_height() == 0 {
            return;
        }
        self.scroll_top.set(element.scroll_top() as f64);
        self.viewport.set(element.client_height() as f64);
    }

    /// Scroll to a row. A hidden container gets there by [`Self::restore`].
    pub fn scroll_to(&self, element: &web_sys::Element, row: usize) {
        self.scroll_top.set(row as f64 * ROW_HEIGHT);
        self.restore(element);
    }

    /// Put the container back where it was scrolled, once it is shown again.
    pub fn restore(&self, element: &web_sys::Element) {
        element.set_scroll_top(self.scroll_top.get_untracked() as i32);
        self.measure(element);
    }

    /// Forget how far we were scrolled. The caller resets the element itself,
    /// since the DOM does not report that change back to us.
    pub fn reset(&self) {
        self.scroll_top.set(0.0);
    }

    /// The half-open range of rows to draw out of `total`.
    pub fn range(&self, total: usize) -> (usize, usize) {
        // Filtering can shrink the list before the scroll reset runs. Clamp
        // the old position so even an empty slice starts inside the new list.
        let first = ((self.scroll_top.get() / ROW_HEIGHT).floor() as usize).min(total);
        let start = first.saturating_sub(OVERSCAN);
        // Before the container has been measured, draw a screenful so there is
        // something on the first paint.
        let visible = if self.viewport.get() > 0.0 {
            (self.viewport.get() / ROW_HEIGHT).ceil() as usize
        } else {
            30
        };
        let end = (first + visible + OVERSCAN).min(total);
        (start, end)
    }
}

impl Default for ScrollWindow {
    fn default() -> Self {
        Self::new()
    }
}

/// Spacer that stands in for the rows above or below the drawn window, keeping
/// the scrollbar proportional to the whole list.
#[component]
pub fn Spacer(#[prop(into)] rows: Signal<usize>) -> impl IntoView {
    view! { <div style:height=move || format!("{}px", rows.get() as f64 * ROW_HEIGHT)></div> }
}

/// Preferred width, as the `--width` custom property `<wa-dialog>` reads.
fn dialog_width(size: &str) -> &'static str {
    match size {
        "xs" => "24rem",
        "sm" => "28rem",
        "md" => "32rem",
        "lg" => "42rem",
        _ => "56rem", // xl and default
    }
}

/// Modal dialog.
///
/// A thin wrapper over `<wa-dialog>`, which brings the focus trap, the Escape
/// handling and the labelling that the hand rolled version never had.
///
/// `open` is driven as a property rather than an attribute so the element sees
/// it the moment it changes, and the dialog reports its own closing back
/// through `wa-after-hide` — that is what catches Escape and the close button,
/// which the dialog handles without asking us.
#[component]
pub fn Modal(
    open: RwSignal<bool>,
    #[prop(into)] title: Signal<String>,
    #[prop(optional, into)] size: String,
    children: ChildrenFn,
) -> impl IntoView {
    let width = format!("--width: {}", dialog_width(&size));
    view! {
        <wa-dialog
            label=move || title.get()
            prop:open=move || open.get()
            light-dismiss=""
            style=width
            // A `<wa-select>` or `<wa-dropdown>` inside fires its own
            // `wa-after-hide` when it closes, which bubbles up to here: only
            // the dialog's own means the dialog closed.
            on:wa-after-hide=move |ev: web_sys::Event| {
                if ev.target() == ev.current_target() {
                    open.set(false);
                }
            }
        >
            // Only build the contents while the dialog is actually open. Until
            // the Web Awesome script has upgraded it, `<wa-dialog>` is just an
            // unknown inline element, so anything inside a closed one would
            // spill onto the page for as long as that takes.
            <Show when=move || open.get()>{children()}</Show>
        </wa-dialog>
    }
}

/// The confirmation before deleting something: what is about to go, then what
/// will happen to it, one line per consequence.
///
/// `effects` pairs an icon with its sentence. Every icon must be listed in
/// `scripts/fetch-webawesome.sh`, or it renders nothing.
#[component]
pub fn DeleteDialog(
    open: RwSignal<bool>,
    title: &'static str,
    #[prop(into)] name: Signal<String>,
    #[prop(into)] detail: Signal<String>,
    effects: &'static [(&'static str, &'static str)],
    on_confirm: Callback<()>,
) -> impl IntoView {
    view! {
        <Modal open=open title=Signal::derive(move || title.to_string()) size="sm">
            <div class="wa-stack wa-gap-l">
                <div class="wa-flank wa-gap-m wa-align-items-center">
                    <div class="delete-badge wa-cluster wa-justify-content-center wa-align-items-center">
                        <wa-icon name="trash"></wa-icon>
                    </div>
                    <div class="wa-stack wa-gap-3xs">
                        <span class="delete-name">{move || name.get()}</span>
                        <small class="wa-color-text-quiet">{move || detail.get()}</small>
                    </div>
                </div>
                <ul class="delete-effects wa-stack wa-gap-s">
                    {effects
                        .iter()
                        .map(|(icon, text)| {
                            view! {
                                <li class="wa-flank wa-gap-s">
                                    <wa-icon name=*icon></wa-icon>
                                    <span>{*text}</span>
                                </li>
                            }
                        })
                        .collect_view()}
                </ul>
            </div>
            <wa-button slot="footer" appearance="plain" on:click=move |_| open.set(false)>
                Cancel
            </wa-button>
            <wa-button
                slot="footer"
                variant="danger"
                on:click=move |_| {
                    on_confirm.run(());
                    open.set(false);
                }
            >
                <wa-icon slot="start" name="trash"></wa-icon>
                Delete
            </wa-button>
        </Modal>
    }
}

/// Where a dialog takes its one file: clicked to browse or dropped onto, and
/// showing the file once there is one.
///
/// `input_ref` is the hidden `<input>`, which the dialog clears once the file
/// is uploaded so that the same one can be picked again.
#[component]
pub fn Dropzone(
    icon: &'static str,
    hint: &'static str,
    #[prop(optional)] accept: Option<&'static str>,
    selected: RwSignal<Option<web_sys::File>>,
    input_ref: NodeRef<leptos::html::Input>,
) -> impl IntoView {
    let choose = Callback::new(move |files: Vec<web_sys::File>| {
        if let Some(file) = files.into_iter().next() {
            selected.set(Some(file));
        }
    });
    view! {
        <FileTarget icon=icon accept=accept choose=choose input_ref=input_ref>
            <Show
                when=move || selected.get().is_some()
                fallback=move || {
                    view! {
                        <span>Click or drop a file here</span>
                        <small style="color: var(--wa-color-text-quiet);">{hint}</small>
                    }
                }
            >
                {move || {
                    selected
                        .get()
                        .map(|file| {
                            view! {
                                <span style="font-weight: var(--wa-font-weight-semibold);">
                                    {file.name()}
                                </span>
                                <small style="color: var(--wa-color-text-quiet);">
                                    <wa-format-bytes value=file.size()></wa-format-bytes>
                                </small>
                            }
                        })
                }}
            </Show>
        </FileTarget>
    }
}

/// The click-or-drop target itself, whose `children` say what it takes or
/// holds. `choose` gets the files, one at a time unless `multiple`.
#[component]
pub fn FileTarget(
    icon: &'static str,
    #[prop(optional_no_strip)] accept: Option<&'static str>,
    #[prop(optional)] multiple: bool,
    choose: Callback<Vec<web_sys::File>>,
    input_ref: NodeRef<leptos::html::Input>,
    children: Children,
) -> impl IntoView {
    let choose = move |files: Option<web_sys::FileList>| {
        let files = files.map(|files| (0..files.length()).filter_map(|i| files.get(i)).collect());
        choose.run(files.unwrap_or_default());
    };
    view! {
        <button
            class="plain-button dropzone"
            on:click=move |_| {
                if let Some(input) = input_ref.get_untracked() {
                    input.click();
                }
            }
            on:drop=move |ev: web_sys::DragEvent| {
                ev.prevent_default();
                choose(ev.data_transfer().and_then(|transfer| transfer.files()));
            }
            on:dragover=move |ev| ev.prevent_default()
        >
            <wa-icon
                name=icon
                style="font-size: var(--wa-font-size-2xl); color: var(--wa-color-text-quiet);"
            ></wa-icon>
            {children()}
        </button>
        <input
            node_ref=input_ref
            type="file"
            multiple=multiple
            accept=accept
            style="display: none;"
            on:change=move |_| choose(input_ref.get_untracked().and_then(|input| input.files()))
        />
    }
}

/// The card a figure and its label are drawn in.
#[component]
fn Tile(#[prop(into)] label: String, children: Children) -> impl IntoView {
    view! {
        <wa-card appearance="filled-outlined">
            <div class="wa-stack wa-gap-3xs stat-tile">
                <span class="stat-value">{children()}</span>
                <small class="stat-label">{label}</small>
            </div>
        </wa-card>
    }
}

/// One figure and its label, as text. Used by the About dialog.
#[component]
pub fn StatTile(#[prop(into)] label: String, #[prop(into)] value: Signal<String>) -> impl IntoView {
    view! { <Tile label=label>{move || value.get()}</Tile> }
}

/// A size and its label, formatted by `<wa-format-bytes>` so the figure, its
/// decimal separator and its unit all follow the reader's locale.
///
/// `value` is set as a property rather than an attribute: the component declares
/// it as a number, and Lit reads properties directly.
#[component]
pub fn SizeTile(
    #[prop(into)] label: String,
    #[prop(into)] bytes: Signal<i64>,
    #[prop(default = false.into(), into)] loading: Signal<bool>,
) -> impl IntoView {
    view! {
        <Tile label=label>
            <Show when=move || !loading.get() fallback=|| view! { "—" }>
                <wa-format-bytes
                    prop:value=move || bytes.get() as f64
                    display="short"
                ></wa-format-bytes>
            </Show>
        </Tile>
    }
}

#[cfg(test)]
mod tests;
