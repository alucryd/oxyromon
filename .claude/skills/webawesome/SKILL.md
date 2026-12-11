---
name: webawesome
description: Component API reference for Web Awesome (wa-* custom elements such as wa-button, wa-input, wa-select, wa-dialog; packages @awesome.me/webawesome, @web.awesome.me/webawesome-pro, and @awesome.me/webawesome-pro). Use when writing, fixing, or reviewing code that uses Web Awesome components, to pick the right component and get its attributes, slots, events, methods, CSS parts, and form behavior right, including in React, Vue, Angular, or Svelte, or when migrating from Shoelace. For page layout, theming, and visual design, use webawesome-design.
license: MIT / Commercial (for Web Awesome Pro)
metadata:
  author: Web Awesome
  version: "3.16.0"
  homepage: https://webawesome.com
  repository: https://github.com/shoelace-style/webawesome
compatibility: Works in modern browsers. Requires no build tools when using CDN. Works with bundlers like Webpack and Vite when installed via npm.
---

# Web Awesome

Web Awesome is a library of 81 accessible web components (`<wa-*>` custom elements) that work in plain HTML
and in any framework. This skill is the component reference. For page layout, theming, and visual design, use the
`webawesome-design` skill if installed.

## Setup

```bash
npm install @awesome.me/webawesome
```

```js
import '@awesome.me/webawesome/dist/styles/webawesome.css';
import '@awesome.me/webawesome/dist/components/button/button.js';
```

Hosted projects and the autoloader load components on demand. For CDN, self-hosted, and autoloader setup, read
[installation.md](references/installation.md).

## Facts that break output when guessed

- **Read the component's reference before using an attribute, slot, event, or part.** Each one lists the valid names.
  Names that look right but aren't there are ignored without an error.
- **Form controls fire native `input` and `change` events**, with no prefix. Read the new value from the element
  (`event.target.value`, or `checked` on checkboxes and switches).
- **Component-specific events use a `wa-` prefix**, such as `wa-show`, `wa-after-hide`, and `wa-clear`.
- **Sizes are `xs`, `s`, `m` (default), `l`, and `xl`**, as in `<wa-button size="s">`. Code written before 3.6 may
  use long-form size names; switch them to the short form when you edit those lines.
- **Variants are `neutral`, `brand`, `success`, `warning`, and `danger`.** There is no `primary`.
- **Boolean attributes that add optional UI start with `with-`** (`with-clear`, `with-caret`), and ones that remove
  default UI start with `without-` (`without-arrow`). `with-label`, `with-hint`, `with-start`, and the like are
  SSR hints, not switches.
- **In HTML, close every tag**: `<wa-input></wa-input>`. HTML has no self-closing custom elements, so `<wa-input />`
  stays open and the markup after it ends up nested inside. JSX is fine either way.
- **Style the inside of a component with `::part()`** and its documented CSS custom properties. Shadow DOM blocks
  ordinary selectors.
- **In a Claude.ai artifact, load from jsDelivr.** Its Content Security Policy blocks `ka-f.webawesome.com`, so the
  page renders unstyled with no error, but it allows jsDelivr. Load `styles/webawesome.css` and
  `webawesome.loader.js` from
  `https://cdn.jsdelivr.net/npm/@awesome.me/webawesome@3.16.0/dist-cdn/`, keep the loader's
  `<script src>` tag, and for icons add a second module script that imports `setIconPath` from that loader and
  calls `setIconPath('https://cdn.jsdelivr.net/npm/@fortawesome/fontawesome-free@7/svgs')`. Pro components, Pro
  themes, and Pro icon families aren't available this way. In other sandboxes, check which hosts are allowed first. See "Sandboxed Environments" in [installation.md](references/installation.md).

For attributes versus properties, slots, and events in depth, read [usage.md](references/usage.md).

## Components

Most mistakes are picking the wrong component (`<wa-dropdown>` is a menu of actions, `<wa-select>` picks a value),
not API misuse. When unsure, read [choosing-components.md](references/choosing-components.md), a decision tree by
user intent.

**Actions**

- [`<wa-button>`](references/components/button.md): Buttons represent actions the user can take, such as submitting a form, opening a dialog, or navigating to another page.
- [`<wa-button-group>`](references/components/button-group.md): Button groups combine related buttons into a single visual unit.
- [`<wa-copy-button>`](references/components/copy-button.md): Copy buttons copy text to the clipboard when the user activates them.
- [`<wa-dropdown>`](references/components/dropdown.md): Dropdowns display a list of options triggered by a button or other element.
- [`<wa-dropdown-item>`](references/components/dropdown-item.md): Dropdown items represent selectable entries within a dropdown menu, including standard actions, checkable items, and submenu triggers.

