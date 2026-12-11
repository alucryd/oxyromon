# Accordion Item

`<wa-accordion-item>`

Stable [Layout](https://webawesome.com/docs/components/?category=layout) [Since 3.8](https://webawesome.com/docs/resources/changelog#wa_380)

Accordion items are used inside [`<wa-accordion>`](accordion.md) to create expandable sections with accessible headers.

This component must be used as a child of [`<wa-accordion>`](accordion.md). Please see the [Accordion docs](accordion.md) to see examples of this component in action.

```html
<wa-accordion>
  <wa-accordion-item label="Overview">The first section.</wa-accordion-item>
  <wa-accordion-item expanded data-anatomy-subject="true">
    <span slot="label">Shipping &amp; returns</span>
    Orders ship within two business days. Returns are free within 30 days.
  </wa-accordion-item>
  <wa-accordion-item label="Warranty">The third section.</wa-accordion-item>
</wa-accordion>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/accordion-item/accordion-item.js';
```

React 18 and below use the wrapper instead:

```js
import WaAccordionItem from '@awesome.me/webawesome/dist/react/accordion-item/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The accordion item's body content.
- `label` — The accordion item's label. Alternatively, use the `label` attribute.
- `icon` — Optional expand/collapse icon. Works best with `<wa-icon>`.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `label` | `label` | The text label shown in the header. If you need HTML, use the `label` slot instead. | `string` | `''` |
| `expanded` | `expanded` | Expands the accordion item. | `boolean` | `false` |
| `disabled` | `disabled` | Disables the accordion item so it can't be toggled. | `boolean` | `false` |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `expand()` | Expands the accordion item with animation. | — |
| `collapse()` | Collapses the accordion item with animation. | — |
| `toggle()` | Toggles the accordion item's expanded state. | — |
| `focus()` | Focuses the accordion item's trigger button. | `options: FocusOptions` |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--spacing` | The amount of space around and between the item's header and content. | `var(--wa-space-m)` |
| `--show-duration` | The duration of the expand animation. | `var(--wa-transition-normal)` |
| `--hide-duration` | The duration of the collapse animation. | `var(--wa-transition-normal)` |
| `--easing` | The easing of the expand/collapse animation. | `var(--wa-transition-easing)` |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `animating` | Applied while the panel is animating. | `:state(animating)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `accordion-item` | The component's outer wrapper. | `::part(accordion-item)` |
| `heading` | The heading element wrapping the trigger button. Omitted when `heading-level="none"`. | `::part(heading)` |
| `button` | The trigger button that toggles the panel. | `::part(button)` |
| `label` | The container that wraps the label. | `::part(label)` |
| `icon` | The container that wraps the expand/collapse icon. | `::part(icon)` |
| `panel` | The panel that contains the item's content. | `::part(panel)` |
| `content` | The content slot inside the panel. | `::part(content)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-icon>`](icon.md)