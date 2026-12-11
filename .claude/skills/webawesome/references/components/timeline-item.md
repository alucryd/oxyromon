# Timeline Item

`<wa-timeline-item>`

Experimental [Layout](https://webawesome.com/docs/components/?category=layout) [Since 3.16](https://webawesome.com/docs/resources/changelog#wa_3160)

Timeline items represent a single entry inside a [`<wa-timeline>`](timeline.md), such as one event in an order history or activity feed.

This component must be used as a child of [`<wa-timeline>`](timeline.md). Please see the [Timeline docs](timeline.md) to see examples of this component in action.

```html
<wa-timeline>
  <wa-timeline-item data-anatomy-subject="true">
    <wa-format-date slot="opposite" date="2026-07-22T09:00:00" month="short" day="numeric"></wa-format-date>
    <span class="wa-heading-m">Order placed</span>
    <p>We received your order and will begin processing it shortly.</p>
  </wa-timeline-item>
  <wa-timeline-item>
    <wa-format-date slot="opposite" date="2026-07-24T09:00:00" month="short" day="numeric"></wa-format-date>
    <span class="wa-heading-m">Out for delivery</span>
  </wa-timeline-item>
</wa-timeline>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/timeline-item/timeline-item.js';
```

React 18 and below use the wrapper instead:

```js
import WaTimelineItem from '@awesome.me/webawesome/dist/react/timeline-item/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The item's main content, such as a title and description.
- `opposite` — Optional content shown on the opposite side of the rail from the main content, commonly a date or timestamp, such as a `<wa-format-date>` or `<wa-relative-time>`.
- `icon` — An element, such as `<wa-icon>` or `<wa-avatar>`, shown inside the marker. Icons are drawn at 40% of the marker's size, and an avatar fills the marker.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `variant` | `variant` | Colors the item's marker. Neutral items keep a quiet marker, so a variant stands out against them. The color is cosmetic; pair it with an icon and a clear label when an entry needs to read as failed or flagged. | `'neutral' \| 'brand' \| 'success' \| 'warning' \| 'danger'` | `'neutral'` |
| `withOpposite` | `with-opposite` | Only required for SSR. Set to `true` if you're slotting in an `opposite` element, so the server-rendered markup includes it before the component hydrates on the client. | `boolean` | `false` |
| `withIcon` | `with-icon` | Only required for SSR. Set to `true` if you're slotting in an `icon` element, so the server-rendered markup sizes the marker for it before the component hydrates on the client. | `boolean` | `false` |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--marker-size` | The size of the item's marker when its icon slot is empty. Inherited from `<wa-timeline>`, where it defaults to `1em`; set it here to change it for one item. | — |
| `--icon-marker-size` | The size of the item's marker when its icon slot has content, such as an icon or avatar. Inherited from `<wa-timeline>`, where it defaults to `2em`; set it here to change it for one item. | — |
| `--connector-gap` | The gap between this item's marker and its connector. Inherited from `<wa-timeline>`; set it here to change it for one item. Use a length such as `0px`, not a bare `0`, to remove it. | — |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `timeline-item` | The component's outer wrapper. | `::part(timeline-item)` |
| `marker` | The circular marker that marks the item's position on the timeline. | `::part(marker)` |
| `connector` | The line connecting this item to its neighbors. Each item draws the half leading in and the half leading out, and both carry this part name. | `::part(connector)` |
| `content` | The wrapper around the default slot. | `::part(content)` |
| `opposite` | The wrapper around the `opposite` slot. | `::part(opposite)` |

### SSR

Learn more about [Server-Side Rendering (SSR)](https://webawesome.com/docs/ssr).

If you slot content into `opposite`, set the `with-opposite` attribute, otherwise the opposite column won't render until the item hydrates on the client. Likewise, if you slot content into `icon`, set the `with-icon` attribute, otherwise the marker draws at its smaller default size until the item hydrates.