**Feedback**

- [`<wa-badge>`](references/components/badge.md): Badges draw attention to adjacent content by displaying a status, count, or label.
- [`<wa-callout>`](references/components/callout.md): Callouts display important messages inline with surrounding content.
- [`<wa-progress-bar>`](references/components/progress-bar.md): Progress bars show how far along an ongoing operation is as a horizontal fill.
- [`<wa-progress-ring>`](references/components/progress-ring.md): Progress rings show how far along a determinate operation is using a circular indicator.
- [`<wa-skeleton>`](references/components/skeleton.md): Skeletons show placeholder shapes where content will appear once it finishes loading, reducing perceived wait time and preventing layout shift.
- [`<wa-spinner>`](references/components/spinner.md): Spinners indicate that an operation is in progress when the duration is unknown.
- [`<wa-tag>`](references/components/tag.md): Tags label, categorize, or represent selections with a compact visual marker.
- [`<wa-toast>`](references/components/toast.md): Toasts display brief, non-blocking notifications that appear temporarily above the page content.
- [`<wa-toast-item>`](references/components/toast-item.md): Toast items are individual notifications displayed within a toast container.
- [`<wa-tooltip>`](references/components/tooltip.md): Tooltips display brief contextual information when the user hovers, focuses, or taps a target element.

**Forms**

- [`<wa-checkbox>`](references/components/checkbox.md): Checkboxes let users toggle an option on or off, or select multiple items from a list.
- [`<wa-checkbox-group>`](references/components/checkbox-group.md): Checkbox groups wrap a set of related checkboxes or switches so they share a label, hint, and grouping semantics.
- [`<wa-color-picker>`](references/components/color-picker.md): Color pickers let users choose a color from a visual palette or by entering a value.
- [`<wa-input>`](references/components/input.md): Inputs collect single-line data from the user, such as text, numbers, email addresses, and passwords.
- [`<wa-known-date>`](references/components/known-date.md): Known dates let users enter dates they already know, like birthdays and expirations, in separate day, month, and year fields.
- [`<wa-number-input>`](references/components/number-input.md): Number inputs let users enter and edit numeric values, with optional stepper buttons for incrementing and decrementing.
- [`<wa-option>`](references/components/option.md): Options represent the individual choices inside a select or similar form control.
- [`<wa-otp-input>`](references/components/otp-input.md): OTP inputs collect one-time passcodes, PINs, and other fixed-length codes, one character per segment.
- [`<wa-radio>`](references/components/radio.md): Radios represent a single option within a mutually exclusive set.
- [`<wa-radio-group>`](references/components/radio-group.md): Radio groups wrap a set of radios so they function as a single form control with one shared value.
- [`<wa-rating>`](references/components/rating.md): Ratings display a numeric score as a row of selectable symbols, typically stars.
- [`<wa-select>`](references/components/select.md): Selects let users choose one or more values from a dropdown list of predefined options.
- [`<wa-slider>`](references/components/slider.md): Sliders let users choose a numeric value within a defined range by dragging a thumb along a track.
- [`<wa-switch>`](references/components/switch.md): Switches toggle a single setting on or off and apply the change immediately, without requiring a form submission.
- [`<wa-tag-input>`](references/components/tag-input.md): Tag inputs collect a list of short values, such as keywords, email addresses, or labels, as removable tags.
- [`<wa-textarea>`](references/components/textarea.md): Textareas collect multi-line text input from the user, with optional resizing and character counting.
- [`<wa-time-input>`](references/components/time-input.md): Time pickers let users enter a time through a segmented field or select one visually from a popup column picker.

**Helpers**

