//! Small reusable UI building blocks: the modal dialog, and the windowing used
//! to keep long lists cheap to draw.

use leptos::prelude::*;
use wasm_bindgen::{JsCast, JsValue};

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

/// The reader's locale, for the figures. The page is written in English and
/// declares it, so each element that formats a figure is given this language
/// instead: "1,23 Mo" to a French reader, and announced in French.
pub fn locale() -> Option<String> {
    window().navigator().language()
}

fn element_by_id(id: &str) -> Option<web_sys::HtmlElement> {
    document().get_element_by_id(id)?.dyn_into().ok()
}

/// Focus an element by its id, or tell that there is none.
pub fn focus(id: &str) -> bool {
    element_by_id(id).is_some_and(|element| element.focus().is_ok())
}

/// Whether the focused element is gone or hidden.
pub fn focus_is_lost() -> bool {
    document().active_element().is_none_or(|element| {
        element.tag_name() == "BODY" || element.get_bounding_client_rect().height() == 0.0
    })
}

/// Give the focus back to `element`, or to the one drawn anew under its id, if
/// nothing has it. Tells whether something does.
fn refocus(element: &web_sys::HtmlElement) -> bool {
    if !focus_is_lost() {
        return true;
    }
    if element.is_connected() {
        let _ = element.focus();
    } else {
        let id = element.id();
        // a busy row has a spinner in place of its menu, but still its name
        let _ = !id.is_empty() && (focus(&id) || focus(&id.replace("-menu-", "-")));
    }
    !focus_is_lost()
}

/// The keyboard on a grid whose rows are a name and a menu of actions: one tab
/// stop, the arrows between rows, and Right to the row's menu.
#[derive(Clone, Copy)]
pub struct GridKeys {
    /// What was last focused in the grid.
    last: StoredValue<Option<web_sys::HtmlElement>, LocalStorage>,
}

impl GridKeys {
    pub fn new() -> Self {
        Self {
            last: StoredValue::new_local(None),
        }
    }

    /// Call from `on:focusin`.
    pub fn focused(&self, event: &web_sys::Event) {
        let element = event.target().and_then(|target| target.dyn_into().ok());
        self.last.set_value(element);
    }

    /// Call once the rows changed. A row that scrolled away or was drawn anew
    /// takes the focus with it: it goes to the new one, or to the grid.
    pub fn keep_focus(&self, grid: NodeRef<leptos::html::Div>) {
        let last = self.last;
        request_animation_frame(move || {
            let lost = last.try_get_value().flatten();
            let lost = lost.filter(|element| !element.is_connected());
            if let Some(element) = lost
                && !refocus(&element)
                && let Some(grid) = grid.try_get_untracked().flatten()
            {
                let _ = grid.focus();
            }
        });
    }

    /// The row a key goes to, of `total`, from the one it was pressed on, or
    /// the `current` one when it was pressed on the grid itself. The keys of
    /// the row itself are dealt with here: Right and Left between its name and
    /// its menu, and the menu key.
    pub fn target(
        &self,
        event: &web_sys::KeyboardEvent,
        current: usize,
        total: usize,
        page: usize,
    ) -> Option<usize> {
        let element: web_sys::Element = event.target()?.dyn_into().ok()?;
        let key = event.key();
        let in_menu = element.closest("wa-dropdown").ok().flatten();
        if let Some(menu) = &in_menu {
            // An open menu has its own keys, and a closed one opens with these.
            if menu.has_attribute("open") || matches!(key.as_str(), "Enter" | " ") {
                return None;
            }
        }
        let row = element.closest(".list-row").ok().flatten();
        // the row the key was pressed on, such as one whose menu was clicked
        let place = row
            .as_ref()
            .and_then(|row| row.get_attribute("aria-rowindex"));
        let place = place.and_then(|place| place.parse::<usize>().ok());
        let current = place.map_or(current, |place| place - 1);
        let in_row = |selector: &str| -> Option<web_sys::HtmlElement> {
            let found = row.as_ref()?.query_selector(selector).ok()??;
            found.dyn_into().ok()
        };
        const NAME: &str = ".row-label";
        const MENU: &str = "[slot=trigger]";
        let target = match key.as_str() {
            "ArrowDown" => current + 1,
            "ArrowUp" => current.saturating_sub(1),
            "PageDown" => current + page,
            "PageUp" => current.saturating_sub(page),
            "Home" => 0,
            "End" => total,
            "Enter" | " " => current,
            "ArrowRight" | "ArrowLeft" => {
                event.prevent_default();
                let selector = if key == "ArrowRight" { MENU } else { NAME };
                if let Some(element) = in_row(selector) {
                    let _ = element.focus();
                }
                return None;
            }
            "ContextMenu" | "F10" if key != "F10" || event.shift_key() => {
                event.prevent_default();
                if let Some(menu) = in_row(MENU) {
                    menu.click();
                }
                return None;
            }
            _ => return None,
        };
        event.prevent_default();
        Some(target.min(total.checked_sub(1)?))
    }
}

