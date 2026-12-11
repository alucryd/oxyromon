# Breadcrumb Item

`<wa-breadcrumb-item>`

Stable [Navigation](https://webawesome.com/docs/components/?category=navigation) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Breadcrumb items represent individual links inside a breadcrumb, typically one per level of the site hierarchy.

This component must be used as a child of [`<wa-breadcrumb>`](breadcrumb.md). Please see the [Breadcrumb docs](breadcrumb.md) to see examples of this component in action.

```html
<wa-breadcrumb>
  <wa-breadcrumb-item><wa-icon slot="start" name="house"></wa-icon>Home</wa-breadcrumb-item>
  <wa-breadcrumb-item data-anatomy-subject="true"><wa-icon slot="start" name="folder"></wa-icon>Projects</wa-breadcrumb-item>
  <wa-breadcrumb-item>Overview</wa-breadcrumb-item>
</wa-breadcrumb>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/breadcrumb-item/breadcrumb-item.js';
```

React 18 and below use the wrapper instead:

```js
import WaBreadcrumbItem from '@awesome.me/webawesome/dist/react/breadcrumb-item/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The breadcrumb item's label.
- `start` — An element, such as `<wa-icon>`, placed before the label.
- `end` — An element, such as `<wa-icon>`, placed after the label.
- `separator` — The separator to use for the breadcrumb item. This will only change the separator for this item. If you want to change it for all items in the group, set the separator on `<wa-breadcrumb>` instead.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `href` | `href` | Optional URL to direct the user to when the breadcrumb item is activated. When set, a link will be rendered internally. When unset, a button will be rendered instead. | `string \| undefined` | — |
| `target` | `target` | Tells the browser where to open the link. Only used when `href` is set. | `'_blank' \| '_parent' \| '_self' \| '_top' \| undefined` | — |
| `rel` | `rel` | The `rel` attribute to use on the link. Only used when `href` is set. | `string` | `'noreferrer noopener'` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `label` | The breadcrumb item's label. | `::part(label)` |
| `start` | The container that wraps the `start` slot. | `::part(start)` |
| `end` | The container that wraps the `end` slot. | `::part(end)` |
| `separator` | The container that wraps the separator. | `::part(separator)` |