# Dropdown Item

`<wa-dropdown-item>`

Stable [Actions](https://webawesome.com/docs/components/?category=actions) [Since 3.0](https://webawesome.com/docs/resources/changelog#wa_300)

Dropdown items represent selectable entries within a dropdown menu, including standard actions, checkable items, and submenu triggers.

This component must be used as a child of [`<wa-dropdown>`](dropdown.md). Please see the [Dropdown docs](dropdown.md) to see examples of this component in action.

```html
<!-- dropdown is an overlay that won't render on a static stage, so the items show among dimmed siblings. -->
<div style="display: flex; flex-direction: column;">
  <wa-dropdown-item><wa-icon slot="icon" name="copy"></wa-icon>Copy<span slot="details">⌘C</span></wa-dropdown-item>
  <wa-dropdown-item data-anatomy-subject="true"
    ><wa-icon slot="icon" name="scissors"></wa-icon>Cut<span slot="details">⌘X</span></wa-dropdown-item
  >
  <wa-dropdown-item><wa-icon slot="icon" name="trash"></wa-icon>Delete</wa-dropdown-item>
</div>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/dropdown-item/dropdown-item.js';
```

React 18 and below use the wrapper instead:

```js
import WaDropdownItem from '@awesome.me/webawesome/dist/react/dropdown-item/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The dropdown item's label.
- `icon` — An optional icon to display before the label.
- `details` — Additional content or details to display after the label.
- `submenu` — Submenu items, typically `<wa-dropdown-item>` elements, to create a nested menu.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `variant` | `variant` | The type of menu item to render. | `'danger' \| 'default'` | `'default'` |
| `value` | `value` | An optional value for the menu item. This is useful for determining which item was selected when listening to the dropdown's `wa-select` event. | `string` | — |
| `type` | `type` | Set to `checkbox` to make the item a checkbox. | `'normal' \| 'checkbox'` | `'normal'` |
| `checked` | `checked` | Set to true to check the dropdown item. Only valid when `type` is `checkbox`. | `boolean` | `false` |
| `disabled` | `disabled` | Disables the dropdown item. | `boolean` | `false` |
| `submenuOpen` | `submenuOpen` | Whether the submenu is currently open. | `boolean` | `false` |
| `href` | `href` | When set, selecting the item will navigate to this URL. The item remains a menu item for assistive devices, so make sure the label describes where the link goes. Ignored when the item has a submenu. | `string` | — |
| `target` | `target` | Tells the browser where to open the link. Only used when `href` is present. | `'_blank' \| '_parent' \| '_self' \| '_top'` | — |
| `rel` | `rel` | When using `href`, this attribute will map to the underlying link's `rel` attribute. | `string` | — |
| `download` | `download` | Tells the browser to download the linked file as this filename. Only used when `href` is present. | `string` | — |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `openSubmenu()` | Opens the submenu. | — |
| `closeSubmenu()` | Closes the submenu. | — |

### Events

| Name | Description |
| --- | --- |
| `blur` | Emitted when the dropdown item loses focus. |
| `focus` | Emitted when the dropdown item gains focus. |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `active` | Applied when the item is the active item in the menu. | `:state(active)` |
| `checked` | Applied when the item is checked. | `:state(checked)` |
| `disabled` | Applied when the item is disabled. | `:state(disabled)` |
| `has-submenu` | Applied when the item has a submenu. | `:state(has-submenu)` |
| `link` | Applied when the item is a link (i.e. `href` is set). | `:state(link)` |
| `submenu-open` | Applied when the item's submenu is open. | `:state(submenu-open)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `checkmark` | The checkmark icon (a `<wa-icon>` element) when the item is a checkbox. | `::part(checkmark)` |
| `icon` | The container for the icon slot. | `::part(icon)` |
| `label` | The container for the label slot. | `::part(label)` |
| `details` | The container for the details slot. | `::part(details)` |
| `submenu-icon` | The submenu indicator icon (a `<wa-icon>` element). | `::part(submenu-icon)` |
| `submenu` | The submenu container. | `::part(submenu)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-icon>`](icon.md)