/// Run the menu item the keyboard chooses, as a click does. `<wa-dropdown>` only
/// sends an event of its own for it, from a listener on the document: call this
/// from `on:keydown` on an element that holds every menu, which comes first.
pub fn choose_menu_item(event: &web_sys::KeyboardEvent) {
    if !matches!(event.key().as_str(), "Enter" | " ") {
        return;
    }
    let target = event.target().and_then(|target| target.dyn_into().ok());
    let Some(item) = target.filter(|item: &web_sys::HtmlElement| {
        item.tag_name() == "WA-DROPDOWN-ITEM" && !item.has_attribute("disabled")
    }) else {
        return;
    };
    event.prevent_default();
    event.stop_propagation();
    item.click();
}

/// The room the scrollbar of `element` takes, in pixels: none while everything
/// fits, or where scrollbars lie over the content. `element` must have no
/// border, which would be counted too.
pub fn use_scrollbar_width(element: NodeRef<leptos::html::Div>) -> RwSignal<i32> {
    let width = RwSignal::new(0);
    Effect::new(move |_| {
        let Some(element) = element.get() else {
            return;
        };
        let measured = element.clone();
        // it runs once at first, then as a scrollbar comes or goes, which
        // resizes the content
        let on_resize = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
            width.set(measured.offset_width() - measured.client_width());
        });
        if let Ok(observer) = web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref()) {
            observer.observe(&element);
            let held = StoredValue::new_local((observer, on_resize));
            on_cleanup(move || held.with_value(|(observer, _)| observer.disconnect()));
        }
    });
    width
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

    /// Scroll as little as it takes to show a row whole.
    pub fn reveal(&self, element: &web_sys::Element, row: usize) {
        let top = row as f64 * ROW_HEIGHT;
        let height = element.client_height() as f64;
        let scroll_top = self.scroll_top.get_untracked();
        let last = (top + ROW_HEIGHT - height).max(0.0);
        self.scroll_top.set(scroll_top.clamp(last.min(top), top));
        self.restore(element);
    }

    /// Put the container back where it was scrolled, once it is shown again.
    pub fn restore(&self, element: &web_sys::Element) {
        element.set_scroll_top(self.scroll_top.get_untracked() as i32);
        self.measure(element);
    }

    /// How many rows a page is.
    pub fn page(&self) -> usize {
        ((self.viewport.get_untracked() / ROW_HEIGHT) as usize).max(2) - 1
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

/// Where the focus goes when what had it is gone: the pane a narrow window
/// shows, or else the page.
const FALLBACKS: [&str; 4] = ["details-pane", "games-pane", "systems-pane", "library-page"];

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
    // What opened the dialog, to give it the focus back. Of a menu it is the
    // button, as the item chosen is gone with the menu.
    let opener = StoredValue::new_local(None::<web_sys::HtmlElement>);
    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        let active = document().active_element();
        let menu = active
            .as_ref()
            .and_then(|active| active.closest("wa-dropdown").ok().flatten());
        let button = menu.and_then(|menu| menu.query_selector("[slot=trigger]").ok().flatten());
        opener.set_value(
            button
                .or(active)
                .and_then(|element| element.dyn_into().ok()),
        );
    });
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
                    request_animation_frame(move || {
                        if let Some(opener) = opener.try_get_value().flatten()
                            && !refocus(&opener)
                        {
                            // it went with what the dialog did
                            let _ = FALLBACKS.iter().any(|id| focus(id) && !focus_is_lost());
                        }
                    });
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
                                    <wa-format-bytes lang=locale() value=file.size()></wa-format-bytes>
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
                <wa-format-bytes lang=locale()
                    prop:value=move || bytes.get() as f64
                    display="short"
                ></wa-format-bytes>
            </Show>
        </Tile>
    }
}

#[cfg(test)]
mod tests;
