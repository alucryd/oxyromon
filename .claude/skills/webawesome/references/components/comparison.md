# Comparison

`<wa-comparison>`

Stable [Media](https://webawesome.com/docs/components/?category=media) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Comparisons show the visual differences between two pieces of similar content using a draggable divider. Use them for before/after images, design revisions, or side-by-side previews.

Compare two pieces of content with a divider users can drag across them. It's most often used for before/after images — for best results, the two sides should share the same dimensions. Any content works, though; see the [theme page](https://webawesome.com/docs/themes) for a full-UI example.

```html
<wa-comparison>
  <img
    slot="before"
    src="https://images.unsplash.com/photo-1517331156700-3c241d2b4d83?ixlib=rb-1.2.1&ixid=eyJhcHBfaWQiOjEyMDd9&auto=format&fit=crop&w=800&q=80&sat=-100&bri=-5"
    alt="Grayscale version of kittens in a basket looking around."
  />
  <img
    slot="after"
    src="https://images.unsplash.com/photo-1517331156700-3c241d2b4d83?ixlib=rb-1.2.1&ixid=eyJhcHBfaWQiOjEyMDd9&auto=format&fit=crop&w=800&q=80"
    alt="Color version of kittens in a basket looking around."
  />
</wa-comparison>
```

**The divider is keyboard accessible.**  
Focus it and use the arrow keys — shift + arrow moves in larger steps, and home / end jump to either end.

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/comparison/comparison.js';
```

React 18 and below use the wrapper instead:

```js
import WaComparison from '@awesome.me/webawesome/dist/react/comparison/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `before` — The before content, often an `<img>` or `<svg>` element.
- `after` — The after content, often an `<img>` or `<svg>` element.
- `handle` — The icon used inside the handle.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `position` | `position` | The position of the divider as a percentage. | `number` | `50` |

### Events

| Name | Description |
| --- | --- |
| `change` | Emitted when the position changes. |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--divider-width` | The width of the dividing line. | — |
| `--handle-size` | The size of the compare handle. | — |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `dragging` | Applied when the comparison is being dragged. | `:state(dragging)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `comparison` | The component's outer wrapper. | `::part(comparison)` |
| `before` | The container that wraps the before content. | `::part(before)` |
| `after` | The container that wraps the after content. | `::part(after)` |
| `divider` | The divider that separates the before and after content. | `::part(divider)` |
| `handle` | The handle that the user drags to expose the after content. | `::part(handle)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-icon>`](icon.md)

## Examples

### Initial Position

Use the `position` attribute to set the initial position of the slider. This is a percentage from `0` to `100`.

```html
<wa-comparison position="25">
  <img
    slot="before"
    src="https://images.unsplash.com/photo-1520903074185-8eca362b3dce?ixlib=rb-1.2.1&ixid=eyJhcHBfaWQiOjEyMDd9&auto=format&fit=crop&w=1200&q=80"
    alt="A person sitting on bricks wearing untied boots."
  />
  <img
    slot="after"
    src="https://images.unsplash.com/photo-1520640023173-50a135e35804?ixlib=rb-1.2.1&ixid=eyJhcHBfaWQiOjEyMDd9&auto=format&fit=crop&w=2250&q=80"
    alt="A person sitting on a yellow curb tying shoelaces on a boot."
  />
</wa-comparison>
```
