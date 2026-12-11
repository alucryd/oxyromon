# Progress Bar

`<wa-progress-bar>`

Stable [Feedback](https://webawesome.com/docs/components/?category=feedback) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Progress bars show how far along an ongoing operation is as a horizontal fill. Use them for file uploads, multi-step flows, or any task with measurable progress.

```html
<wa-progress-bar value="40"></wa-progress-bar>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/progress-bar/progress-bar.js';
```

React 18 and below use the wrapper instead:

```js
import WaProgressBar from '@awesome.me/webawesome/dist/react/progress-bar/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — A label to show inside the progress indicator.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `value` | `value` | The current progress as a percentage, 0 to 100. | `number` | `0` |
| `indeterminate` | `indeterminate` | When true, percentage is ignored, the label is hidden, and the progress bar is drawn in an indeterminate state. | `boolean` | `false` |
| `label` | `label` | A custom label for assistive devices. | `string` | `''` |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--track-height` | The height of the track. | `1rem` |
| `--track-color` | The color of the track. | `var(--wa-color-neutral-fill-normal)` |
| `--indicator-color` | The color of the indicator. | `var(--wa-color-brand-fill-loud)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `progress-bar` | The component's outer wrapper. | `::part(progress-bar)` |
| `indicator` | The progress bar's indicator. | `::part(indicator)` |
| `label` | The progress bar's label. | `::part(label)` |

## Examples

### Label

Use the `label` attribute to tell assistive devices how to announce the progress bar.

```html
<wa-progress-bar value="50" label="Upload progress"></wa-progress-bar>
```

### Indeterminate

Add the `indeterminate` attribute when an operation is pending but its progress can't be measured. In this state, `value` is ignored and the label, if present, isn't shown.

```html
<wa-progress-bar indeterminate></wa-progress-bar>
```

### Customizing

Set the `--track-height` custom property to change the bar's thickness, and `--track-color` / `--indicator-color` to recolor it.

```html
<wa-progress-bar
  value="60"
  style="
    --track-height: 1.5rem;
    --track-color: var(--wa-color-neutral-fill-quiet);
    --indicator-color: var(--wa-color-success-fill-loud);
  "
></wa-progress-bar>
```

### Showing Values

Use the default slot to show a value inside the bar.

```html
<div class="wa-stack">
  <wa-progress-bar value="50" id="progress-bar-demo">50%</wa-progress-bar>

  <wa-divider></wa-divider>

  <div class="wa-cluster">
    <wa-button pill appearance="filled">
      <wa-icon name="minus" label="Decrease"></wa-icon>
    </wa-button>
    <wa-button pill appearance="filled">
      <wa-icon name="plus" label="Increase"></wa-icon>
    </wa-button>
  </div>
</div>

<script>
  const progressBar = document.querySelector('#progress-bar-demo');
  const subtractButton = document.querySelector('wa-button:has(wa-icon[name="minus"])');
  const addButton = document.querySelector('wa-button:has(wa-icon[name="plus"])');

  addButton.addEventListener('click', () => {
    const value = Math.min(100, progressBar.value + 10);
    progressBar.value = value;
    progressBar.textContent = `${value}%`;
  });

  subtractButton.addEventListener('click', () => {
    const value = Math.max(0, progressBar.value - 10);
    progressBar.value = value;
    progressBar.textContent = `${value}%`;
  });
</script>
```
