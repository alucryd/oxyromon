# Page

`<wa-page>`

Stable [Layout](https://webawesome.com/docs/components/?category=layout) [Since 3.0](https://webawesome.com/docs/resources/changelog#wa_300)

Pages scaffold an entire application layout with header, navigation, sidebar, main content, aside, and footer regions. Use them to structure full pages with minimal markup and responsive behavior built in.

The page component is designed to power full webpages. It is flexible enough to handle most modern designs and includes a simple mechanism for handling desktop and mobile navigation.

**Now Available in Web Awesome Core**  
Page moved over from Pro in [**3.5.0**](https://webawesome.com/docs/resources/changelog#wa_350). On an earlier Core version? Upgrade to use it.

**Contents:** Layout Anatomy · Using wa-page · Customization · Utility Classes · API · Examples (Documentation, Media)

## Layout Anatomy

Most slots are optional. Slots that have no content will not be shown, allowing you to opt-in to just the sections you actually need.

## Using wa-page

If you're not familiar with how slots work in HTML, you might want to [learn more about slots](https://webawesome.com/docs/usage/#slots) before using this component.

A number of sections are available as part of the page component, most of which are optional. Content is populated by [slotting elements](https://webawesome.com/docs/usage/#slots) into various locations.

This component _does not_ implement any [content sectioning](https://developer.mozilla.org/en-US/docs/Web/HTML/Element#content_sectioning) or "semantic elements" internally (such as `<main>`, `<header>`, `<footer>`, etc.). Instead, we recommend that you slot in content sectioning elements wherever you feel they're appropriate.

When using `<wa-page>`, make sure to zero out all paddings and margins on `<html>` and `<body>`, otherwise you may see unexpected gaps. We highly recommend adding the following styles when using `<wa-page>`:

```css
html,
body {
  min-height: 100%;
  padding: 0;
  margin: 0;
}
```

If you use [native styles](https://webawesome.com/docs/utilities/native/), this is already taken care of.

## Customization

### Sticky Sections

The following sections of a page are "sticky" by default, meaning they remain in position as the user scrolls.

-   `banner`
-   `header`
-   `subheader`
-   `menu` (`navigation` itself is not sticky, but its parent `menu` is)
-   `aside`

This is often desirable, but you can change this behavior using the `disable-sticky` attribute. Use a space-delimited list of names to tell the page which sections should not be sticky.

```html
<wa-page disable-sticky="header aside"> ... </wa-page>
```

### Backgrounds

The `banner`, `header`, and `subheader` sections always paint the page's surface color, so content doesn't show through while they're sticky. To change it, style the section's CSS part rather than the element you slot into it.

```css
wa-page::part(header) {
  background-color: var(--wa-color-brand-fill-normal);
}
```

Every other section is transparent and shows the page's own background.

**Set Your Own Background on Every Other Section**  
Since [3.14.0](https://webawesome.com/docs/resources/changelog#wa_3140), only the `banner`, `header`, and `subheader` parts paint a background. For any other section, set `background-color: var(--wa-color-surface-default)` on the element you slot in.

### Skip to Content

The layout provides a "skip to content" link that's visually hidden until the user tabs into it. You don't have to do anything to configure this, unless you want to change the text displayed in the link. In that case, you can slot in your own text using the `skip-to-content` slot.

This example localizes the "skip to content" link for German users.

```html
<wa-page>
  ...
  <span slot="skip-to-content">Zum Inhalt springen</span>
  ...
</wa-page>
```

### Responsiveness

A page isn't very opinionated when it comes to responsive behaviors, but there are tools in place to help make responsiveness easy.

#### Default Slot Styles

Each slot is a [flex container](https://developer.mozilla.org/en-US/docs/Glossary/Flex_Container) and specifies some flex properties so that your content is reasonably responsive by default.

The following slots specify `justify-content: space-between` and `flex-wrap: wrap` to evenly distribute child elements horizontally and allow them to wrap when space is limited.

-   `header`
-   `subheader`
-   `main-header`
-   `main-footer`
-   `footer`

The following slots specify `flex-direction: column` to arrange child elements vertically.

-   `navigation-header`
-   `navigation` (or `menu`)
-   `navigation-footer`
-   `aside`

And the `banner` slot specifies `justify-content: center` to horizontally center its child elements.

You can override the default display and flex properties for each slot with your own CSS.

#### Responsive Navigation

When you use the `navigation` slot, your slotted content automatically collapses into a drawer on smaller screens. The breakpoint at which this occurs is `768px` by default, but you can change it using the `mobile-breakpoint` attribute, which takes either a number or a [CSS length](https://developer.mozilla.org/en-US/docs/Web/CSS/length).

```html
<wa-page mobile-breakpoint="600"> ... </wa-page>
```

By default, a "hamburger" button appears at the start of the `header` to toggle the navigation menu on smaller screens. You can customize what this looks like by slotting your own button into the `navigation-toggle` slot, or place the `data-toggle-nav` attribute on any button on your page. This _does not_ have to be a Web Awesome element.

The default button will not be shown when using either of these methods — if you want to use multiple navigation toggles on your page, add the `data-toggle-nav` attribute to multiple elements.

```html
<wa-page mobile-breakpoint="600">
  ...
  <wa-button data-toggle-nav>Menu</wa-button>
  ...
</wa-page>
```

Alternatively, you can add or remove the `nav-open` attribute to open or close the navigation drawer, or call the `showNavigation()`, `hideNavigation()`, and `toggleNavigation()` methods. The drawer only opens on mobile views.

```html
<wa-page nav-open> ... </wa-page>
```

`<wa-page>` is given the attribute `view="mobile"` or `view="desktop"` when the viewport narrower or wider than the `mobile-breakpoint` value, respectively. You can leverage these attributes to change styles depending on the size of the viewport. This is especially useful to hide your `data-toggle-nav` button when the viewport is wider.

```css
wa-page[view='desktop'] [data-toggle-nav] {
  display: none;
}
```

Web Awesome's base styles already include this rule, so the `data-toggle-nav` button is hidden on wider screens automatically.

#### Custom Widths

You specify widths for some slots on your page with [CSS custom properties](#css-custom-properties) for `--menu-width`, `--main-width`, and `--aside-width`.

If you specify `--menu-width` to apply a specific width to your `navigation` slot, space will still be reserved on the page even below the `mobile-breakpoint`. To collapse this space on smaller screens, add the following code to your styles.

```css
wa-page[view='mobile'] {
  --menu-width: auto;
}
```

You can use a similar approach for `--aside-width` to hide the `aside` slot on smaller screens. Be sure to also specify `display: none` for the slot:

```css
wa-page[view='mobile'] {
  --aside-width: auto;

  [slot='aside'] {
    display: none;
  }
}
```

### Spacing

A page specifies default `padding` within each slot and a `gap` between the slot's direct children. You can drop elements into any slot, and reasonable spacing is already applied for you.

You can override the default spacing for each slot with your own CSS. In this example, we're setting custom `gap` and `padding` for the `footer` slot.

```css
[slot='footer'] {
  gap: var(--wa-space-xl);
  padding: var(--wa-space-xl);
}
```

## Utility Classes

Web Awesome's base styles define a few useful defaults for `<wa-page>`, as well as two utility classes you can use for common responsive design tasks. They only work inside a `<wa-page>`, because they key off its `view` attribute:

-   `.wa-mobile-only` hides an element on the desktop view
-   `.wa-desktop-only` hides an element on the mobile view

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/page/page.js';
```

React 18 and below use the wrapper instead:

```js
import WaPage from '@awesome.me/webawesome/dist/react/page/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The page's main content.
- `banner` — The banner that gets display above the header. The banner will not be shown if no content is provided.
- `header` — The header to display at the top of the page. If a banner is present, the header will appear below the banner. The header will not be shown if there is no content.
- `subheader` — A subheader to display below the `header`. This is a good place to put things like breadcrumbs.
- `menu` — The left side of the page. If you slot an element in here, you will override the default `navigation` slot and will be handling navigation on your own. This also will not disable the fallback behavior of the navigation button. This section "sticks" to the top as the page scrolls.
- `navigation-header` — The header for a navigation area. On mobile this will be the header for `<wa-drawer>`.
- `navigation` — The main content to display in the navigation area. This is displayed on the left side of the page, if `menu` is not used. This section "sticks" to the top as the page scrolls.
- `navigation-footer` — The footer for a navigation area. On mobile this will be the footer for `<wa-drawer>`.
- `navigation-toggle` — Use this slot to slot in your own button + icon for toggling the navigation drawer. By default it is a `<wa-button>` + a 3 bars `<wa-icon>`
- `navigation-toggle-icon` — Use this to slot in your own icon for toggling the navigation drawer. By default it is 3 bars `<wa-icon>`.
- `main-header` — Header to display inline above the main content.
- `main-footer` — Footer to display inline below the main content.
- `aside` — Content to be shown on the right side of the page. Typically contains a table of contents, ads, etc. This section "sticks" to the top as the page scrolls.
- `skip-to-content` — The "skip to content" slot. You can override this If you would like to override the `Skip to content` button and add additional "Skip to X", they can be inserted here.
- `footer` — The content to display in the footer. This is always displayed underneath the viewport so will always make the page "scrollable".

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `view` | `view` | The view is a reflection of the "mobileBreakpoint", when the page is larger than the `mobile-breakpoint` (768px by default), it is considered to be a "desktop" view. The view is merely a way to distinguish when to show/hide the navigation. You can use additional media queries to make other adjustments to content as necessary. The default is "desktop" because the "mobile navigation drawer" isn't accessible via SSR due to drawer requiring JS. | `'mobile' \| 'desktop'` | `'desktop'` |
| `nonce` | `nonce` | Sets a `nonce` for the injected `<style>` tag used for handling media queries. The style tag will use `window.litNonce` if `nonce` isn't defined on `<wa-page>` | `string \| undefined` | — |
| `navOpen` | `nav-open` | Whether or not the navigation drawer is open. Note, the navigation drawer is only "open" on mobile views. | `boolean` | `false` |
| `mobileBreakpoint` | `mobile-breakpoint` | At what page width to hide the "navigation" slot and collapse into a hamburger button. Accepts both numbers (interpreted as px) and CSS lengths (e.g. `50em`), which are resolved based on the root element. | `string` | `'768px'` |
| `disableSticky` | `disable-sticky` | A space-separated list of regions that should not stick as the page scrolls, in any order. Accepts `banner`, `header`, `subheader`, `menu`, and `aside`. | `undefined \| null \| string` | `null` |
| `navigationPlacement` | `navigation-placement` | Where to place the navigation when in the mobile viewport. | `'start' \| 'end'` | `'start'` |
| `disableNavigationToggle` | `disable-navigation-toggle` | Determines whether or not to hide the default hamburger button. This will automatically flip to "true" if you add an element with `data-toggle-nav` anywhere in the element light DOM. Generally this will be set for you and you don't need to do anything, unless you're using SSR, in which case you should set this manually for initial page loads. If you set this yourself, automatic detection is skipped. This is useful when your toggle lives inside another component's shadow root, where it can't be detected. | `boolean` | `false` |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `showNavigation()` | Shows the mobile navigation drawer | — |
| `hideNavigation()` | Hides the mobile navigation drawer | — |
| `toggleNavigation()` | Toggles the mobile navigation drawer | — |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--menu-width` | The width of the page's "menu" section. | `auto` |
| `--main-width` | The width of the page's "main" section. | `1fr` |
| `--aside-width` | The wide of the page's "aside" section. | `auto` |
| `--banner-height` | The height of the banner. This gets calculated when the page initializes. If the height is known, you can set it here to prevent shifting when the page loads. | `0px` |
| `--header-height` | The height of the header. This gets calculated when the page initializes. If the height is known, you can set it here to prevent shifting when the page loads. | `0px` |
| `--subheader-height` | The height of the subheader. This gets calculated when the page initializes. If the height is known, you can set it here to prevent shifting when the page loads. | `0px` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `page` | The component's outer wrapper. | `::part(page)` |
| `banner` | The banner to show above header. | `::part(banner)` |
| `header` | The header, usually for top level navigation / branding. | `::part(header)` |
| `subheader` | Shown below the header, usually intended for things like breadcrumbs and other page level navigation. | `::part(subheader)` |
| `body` | The wrapper around menu, main, and aside. | `::part(body)` |
| `menu` | The left hand side of the page. Generally intended for navigation. | `::part(menu)` |
| `navigation` | The `<nav>` that wraps the navigation slots on desktop viewports. | `::part(navigation)` |
| `navigation-desktop` | The `<nav>` for navigation on desktop viewports. | `::part(navigation-desktop)` |
| `navigation-header` | The header for a navigation area. On mobile this will be the header for `<wa-drawer>`. | `::part(navigation-header)` |
| `navigation-footer` | The footer for a navigation area. On mobile this will be the footer for `<wa-drawer>`. | `::part(navigation-footer)` |
| `navigation-toggle` | The default `<wa-button>` that will toggle the `<wa-drawer>` for mobile viewports. | `::part(navigation-toggle)` |
| `navigation-toggle-icon` | The default `<wa-icon>` displayed inside of the navigation-toggle button. | `::part(navigation-toggle-icon)` |
| `drawer` | The `<wa-drawer>` that contains the navigation on mobile viewports. | `::part(drawer)` |
| `main` | The wrapper around the main header, content, and footer. | `::part(main)` |
| `main-header` | The header above main content. | `::part(main-header)` |
| `main-content` | The main content. | `::part(main-content)` |
| `main-footer` | The footer below main content. | `::part(main-footer)` |
| `aside` | The right hand side of the page. Used for things like table of contents, ads, etc. | `::part(aside)` |
| `skip-to-content` | The "skip to content" link that lets keyboard users bypass navigation. | `::part(skip-to-content)` |
| `footer` | The footer of the page. This is always below the initial viewport size. | `::part(footer)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-button>`](button.md)
-   [`<wa-drawer>`](drawer.md)
-   [`<wa-icon>`](icon.md)
-   [`<wa-spinner>`](spinner.md)

## Examples

### Documentation

A sample documentation page using [all available slots](#slots). The navigation menu collapses into a drawer at a custom `mobile-breakpoint` of 920px. It can be opened using a button with `[data-toggle-nav]` that appears in the `subheader` slot. The `aside` slot is also hidden below 920px.

### Media

A sample media app page using `header`, `navigation-header`, `main-header`, and `main-footer` along with the default slot. The navigation menu collapses into a drawer at the default `mobile-breakpoint` and can be opened using a button with `[data-toggle-nav]` that appears in the `header` slot.