- [`<wa-ambiance>`](references/components/ambiance.md): Ambiance pulls a color palette from the image inside it and shares the colors with its content as CSS custom properties.
- [`<wa-animation>`](references/components/animation.md): Animate elements declaratively with nearly 100 baked-in presets, or roll your own with custom keyframes.
- [`<wa-counter>`](references/components/counter.md): Counters count down to a date or up from one, ticking through years, months, days, and smaller units.
- [`<wa-format-bytes>`](references/components/format-bytes.md): Formats a number of bytes as a human-readable string with the appropriate unit, such as kB, MB, or GB.
- [`<wa-format-date>`](references/components/format-date.md): Formats a date or time for display using the specified locale and options.
- [`<wa-format-number>`](references/components/format-number.md): Formats a number for display using the specified locale and options, including currency, percent, and unit styles.
- [`<wa-include>`](references/components/include.md): Fetches an external HTML file and embeds its contents inline on the page.
- [`<wa-intersection-observer>`](references/components/intersection-observer.md): Tracks immediate child elements and fires events as they move in and out of view.
- [`<wa-mutation-observer>`](references/components/mutation-observer.md): Mutation observers watch for changes to an element's DOM tree and emit an event when they occur.
- [`<wa-number-ticker>`](references/components/number-ticker.md): Number tickers count up or down to a value when they scroll into view and format it with the Intl.NumberFormat API.
- [`<wa-popover>`](references/components/popover.md): Popovers display contextual content and interactive elements in a floating panel anchored to a trigger.
- [`<wa-popup>`](references/components/popup.md): Popups declaratively anchor one element to another and keep them positioned together as the page scrolls or resizes.
- [`<wa-random-content>`](references/components/random-content.md): Selects one or more child elements at random and displays them, hiding the rest.
- [`<wa-relative-time>`](references/components/relative-time.md): Relative times display a date as a localized phrase relative to now, such as "3 hours ago" or "in 2 days".
- [`<wa-resize-observer>`](references/components/resize-observer.md): Resize observers watch their slotted elements for size changes and emit an event when they occur.

**Layout**

- [`<wa-accordion>`](references/components/accordion.md): Accordions are a vertically stacked set of interactive headings that each contain a title, representing a section of content.
- [`<wa-accordion-item>`](references/components/accordion-item.md): Accordion items are used inside `<wa-accordion>` to create expandable sections with accessible headers.
- [`<wa-card>`](references/components/card.md): Cards group related content and actions inside a bordered container.
- [`<wa-details>`](references/components/details.md): Details display a brief summary and expand to reveal additional content.
- [`<wa-dialog>`](references/components/dialog.md): Dialogs appear above the page and require the user's immediate attention.
- [`<wa-divider>`](references/components/divider.md): Dividers visually separate or group adjacent elements with a horizontal or vertical line.
- [`<wa-drawer>`](references/components/drawer.md): Drawers slide in from the edge of a container to expose additional options and information without navigating away.
- [`<wa-page>`](references/components/page.md): Pages scaffold an entire application layout with header, navigation, sidebar, main content, aside, and footer regions.
- [`<wa-scroller>`](references/components/scroller.md): Scrollers wrap overflowing content in an accessible container with visual cues that help users recognize and navigate scrollable regions.
- [`<wa-split-panel>`](references/components/split-panel.md): Split panels display two adjacent panels separated by a draggable divider, letting users resize each side to suit their workflow.
- [`<wa-timeline>`](references/components/timeline.md): Timelines lay out a chronological list of events, such as an order history, activity feed, or changelog.
- [`<wa-timeline-item>`](references/components/timeline-item.md): Timeline items represent a single entry inside a `<wa-timeline>`, such as one event in an order history or activity feed.

**Media**

- [`<wa-animated-image>`](references/components/animated-image.md): Animated images display GIFs and WEBPs with controls to play and pause them on demand.
- [`<wa-avatar>`](references/components/avatar.md): Avatars represent a person or object with an image, initials, or icon.
- [`<wa-carousel>`](references/components/carousel.md): Carousels display a series of content slides along a horizontal or vertical axis, one or more at a time.
- [`<wa-carousel-item>`](references/components/carousel-item.md): Carousel items represent individual slides within a carousel.
- [`<wa-code-highlighter>`](references/components/code-highlighter.md): Code highlighters display syntax-highlighted code with a copy button.
- [`<wa-comparison>`](references/components/comparison.md): Comparisons show the visual differences between two pieces of similar content using a draggable divider.
- [`<wa-icon>`](references/components/icon.md): Icons are scalable vector symbols that represent actions, content, or status throughout your application.
- [`<wa-lightbox>`](references/components/lightbox.md): Lightboxes show images and videos in a full-screen viewer that opens from their thumbnails.
- [`<wa-lightbox-item>`](references/components/lightbox-item.md): Lightbox items represent the individual images and videos shown in a lightbox.
- [`<wa-markdown>`](references/components/markdown.md): Markdown elements render markdown content as HTML directly in the browser, with no server-side build step.
- [`<wa-qr-code>`](references/components/qr-code.md): QR codes encode a URL or other short text into a scannable image, rendered client-side using the Canvas API.
- [`<wa-zoomable-frame>`](references/components/zoomable-frame.md): Zoomable frames embed iframe content with built-in controls for zooming, panning, and managing interaction.

