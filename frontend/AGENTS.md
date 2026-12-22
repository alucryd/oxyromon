# Web UI — Rules for `frontend/`

These add to the root `AGENTS.md`.

## Web UI Gotchas

The UI is Leptos (CSR) with [Web Awesome](https://webawesome.com) components,
built by Trunk into `target/assets/` and embedded with `rust-embed`. Style it
with Web Awesome's components, layout utilities and `--wa-*` tokens first;
`frontend/styles.css` is for what the library does not cover.

- **Set component state with properties**: `prop:open=...`, not attributes.
- **Custom events need a type annotation**:
  `on:wa-after-hide=move |_: web_sys::Event| ...`. Known events such as
  `on:click` keep their own type and must not be annotated.
- **Custom events bubble and cross component kinds.** A nested `wa-split-panel`
  fires on the outer one's handler, and a `wa-select` fires `wa-after-hide`
  when its listbox closes. Compare `target` with `currentTarget`.
- **`styles.css` declares `@layer app`**, loaded after every `wa-*` layer, which
  is what lets `.plain-button` beat `native.css`. Order within the layer
  matters: the bare-target reset comes before the classes built on it.
- **The theme does not import the colour variants.** `index.html` loads
  `styles/color/variants.css`; without it, rules using `--wa-color-brand-*` are
  dropped as invalid.
- **A `<button>` that is a button only for semantics** (a list row, a drop
  target) needs `.plain-button`.
- **The app root carries `wa-cloak`**, which hides it until every custom element
  is upgraded.
- **Dark mode** is the `wa-dark` class on `<html>`, added by the script in
  `index.html` before the first paint, so a load never flashes white, and
  toggled by `set_dark` in `navbar.rs`; `styles.css` never mentions a colour
  scheme.
- **In `view!`**, wrap any `<`/`>` comparison in parentheses or a block.
