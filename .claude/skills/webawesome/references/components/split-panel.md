# Split Panel

`<wa-split-panel>`

Stable [Layout](https://webawesome.com/docs/components/?category=layout) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Split panels display two adjacent panels separated by a draggable divider, letting users resize each side to suit their workflow.

```html
<wa-split-panel>
  <div slot="start" class="split-demo">
    Start
  </div>
  <div slot="end" class="split-demo">
    End
  </div>
</wa-split-panel>

<style>
  .split-demo {
    height: 200px;
    background: var(--wa-color-surface-lowered);
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }
</style>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/split-panel/split-panel.js';
```

React 18 and below use the wrapper instead:

```js
import WaSplitPanel from '@awesome.me/webawesome/dist/react/split-panel/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `start` — Content to place in the start panel.
- `end` — Content to place in the end panel.
- `divider` — The divider. Useful for slotting in a custom icon that renders as a handle.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `position` | `position` | The current position of the divider from the primary panel's edge as a percentage 0-100. Defaults to 50% of the container's initial size. | `number` | `50` |
| `positionInPixels` | `position-in-pixels` | The current position of the divider from the primary panel's edge in pixels. | `number` | — |
| `orientation` | `orientation` | Sets the split panel's orientation. | `'horizontal' \| 'vertical'` | `'horizontal'` |
| `disabled` | `disabled` | Disables resizing. Note that the position may still change as a result of resizing the host element. | `boolean` | `false` |
| `primary` | `primary` | If no primary panel is designated, both panels will resize proportionally when the host element is resized. If a primary panel is designated, it will maintain its size and the other panel will grow or shrink as needed when the host element is resized. | `'start' \| 'end' \| undefined` | — |
| `snap` | `snap` | One or more space-separated values at which the divider should snap. Values can be in pixels or percentages, e.g. `"100px 50%"`. | `string \| undefined` | — |
| `snapThreshold` | `snap-threshold` | How close the divider must be to a snap point until snapping occurs. | `number` | `12` |

### Events

| Name | Description |
| --- | --- |
| `wa-reposition` | Emitted when the divider's position changes. |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--divider-width` | The width of the visible divider. | `4px` |
| `--divider-hit-area` | The invisible region around the divider where dragging can occur. This is usually wider than the divider to facilitate easier dragging. | `12px` |
| `--min` | The minimum allowed size of the primary panel. | `0` |
| `--max` | The maximum allowed size of the primary panel. | `100%` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `start` | The start panel. | `::part(start)` |
| `end` | The end panel. | `::part(end)` |
| `panel` | Targets both the start and end panels. | `::part(panel)` |
| `divider` | The divider that separates the start and end panels. | `::part(divider)` |

## Examples

### Initial Position

Set the `position` attribute to change the divider's starting position, given as a percentage of the available space (`50` by default). To set it in pixels instead, use the `position-in-pixels` attribute.

```html
<wa-split-panel position="75">
  <div slot="start" class="split-demo">
    Start
  </div>
  <div slot="end" class="split-demo">
    End
  </div>
</wa-split-panel>
```

```html
<wa-split-panel position-in-pixels="150">
  <div slot="start" class="split-demo">
    Start
  </div>
  <div slot="end" class="split-demo">
    End
  </div>
</wa-split-panel>
```

### Orientation

Set the `orientation` attribute to `vertical` and provide a height to render the split panel in a vertical orientation where the start and end panels are stacked.

```html
<wa-split-panel orientation="vertical" style="height: 400px;">
  <div slot="start" class="split-demo" style="height: 100%;">
    Start
  </div>
  <div slot="end" class="split-demo" style="height: 100%;">
    End
  </div>
</wa-split-panel>
```

### Snapping

To snap panels at specific positions while dragging, add the `snap` attribute with one or more space-separated values. Values must be in pixels or percentages. For example, to snap the panel at `100px` and `50%`, use `snap="100px 50%"`. You can also customize how close the divider must be before snapping with the `snap-threshold` attribute.

```html
<div class="split-panel-snapping">
  <wa-split-panel snap="100px 50%">
    <div slot="start" class="split-demo">
      Start
    </div>
    <div slot="end" class="split-demo">
      End
    </div>
  </wa-split-panel>

  <div class="split-panel-snapping-dots"></div>
</div>

<style>
  .split-panel-snapping {
    position: relative;
  }

  .split-panel-snapping-dots::before,
  .split-panel-snapping-dots::after {
    content: '';
    position: absolute;
    bottom: -12px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--wa-color-neutral-fill-loud);
    transform: translateX(-3px);
  }

  .split-panel-snapping-dots::before {
    left: 100px;
  }

  .split-panel-snapping-dots::after {
    left: 50%;
  }
</style>
```

### Disabled

Add the `disabled` attribute to prevent the divider from being repositioned.

```html
<wa-split-panel disabled>
  <div slot="start" class="split-demo">
    Start
  </div>
  <div slot="end" class="split-demo">
    End
  </div>
</wa-split-panel>
```

### Primary Panel

By default, both panels will grow or shrink proportionally when the host element is resized. If a primary panel is designated, it will maintain its size and the secondary panel will grow or shrink to fit the remaining space. You can set the primary panel to `start` or `end` using the `primary` attribute.

Try resizing the example below with each option and notice how the panels respond.

```html
<div class="split-panel-primary">
  <wa-split-panel>
    <div slot="start" class="split-demo">
      Start
    </div>
    <div slot="end" class="split-demo">
      End
    </div>
  </wa-split-panel>

  <wa-divider></wa-divider>

  <wa-select label="Primary Panel" style="max-width: 200px;">
    <wa-option value="" selected>None</wa-option>
    <wa-option value="start">Start</wa-option>
    <wa-option value="end">End</wa-option>
  </wa-select>
</div>

<script>
  const container = document.querySelector('.split-panel-primary');
  const splitPanel = container.querySelector('wa-split-panel');
  const select = container.querySelector('wa-select');

  select.addEventListener('change', () => (splitPanel.primary = select.value));
</script>
```

### Min & Max

To set a minimum or maximum size of the primary panel, use the `--min` and `--max` custom properties. Since the secondary panel is flexible, size constraints can only be applied to the primary panel. If no primary panel is designated, these constraints will be applied to the `start` panel.

This examples demonstrates how you can ensure both panels are at least 150px using `--min`, `--max`, and the `calc()` function.

```html
<wa-split-panel style="--min: 150px; --max: calc(100% - 150px);">
  <div slot="start" class="split-demo">
    Start
  </div>
  <div slot="end" class="split-demo">
    End
  </div>
</wa-split-panel>
```

### Nested Split Panels

Create complex layouts that can be repositioned independently by nesting split panels.

```html
<wa-split-panel>
  <div slot="start" class="split-demo" style="height: 400px;">
    Start
  </div>
  <div slot="end">
    <wa-split-panel orientation="vertical" style="height: 400px;">
      <div slot="start" class="split-demo" style="height: 100%;">
        Top
      </div>
      <div slot="end" class="split-demo" style="height: 100%;">
        Bottom
      </div>
    </wa-split-panel>
  </div>
</wa-split-panel>
```

### Customizing the Divider

You can target the `divider` part to apply CSS properties to the divider. To add a custom handle, slot an icon into the `divider` slot. When customizing the divider, make sure to think about focus styles for keyboard users.

```html
<wa-split-panel style="--divider-width: 20px;">
  <wa-icon slot="divider" name="grip-vertical" variant="solid"></wa-icon>
  <div slot="start" class="split-demo">
    Start
  </div>
  <div slot="end" class="split-demo">
    End
  </div>
</wa-split-panel>
```

Here's a more elaborate example that changes the divider's color and width and adds a styled handle.

```html
<div class="split-panel-divider">
  <wa-split-panel>
    <wa-icon slot="divider" name="grip-vertical" variant="solid"></wa-icon>
    <div slot="start" class="split-demo">
      Start
    </div>
    <div slot="end" class="split-demo">
      End
    </div>
  </wa-split-panel>
</div>

<style>
  .split-panel-divider wa-split-panel {
    --divider-width: 4px;
  }

  .split-panel-divider wa-split-panel::part(divider) {
    background-color: var(--wa-color-red-50);
  }

  .split-panel-divider wa-icon {
    position: absolute;
    border-radius: var(--wa-border-radius-l);
    background: var(--wa-color-red-50);
    color: white;
    padding: 0.5rem 0.25rem;
  }

  .split-panel-divider wa-split-panel::part(divider):focus-visible {
    background-color: var(--wa-color-blue-50);
  }

  .split-panel-divider wa-split-panel:focus-within wa-icon {
    background-color: var(--wa-color-blue-50);
    color: white;
  }
</style>
```