**Navigation**

- [`<wa-breadcrumb>`](references/components/breadcrumb.md): Breadcrumbs display a trail of links that show users where they are in a site's hierarchy.
- [`<wa-breadcrumb-item>`](references/components/breadcrumb-item.md): Breadcrumb items represent individual links inside a breadcrumb, typically one per level of the site hierarchy.
- [`<wa-pagination>`](references/components/pagination.md): Pagination splits long lists of content into pages, letting users navigate between them.
- [`<wa-step>`](references/components/step.md): Steps represent a single stage inside a `<wa-stepper>`, showing its position, label, and status.
- [`<wa-stepper>`](references/components/stepper.md): Steppers visually guide users through a process step by step, breaking content into clear, logical stages.
- [`<wa-tab>`](references/components/tab.md): Tabs label and activate an individual panel inside a tab group.
- [`<wa-tab-group>`](references/components/tab-group.md): Tab groups organize related content into a single container that displays one panel at a time, with tabs for switching between them.
- [`<wa-tab-panel>`](references/components/tab-panel.md): Tab panels hold the content shown for a single tab inside a tab group.
- [`<wa-tree>`](references/components/tree.md): Trees allow you to display a hierarchical list of selectable tree items.
- [`<wa-tree-item>`](references/components/tree-item.md): Tree items represent a single hierarchical node inside a tree, and can contain nested items that expand and collapse.

Pro components (`@web.awesome.me/webawesome-pro` or `@awesome.me/webawesome-pro`) are listed in the copy of this skill that ships with Pro.

## Building full pages with `<wa-page>`

`<wa-page>` scaffolds an entire page (banner, header, navigation, main content, aside, footer) with sticky regions
and a responsive navigation drawer built in. The `webawesome-design` skill, if installed, has the full guide in its
`layouts-page.md`; the facts below are the ones that break pages when guessed.

### Main content goes in the default slot

Put primary content directly inside `<wa-page>` with no `slot` attribute.

```html
<wa-page>
  <header slot="header">…</header>
  <nav slot="navigation">…</nav>
  <main>…</main>
  <footer slot="footer">…</footer>
</wa-page>
```

Valid named slots: `banner`, `header`, `subheader`, `navigation-header`, `navigation`, `navigation-footer`,
`navigation-toggle`, `navigation-toggle-icon`, `menu`, `main-header`, `main-footer`, `aside`, `skip-to-content`,
`footer`. An element with any other slot name is not rendered, so the page can come out blank. `menu` replaces the
entire left region and opts out of the responsive drawer; use `navigation` for ordinary nav. `<wa-page>` adds no
semantic elements of its own, so slot in your own `<header>`, `<nav>`, `<main>`, and `<footer>`.

### Write the nav once, in `slot="navigation"`

The `navigation` slot renders in exactly one place at a time: as a left sidebar when `view="desktop"` and inside the
component's own `<wa-drawer>` when `view="mobile"`, opened by a hamburger button the component provides. One copy
serves both views. Don't duplicate the links into `header` (they show twice on desktop), don't add your own
`<wa-drawer>`, and don't write media queries for the nav.

Want nav links in the header bar on desktop with no sidebar (the marketing-site look)? Keep the links in `header`,
mirror them in `slot="navigation"` so the drawer has content, and hide each copy in the view where it doesn't belong:

```css
wa-page[view='mobile'] .header-nav {
  display: none;
}
wa-page[view='desktop']::part(navigation) {
  display: none;
}
/* Leave --menu-width at its default (auto) so the hidden sidebar column collapses to nothing. */
```

Put your own `data-toggle-nav` button inside the header so the hamburger sits in your bar; supplying one hides the
default button, and it is hidden automatically on desktop.

Never put a `data-toggle-nav` button on a page that has no `navigation` content: on mobile it still opens the
component's drawer, which is then empty and modal, covering the page.

### Reset the page and control the main padding

1. Zero `<html>` and `<body>` margin and padding, or you get gaps (native styles do this for you):
   `html, body { min-height: 100%; padding: 0; margin: 0; }`.

