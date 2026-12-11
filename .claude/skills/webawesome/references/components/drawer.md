# Drawer

`<wa-drawer>`

Stable [Layout](https://webawesome.com/docs/components/?category=layout) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Drawers slide in from the edge of a container to expose additional options and information without navigating away. Useful for navigation menus, filters, and secondary content.

```html
<wa-drawer label="Drawer" id="drawer-overview">
  Drawers are great for showing additional content without leaving the current page.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('#drawer-overview');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/drawer/drawer.js';
```

React 18 and below use the wrapper instead:

```js
import WaDrawer from '@awesome.me/webawesome/dist/react/drawer/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The drawer's main content.
- `label` — The drawer's label. Alternatively, you can use the `label` attribute.
- `header-actions` — Optional actions to add to the header. Works best with `<wa-button>`.
- `footer` — The drawer's footer, usually one or more buttons representing various options.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `open` | `open` | Indicates whether or not the drawer is open. Toggle this attribute to show and hide the drawer. | `boolean` | `false` |
| `label` | `label` | The drawer's label as displayed in the header. You should always include a relevant label, as it is required for proper accessibility. If you need to display HTML, use the `label` slot instead. When `without-header` is set, only the attribute provides the drawer's accessible name. | `string` | `''` |
| `placement` | `placement` | The direction from which the drawer will open. | `'top' \| 'end' \| 'bottom' \| 'start'` | `'end'` |
| `withoutHeader` | `without-header` | Disables the header. This will also remove the default close button. | `boolean` | `false` |
| `lightDismiss` | `light-dismiss` | When enabled, the drawer will be closed when the user clicks outside of it. | `boolean` | `false` |
| `withFooter` | `with-footer` | Only required for SSR. Set to `true` if you're slotting in a `footer` element so the server-rendered markup includes the footer before the component hydrates on the client. | `boolean` | `false` |
| `withLabel` | `with-label` | Only required for SSR. Set to `true` if you're slotting in a `label` element so the server-rendered markup names the drawer before the component hydrates on the client. | `boolean` | `false` |

### Events

| Name | Description |
| --- | --- |
| `wa-show` | Emitted when the drawer opens. |
| `wa-after-show` | Emitted after the drawer opens and all animations are complete. |
| `wa-hide` | Emitted when the drawer is requesting to close. Calling `event.preventDefault()` will prevent the drawer from closing. You can inspect `event.detail.source` to see which element caused the drawer to close. If the source is the drawer element itself, the user has pressed Escape or the drawer has been closed programmatically. Avoid using this unless closing the drawer will result in destructive behavior such as data loss. |
| `wa-after-hide` | Emitted after the drawer closes and all animations are complete. |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--spacing` | The amount of space around and between the drawer's content. | — |
| `--size` | The preferred size of the drawer. This will be applied to the drawer's width or height depending on its `placement`. Note that the drawer will shrink to accommodate smaller screens. | — |
| `--backdrop-color` | The color of the backdrop behind the drawer. | `var(--wa-color-overlay-modal)` |
| `--backdrop-filter` | A filter to apply to the backdrop behind the drawer. | `none` |
| `--show-duration` | The animation duration when showing the drawer. | `var(--wa-transition-normal)` |
| `--hide-duration` | The animation duration when hiding the drawer. | `var(--wa-transition-normal)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `dialog` | The drawer's internal `<dialog>` element. | `::part(dialog)` |
| `header` | The drawer's header. This element wraps the title and header actions. | `::part(header)` |
| `header-actions` | Optional actions to add to the header. Works best with `<wa-button>`. | `::part(header-actions)` |
| `title` | The drawer's title. | `::part(title)` |
| `close-button` | The close button, a `<wa-button>`. | `::part(close-button)` |
| `close-button__button` | The close button's exported `button` part. | `::part(close-button__button)` |
| `body` | The drawer's body. | `::part(body)` |
| `footer` | The drawer's footer. | `::part(footer)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-button>`](button.md)
-   [`<wa-icon>`](icon.md)
-   [`<wa-spinner>`](spinner.md)

## Examples

### Without a Header

Headers are enabled by default. To render a drawer without a header, add the `without-header` attribute.

```html
<wa-drawer label="Drawer" without-header class="drawer-without-header">
  Look ma, no header!
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('.drawer-without-header');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```

### Footer

Footers can be used to display titles and more. Use the `footer` slot to add a footer to the drawer.

```html
<wa-drawer label="Drawer" class="drawer-footer">
  This drawer has a footer where you can put actions and other controls.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('.drawer-footer');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```

### Opening & Closing Declaratively

You can open and close drawers with JavaScript by toggling the `open` attribute, but you can also do it declaratively. Add the `data-drawer="open id"` to any button on the page, where `id` is the ID of the drawer you want to open.

```html
<wa-drawer label="Drawer" id="drawer-opening">
  This drawer was opened declaratively using a data attribute on the button.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled" data-drawer="open drawer-opening">Open Drawer</wa-button>
```

Similarly, you can add `data-drawer="close"` to a button _inside_ of a drawer to tell it to close.

```html
<wa-drawer label="Drawer" id="drawer-dismiss">
  Click the button below to close this drawer — no JavaScript required!
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled" data-drawer="open drawer-dismiss">Open Drawer</wa-button>
```

### Placement

Drawers slide in from the end by default. Set the `placement` attribute to slide in from a different edge.

| Placement | Slides in from |
| --- | --- |
| `end` default | The end (right, in LTR) |
| `start` | The start (left, in LTR) |
| `top` | The top |
| `bottom` | The bottom |

```html
<wa-drawer label="Drawer" placement="start" class="drawer-placement-start">
  This drawer slides in from the start.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open from Start</wa-button>

<script>
  const drawer = document.querySelector('.drawer-placement-start');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```

```html
<wa-drawer label="Drawer" placement="bottom" class="drawer-placement-bottom">
  This drawer slides in from the bottom.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open from Bottom</wa-button>

<script>
  const drawer = document.querySelector('.drawer-placement-bottom');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```

### Size

Use the `--size` custom property to set the drawer's size. This will be applied to the drawer's width or height depending on its `placement`.

```html
<wa-drawer label="Drawer" class="drawer-custom-size" style="--size: 50vw;">
  This drawer is always 50% of the viewport.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('.drawer-custom-size');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```

### Scrolling

By design, a drawer's height will never exceed 100% of its container. As such, drawers will not scroll with the page to ensure the header and footer are always accessible to the user.

```html
<wa-drawer label="Drawer" class="drawer-scrolling">
  <div style="height: 150vh; border: dashed 2px var(--wa-color-surface-border); padding: 0 1rem;">
    <p>Scroll down and give it a try! 👇</p>
  </div>
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('.drawer-scrolling');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```

### Header Actions

The header shows a functional close button by default. You can use the `header-actions` slot to add additional [buttons](button.md) if needed.

```html
<wa-drawer label="Drawer" class="drawer-header-actions">
  <wa-button class="new-window" slot="header-actions" appearance="plain">
    <wa-icon name="arrow-up-right-from-square" variant="solid" label="Open in new window"></wa-icon>
  </wa-button>
  You can add custom actions to the header, like the button up there to open in a new window.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('.drawer-header-actions');
  const openButton = drawer.nextElementSibling;
  const newWindowButton = drawer.querySelector('.new-window');

  openButton.addEventListener('click', () => (drawer.open = true));
  newWindowButton.addEventListener('click', () => window.open(location.href));
</script>
```

### Light Dismissal

If you want the drawer to close when the user clicks on the overlay, add the `light-dismiss` attribute.

```html
<wa-drawer label="Drawer" light-dismiss class="drawer-light-dismiss">
  This drawer will close when you click on the overlay.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('.drawer-light-dismiss');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```

### Preventing the Drawer from Closing

By default, drawers will close when the user clicks the close button, clicks the overlay, or presses the Escape key. In most cases, the default behavior is the best behavior in terms of UX. However, there are situations where this may be undesirable, such as when data loss will occur.

To keep the drawer open in such cases, you can cancel the `wa-hide` event. When canceled, the drawer will remain open and pulse briefly to draw the user's attention to it.

You can use `event.detail.source` to determine what triggered the request to close. This example prevents the drawer from closing when the overlay is clicked, but allows the close button or Escape to dismiss it.

```html
<wa-drawer label="Drawer" class="drawer-deny-close">
  This drawer will only close when you click the button below.
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('.drawer-deny-close');
  const openButton = drawer.nextElementSibling;
  const closeButton = drawer.querySelector('wa-button[slot="footer"]');

  openButton.addEventListener('click', () => (drawer.open = true));

  // Prevent the drawer from closing unless the close button is clicked
  drawer.addEventListener('wa-hide', event => {
    if (event.detail.source !== closeButton) {
      event.preventDefault();
    }
  });
</script>
```

### Initial Focus

To give focus to a specific element when the drawer opens, use the `autofocus` attribute.

```html
<wa-drawer label="Drawer" class="drawer-focus">
  <wa-input autofocus placeholder="I will have focus when the drawer is opened"></wa-input>
  <wa-button slot="footer" variant="brand" data-drawer="close">Close</wa-button>
</wa-drawer>

<wa-button appearance="filled">Open Drawer</wa-button>

<script>
  const drawer = document.querySelector('.drawer-focus');
  const input = drawer.querySelector('wa-input');
  const openButton = drawer.nextElementSibling;

  openButton.addEventListener('click', () => (drawer.open = true));
</script>
```
