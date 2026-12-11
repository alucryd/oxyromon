# Button

`<wa-button>`

Stable [Actions](https://webawesome.com/docs/components/?category=actions) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Buttons represent actions the user can take, such as submitting a form, opening a dialog, or navigating to another page.

```html
<wa-button>Save</wa-button>
```

```html
<wa-button>
  <wa-icon slot="start" name="gear"></wa-icon>
  Settings
  <wa-icon slot="end" name="chevron-right"></wa-icon>
</wa-button>
```

**Contents:** API · Examples (Variant, Appearance, Size, Pill, Link Button, Icon Button, Start & End Decorations, Caret, Loading, Disabled, Custom Width, Customizing)

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/button/button.js';
```

React 18 and below use the wrapper instead:

```js
import WaButton from '@awesome.me/webawesome/dist/react/button/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The button's label.
- `start` — An element, such as `<wa-icon>`, placed before the label.
- `end` — An element, such as `<wa-icon>`, placed after the label.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `variant` | `variant` | The button's theme variant. Defaults to `neutral` if not within another element with a variant. | `'neutral' \| 'brand' \| 'success' \| 'warning' \| 'danger'` | `'neutral'` |
| `appearance` | `appearance` | The button's visual appearance. | `'accent' \| 'filled' \| 'outlined' \| 'filled-outlined' \| 'plain'` | `'accent'` |
| `size` | `size` | The button's size. | `'xs' \| 's' \| 'm' \| 'l' \| 'xl'` | `'m'` |
| `withCaret` | `with-caret` | Draws the button with a caret. Used to indicate that the button triggers a dropdown menu or similar behavior. | `boolean` | `false` |
| `withStart` | `with-start` | Only required for SSR. Set to `true` if you're slotting in a `start` element so the server-rendered markup includes the start slot before the component hydrates on the client. | `boolean` | `false` |
| `withEnd` | `with-end` | Only required for SSR. Set to `true` if you're slotting in an `end` element so the server-rendered markup includes the end slot before the component hydrates on the client. | `boolean` | `false` |
| `disabled` | `disabled` | Disables the button. | `boolean` | `false` |
| `loading` | `loading` | Draws the button in a loading state. | `boolean` | `false` |
| `pill` | `pill` | Draws a pill-style button with rounded edges. | `boolean` | `false` |
| `type` | `type` | The type of button. Note that the default value is `button` instead of `submit`, which is opposite of how native `<button>` elements behave. When the type is `submit`, the button will submit the surrounding form. | `'button' \| 'submit' \| 'reset'` | `'button'` |
| `name` | `name` | The name of the button, submitted as a name/value pair with form data, but only when this button is the submitter. This attribute is ignored when `href` is present. | `string \| null` | `null` |
| `value` | `value` | The value of the button, submitted as a pair with the button's name as part of the form data, but only when this button is the submitter. This attribute is ignored when `href` is present. | `string` | — |
| `href` | `href` | When set, the underlying button will be rendered as an `<a>` with this `href` instead of a `<button>`. | `string` | — |
| `target` | `target` | Tells the browser where to open the link. Only used when `href` is present. | `'_blank' \| '_parent' \| '_self' \| '_top'` | — |
| `rel` | `rel` | When using `href`, this attribute will map to the underlying link's `rel` attribute. | `string \| undefined` | — |
| `download` | `download` | Tells the browser to download the linked file as this filename. Only used when `href` is present. | `string \| undefined` | — |
| `formAction` | `formaction` | Used to override the form owner's `action` attribute. | `string` | — |
| `formEnctype` | `formenctype` | Used to override the form owner's `enctype` attribute. | `'application/x-www-form-urlencoded' \| 'multipart/form-data' \| 'text/plain'` | — |
| `formMethod` | `formmethod` | Used to override the form owner's `method` attribute. | `'post' \| 'get'` | — |
| `formNoValidate` | `formnovalidate` | Used to override the form owner's `novalidate` attribute. | `boolean` | — |
| `formTarget` | `formtarget` | Used to override the form owner's `target` attribute. | `'_self' \| '_blank' \| '_parent' \| '_top' \| string` | — |
| `form` | — | By default, form controls are associated with the nearest containing `<form>` element. This attribute allows you to place the form control outside of a form and associate it with the form that has this `id`. The form must be in the same document or shadow root for this to work. | `HTMLFormElement \| null` | — |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `click()` | Simulates a click on the button. | — |
| `focus()` | Sets focus on the button. | `options: FocusOptions` |
| `blur()` | Removes focus from the button. | — |
| `setCustomValidity()` | Sets a custom validation message. While the message is set, the form control is invalid and the message is shown when validity is reported. Pass an empty string to clear it. | `message: string` |

### Events

| Name | Description |
| --- | --- |
| `blur` | Emitted when the button loses focus. |
| `focus` | Emitted when the button gains focus. |
| `wa-invalid` | Emitted when the form control has been checked for validity and its constraints aren't satisfied. |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `disabled` | Applied when the button is disabled. | `:state(disabled)` |
| `icon-button` | Applied when the button contains only a `<wa-icon>` with no other content. | `:state(icon-button)` |
| `link` | Applied when the button is rendered as a link (i.e. `href` is set). | `:state(link)` |
| `loading` | Applied when the button is in the loading state. | `:state(loading)` |
| `required` | Applied when the form control is required. | `:state(required)` |
| `optional` | Applied when the form control is not required. | `:state(optional)` |
| `valid` | Applied when the form control passes validation. | `:state(valid)` |
| `invalid` | Applied when the form control fails validation. | `:state(invalid)` |
| `user-valid` | Applied when the form control passes validation after the user has interacted with it. | `:state(user-valid)` |
| `user-invalid` | Applied when the form control fails validation after the user has interacted with it. | `:state(user-invalid)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `button` | The component's outer wrapper. | `::part(button)` |
| `start` | The container that wraps the `start` slot. | `::part(start)` |
| `label` | The button's label. | `::part(label)` |
| `end` | The container that wraps the `end` slot. | `::part(end)` |
| `caret` | The button's caret icon, a `<wa-icon>` element. | `::part(caret)` |
| `spinner` | The spinner that shows when the button is in the loading state. | `::part(spinner)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-icon>`](icon.md)
-   [`<wa-spinner>`](spinner.md)

## Examples

### Variant

Use the `variant` attribute to set the button's [semantic variant](https://webawesome.com/docs/theming-overview#variants).

```html
<div class="wa-cluster wa-gap-2xs">
  <wa-button variant="neutral">Neutral</wa-button>
  <wa-button variant="brand">Brand</wa-button>
  <wa-button variant="success">Success</wa-button>
  <wa-button variant="warning">Warning</wa-button>
  <wa-button variant="danger">Danger</wa-button>
</div>
```

### Appearance

Use the `appearance` attribute to change the button's visual appearance. Pair it with any `variant` for the full matrix.

```html
<div class="wa-stack">
  <div class="wa-cluster wa-gap-2xs">
    <wa-button appearance="accent" variant="neutral">Accent</wa-button>
    <wa-button appearance="filled-outlined" variant="neutral">Filled-Outlined</wa-button>
    <wa-button appearance="filled" variant="neutral">Filled</wa-button>
    <wa-button appearance="outlined" variant="neutral">Outlined</wa-button>
    <wa-button appearance="plain" variant="neutral">Plain</wa-button>
  </div>
  <div class="wa-cluster wa-gap-2xs">
    <wa-button appearance="accent" variant="brand">Accent</wa-button>
    <wa-button appearance="filled-outlined" variant="brand">Filled-Outlined</wa-button>
    <wa-button appearance="filled" variant="brand">Filled</wa-button>
    <wa-button appearance="outlined" variant="brand">Outlined</wa-button>
    <wa-button appearance="plain" variant="brand">Plain</wa-button>
  </div>
  <div class="wa-cluster wa-gap-2xs">
    <wa-button appearance="accent" variant="success">Accent</wa-button>
    <wa-button appearance="filled-outlined" variant="success">Filled-Outlined</wa-button>
    <wa-button appearance="filled" variant="success">Filled</wa-button>
    <wa-button appearance="outlined" variant="success">Outlined</wa-button>
    <wa-button appearance="plain" variant="success">Plain</wa-button>
  </div>
  <div class="wa-cluster wa-gap-2xs">
    <wa-button appearance="accent" variant="warning">Accent</wa-button>
    <wa-button appearance="filled-outlined" variant="warning">Filled-Outlined</wa-button>
    <wa-button appearance="filled" variant="warning">Filled</wa-button>
    <wa-button appearance="outlined" variant="warning">Outlined</wa-button>
    <wa-button appearance="plain" variant="warning">Plain</wa-button>
  </div>
  <div class="wa-cluster wa-gap-2xs">
    <wa-button appearance="accent" variant="danger">Accent</wa-button>
    <wa-button appearance="filled-outlined" variant="danger">Filled-Outlined</wa-button>
    <wa-button appearance="filled" variant="danger">Filled</wa-button>
    <wa-button appearance="outlined" variant="danger">Outlined</wa-button>
    <wa-button appearance="plain" variant="danger">Plain</wa-button>
  </div>
</div>
```

### Size

Use the `size` attribute to change a button's size.

```html
<div class="wa-cluster wa-gap-2xs">
  <wa-button size="xs">Extra Small</wa-button>
  <wa-button size="s">Small</wa-button>
  <wa-button size="m">Medium</wa-button>
  <wa-button size="l">Large</wa-button>
  <wa-button size="xl">Extra Large</wa-button>
</div>
```

### Pill

Use the `pill` attribute to give buttons rounded edges.

```html
<wa-button pill>Pill Button</wa-button>
```

### Link Button

Set the `href` attribute to render the button as an `<a>` under the hood. Provides all the browser's native link behavior (e.g. CMD/CTRL/SHIFT + CLICK) plus the `rel`, `target`, and `download` attributes.

```html
<div class="wa-cluster wa-gap-2xs">
  <wa-button href="https://example.com/">Link</wa-button>
  <wa-button href="https://example.com/" target="_blank">New Window</wa-button>
  <wa-button href="/assets/images/logo.svg" download="shoelace.svg">Download</wa-button>
</div>
```

### Icon Button

When an [icon](icon.md) is the only thing slotted into the label, the button becomes an icon button. Icon buttons work with any appearance or variant.

```html
<div class="wa-cluster wa-gap-2xs">
  <wa-button variant="neutral" appearance="accent"><wa-icon name="house" label="Home"></wa-icon></wa-button>
  <wa-button variant="neutral" appearance="outlined"><wa-icon name="house" label="Home"></wa-icon></wa-button>
  <wa-button variant="neutral" appearance="filled"><wa-icon name="house" label="Home"></wa-icon></wa-button>
  <wa-button variant="neutral" appearance="plain"><wa-icon name="house" label="Home"></wa-icon></wa-button>
</div>
```

**Give icon-only buttons a label.**  
With no text to announce, a screen reader has nothing to read. Add `label` to the icon ([`<wa-icon name="house" label="Home">`](icon.md)) so the button has an accessible name.

### Start & End Decorations

Use the `start` and `end` slots to add presentational elements like [`<wa-icon>`](icon.md) beside the button label.

```html
<div class="wa-cluster wa-gap-2xs">
  <wa-button>
    <wa-icon slot="start" name="gear"></wa-icon>
    Settings
  </wa-button>

  <wa-button>
    <wa-icon slot="end" name="undo"></wa-icon>
    Refresh
  </wa-button>

  <wa-button>
    <wa-icon slot="start" name="link"></wa-icon>
    <wa-icon slot="end" name="arrow-up-right-from-square"></wa-icon>
    Open
  </wa-button>
</div>
```

### Caret

Use the `with-caret` attribute to add a dropdown indicator when a button triggers a dropdown, menu, or popover.

```html
<wa-button with-caret>Options</wa-button>
```

### Loading

Use the `loading` attribute to put a button in a busy state. Its width stays the same, so adjacent elements don't shift.

```html
<div class="wa-cluster wa-gap-2xs">
  <wa-button variant="brand" loading>Brand</wa-button>
  <wa-button variant="success" loading>Success</wa-button>
  <wa-button variant="neutral" loading>Neutral</wa-button>
  <wa-button variant="warning" loading>Warning</wa-button>
  <wa-button variant="danger" loading>Danger</wa-button>
</div>
```

### Disabled

Use the `disabled` attribute to disable a button. It works on link buttons too.

```html
<div class="wa-stack">
  <div class="wa-cluster wa-gap-2xs">
    <wa-button variant="brand" disabled>Brand</wa-button>
    <wa-button variant="success" disabled>Success</wa-button>
    <wa-button variant="neutral" disabled>Neutral</wa-button>
    <wa-button variant="warning" disabled>Warning</wa-button>
    <wa-button variant="danger" disabled>Danger</wa-button>
  </div>

  <div class="wa-cluster wa-gap-2xs">
    <wa-button href="https://example.com/" disabled>Link</wa-button>
    <wa-button href="https://example.com/" target="_blank" disabled>New Window</wa-button>
    <wa-button href="/assets/images/logo.svg" download="shoelace.svg" disabled>Download</wa-button>
  </div>
</div>
```

### Custom Width

Give a button a custom `width` to size it independently of its content — useful for making buttons span their container on smaller screens.

```html
<wa-button style="width: 100%;">Save</wa-button>
```

### Customizing

Target the `base` part to restyle a button from the outside. Use a custom class when you're adding a new variation; to retheme an existing one, target its `variant` attribute instead (e.g. `wa-button[variant="brand"]`).

```html
<wa-button class="pink">Pink Button</wa-button>

<style>
  wa-button.pink::part(button) {
    border-radius: 6px;
    border: solid 2px;
    background: #ff1493;
    border-top-color: #ff7ac1;
    border-left-color: #ff7ac1;
    border-bottom-color: #ad005c;
    border-right-color: #ad005c;
    color: white;
    font-size: 1.125rem;
    box-shadow: 0 2px 10px #0002;
    transition: all var(--wa-transition-slow) var(--wa-transition-easing);
  }

  wa-button.pink::part(button):hover {
    transform: scale(1.05);
  }

  wa-button.pink::part(button):active {
    border-top-color: #ad005c;
    border-right-color: #ff7ac1;
    border-bottom-color: #ff7ac1;
    border-left-color: #ad005c;
    transform: translateY(1px);
  }

  wa-button.pink::part(button):focus-visible {
    outline: dashed 2px deeppink;
    outline-offset: 4px;
  }
</style>
```