2. `<wa-page>` pads a `<main>` or `<section>` placed in the default slot (a `<div>` gets no padding). Keep it for a
   contained column such as a docs article or a form. For full-bleed heroes and color bands, zero it on the light-DOM
   element and let each section own its gutter: `main { padding: 0; }`.
   `wa-page::part(main-content) { padding: 0 }` does nothing here: the padding lives on your slotted element, not on
   the part.

3. If you set a fixed `--menu-width` for a desktop sidebar, reset it with `wa-page[view='mobile'] { --menu-width: auto; }`.
   The `aside` slot has no drawer, so hide it on mobile yourself.

### `view` is read-only, and the utility classes need a `<wa-page>`

The component sets `view="mobile"` or `view="desktop"` from `mobile-breakpoint` (default `768px`). Read it in CSS;
never set it. `.wa-mobile-only` and `.wa-desktop-only` work only inside a `<wa-page>` because they key off `view`.
Add `data-drawer="close"` to nav links so the drawer closes after a tap.

The full API is in [page.md](references/components/page.md).

## Forms

Form controls are form-associated custom elements: they submit with a native `<form>`, support `required`,
`pattern`, `minlength`, and `maxlength`, and take `setCustomValidity()` for custom messages. Style validation with
`:state(user-invalid)`, `:state(user-valid)`, `:state(invalid)`, and `:state(required)`. Read
[form-controls.md](references/form-controls.md) when building or validating a form.

## Icons

Font Awesome is the default icon library, so `name` takes Font Awesome icon names: `<wa-icon name="house"></wa-icon>`.
Give an icon that carries meaning a `label`; decorative icons need none. See [icon.md](references/components/icon.md).

## Other references

Read these when the task calls for them:

- [installation.md](references/installation.md): CDN, npm, self-hosted, and autoloader setup.
- [usage.md](references/usage.md): attributes vs. properties, slots, events, methods, editor setup.
- [form-controls.md](references/form-controls.md): submission, validation, the Constraint Validation API.
- [customizing.md](references/customizing.md): light and dark mode, theme CSS, parts, custom properties, states.
- [themes.md](references/themes.md): theme, palette, and brand classes for `<html>`, such as `wa-theme-awesome`.
- [localization.md](references/localization.md): `lang`, available translations, registering your own.
- [support.md](references/support.md): where to report bugs and ask questions.
- Frameworks: [react.md](references/frameworks/react.md) (React 19, and wrappers for 18 and below),
  [vue.md](references/frameworks/vue.md), [angular.md](references/frameworks/angular.md),
  [svelte.md](references/frameworks/svelte.md).
- CSS utilities, for layout and styling without custom CSS:
  - [layout.md](references/utilities/layout.md): `wa-stack`, `wa-cluster`, `wa-grid`, `wa-split`, `wa-flank`, `wa-frame`, gaps.
  - [text.md](references/utilities/text.md): type classes such as `wa-heading-l` and `wa-body-s`.
  - [color.md](references/utilities/color.md): variant color classes such as `wa-brand`.
  - [rounding.md](references/utilities/rounding.md): `wa-border-radius-*`.
  - [prose.md](references/utilities/prose.md): `wa-prose` for long-form content.
  - [native.md](references/utilities/native.md): styles for native HTML elements.
  - [visually-hidden.md](references/utilities/visually-hidden.md): screen-reader-only text.
  - [fouce.md](references/utilities/fouce.md): `wa-cloak`, hiding content until components load.
- Design tokens, for custom CSS that follows the theme:
  - [color.md](references/tokens/color.md): `--wa-color-*` surfaces, text, and semantic colors.
  - [space.md](references/tokens/space.md): `--wa-space-*`.
  - [typography.md](references/tokens/typography.md): `--wa-font-*`.
  - [borders.md](references/tokens/borders.md): `--wa-border-*`.
  - [shadows.md](references/tokens/shadows.md): `--wa-shadow-*`.
  - [focus.md](references/tokens/focus.md): `--wa-focus-*`.
  - [transitions.md](references/tokens/transitions.md): `--wa-transition-*`.
  - [component-groups.md](references/tokens/component-groups.md): tokens shared by form controls, buttons, panels.

Pro adds components, themes, and the theme builder (https://webawesome.com/purchase). Questions and bugs:
https://github.com/shoelace-style/webawesome/discussions.
