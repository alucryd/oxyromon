# Slider

`<wa-slider>`

Stable [Forms](https://webawesome.com/docs/components/?category=forms) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Sliders let users choose a numeric value within a defined range by dragging a thumb along a track.

```html
<wa-slider
  label="Number of users"
  hint="Limit six per team"
  name="value"
  value="3"
  min="0"
  max="6"
  with-markers
  with-tooltip
>
  <span slot="reference">Less</span>
  <span slot="reference">More</span>
</wa-slider>
```

```html
<wa-slider label="Number of users" hint="Limit six per team" value="3" min="0" max="6">
  <span slot="reference">Less</span>
  <span slot="reference">More</span>
</wa-slider>
```

This component works with standard `<form>` elements. See [form controls](https://webawesome.com/docs/form-controls) for form submission and client-side validation.

**Contents:** API · Examples (Label, Hint, Min, Max & Step, Showing a Tooltip, Showing Markers, Adding References, Range Selection, Vertical Sliders, Size, Indicator Offset, Disabled, Readonly, Formatting the Value, Reacting to Input, Filtering with a Range)

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/slider/slider.js';
```

React 18 and below use the wrapper instead:

```js
import WaSlider from '@awesome.me/webawesome/dist/react/slider/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `label` — The slider label. Alternatively, you can use the `label` attribute.
- `hint` — Text that describes how to use the input. Alternatively, you can use the `hint` attribute. instead.
- `reference` — One or more reference labels to show visually below the slider.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `label` | `label` | The slider's label. If you need to provide HTML in the label, use the `label` slot instead. | `string` | `''` |
| `hint` | `hint` | The slider hint. If you need to display HTML, use the hint slot instead. | `string` | `''` |
| `name` | `name` | The name of the slider. This will be submitted with the form as a name/value pair. | `string \| null` | `null` |
| `minValue` | `min-value` | The minimum value of a range selection. Used only when range attribute is set. | `number` | `0` |
| `maxValue` | `max-value` | The maximum value of a range selection. Used only when range attribute is set. | `number` | `50` |
| `defaultValue` | `value` | The default value of the form control. Primarily used for resetting the form control. | `number` | — |
| `value` | — | The current value of the slider, submitted as a name/value pair with form data. | `number` | — |
| `range` | `range` | Converts the slider to a range slider with two thumbs. | `boolean` | `false` |
| `isRange` | — | Get if this is a range slider | `boolean` | — |
| `disabled` | `disabled` | Disables the slider. | `boolean` | `false` |
| `readonly` | `readonly` | Makes the slider a read-only field. | `boolean` | `false` |
| `orientation` | `orientation` | The orientation of the slider. | `'horizontal' \| 'vertical'` | `'horizontal'` |
| `size` | `size` | The slider's size. | `'xs' \| 's' \| 'm' \| 'l' \| 'xl'` | `'m'` |
| `indicatorOffset` | `indicator-offset` | The starting value from which to draw the slider's fill, which is based on its current value. | `number` | — |
| `min` | `min` | The minimum value allowed. | `number` | `0` |
| `max` | `max` | The maximum value allowed. | `number` | `100` |
| `step` | `step` | The granularity the value must adhere to when incrementing and decrementing. Steps are counted from `min`. | `number` | `1` |
| `autofocus` | `autofocus` | Tells the browser to focus the slider when the page loads or a dialog is shown. | `boolean` | — |
| `tooltipDistance` | `tooltip-distance` | The distance of the tooltip from the slider's thumb. | `number` | `8` |
| `tooltipPlacement` | `tooltip-placement` | The placement of the tooltip in reference to the slider's thumb. | `'top' \| 'right' \| 'bottom' \| 'left'` | `'top'` |
| `withMarkers` | `with-markers` | Draws markers at each step along the slider. | `boolean` | `false` |
| `withTooltip` | `with-tooltip` | Draws a tooltip above the thumb when the control has focus or is dragged. | `boolean` | `false` |
| `withLabel` | `with-label` | Only required for SSR. Set to `true` if you're slotting in a `label` element so the server-rendered markup includes the label before the component hydrates on the client. | `boolean` | `false` |
| `withHint` | `with-hint` | Only required for SSR. Set to `true` if you're slotting in a `hint` element so the server-rendered markup includes the hint before the component hydrates on the client. | `boolean` | `false` |
| `valueFormatter` | — | A custom formatting function to apply to the value. This will be shown in the tooltip and announced by screen readers. Must be set with JavaScript. Property only. | `(value: number) => string` | — |
| `form` | — | By default, form controls are associated with the nearest containing `<form>` element. This attribute allows you to place the form control outside of a form and associate it with the form that has this `id`. The form must be in the same document or shadow root for this to work. | `HTMLFormElement \| null` | — |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `focus()` | Sets focus to the slider. | — |
| `blur()` | Removes focus from the slider. | — |
| `stepDown()` | Decreases the slider's value by `step`. This is a programmatic change, so `input` and `change` events will not be emitted when this is called. | — |
| `stepUp()` | Increases the slider's value by `step`. This is a programmatic change, so `input` and `change` events will not be emitted when this is called. | — |
| `setCustomValidity()` | Sets a custom validation message. While the message is set, the form control is invalid and the message is shown when validity is reported. Pass an empty string to clear it. | `message: string` |

### Events

| Name | Description |
| --- | --- |
| `change` | Emitted when an alteration to the control's value is committed by the user. |
| `blur` | Emitted when the control loses focus. |
| `focus` | Emitted when the control gains focus. |
| `input` | Emitted when the control receives input. |
| `wa-invalid` | Emitted when the form control has been checked for validity and its constraints aren't satisfied. |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--track-size` | The height or width of the slider's track. | `0.75em` |
| `--marker-width` | The width of each individual marker. | `0.1875em` |
| `--marker-height` | The height of each individual marker. | `0.1875em` |
| `--thumb-width` | The width of the thumb. | `1.25em` |
| `--thumb-height` | The height of the thumb. | `1.25em` |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `disabled` | Applied when the slider is disabled. | `:state(disabled)` |
| `dragging` | Applied when the slider is being dragged. | `:state(dragging)` |
| `focused` | Applied when the slider has focus. | `:state(focused)` |
| `user-valid` | Applied when the slider is valid and the user has sufficiently interacted with it. | `:state(user-valid)` |
| `user-invalid` | Applied when the slider is invalid and the user has sufficiently interacted with it. | `:state(user-invalid)` |
| `required` | Applied when the form control is required. | `:state(required)` |
| `optional` | Applied when the form control is not required. | `:state(optional)` |
| `valid` | Applied when the form control passes validation. | `:state(valid)` |
| `invalid` | Applied when the form control fails validation. | `:state(invalid)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `label` | The element that contains the sliders's label. | `::part(label)` |
| `hint` | The element that contains the slider's description. | `::part(hint)` |
| `slider` | The focusable element with `role="slider"`. Contains the track and reference slot. | `::part(slider)` |
| `track` | The slider's track. | `::part(track)` |
| `indicator` | The colored indicator that shows from the start of the slider to the current value. | `::part(indicator)` |
| `markers` | The container that holds all the markers when `with-markers` is used. | `::part(markers)` |
| `marker` | The individual markers that are shown when `with-markers` is used. | `::part(marker)` |
| `references` | The container that holds references that get slotted in. | `::part(references)` |
| `thumb` | The slider's thumb. | `::part(thumb)` |
| `thumb-min` | The min value thumb in a range slider. | `::part(thumb-min)` |
| `thumb-max` | The max value thumb in a range slider. | `::part(thumb-max)` |
| `tooltip` | The tooltip, a `<wa-tooltip>` element. | `::part(tooltip)` |
| `tooltip__tooltip` | The tooltip's `tooltip` part. | `::part(tooltip__tooltip)` |
| `tooltip__body` | The tooltip's `body` part. | `::part(tooltip__body)` |
| `tooltip__arrow` | The tooltip's popup's `arrow` part. | `::part(tooltip__arrow)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-popup>`](popup.md)
-   [`<wa-tooltip>`](tooltip.md)

## Examples

### Label

Use the `label` attribute to give the slider an accessible label. For labels that contain HTML, use the `label` slot instead.

```html
<wa-slider label="Volume" min="0" max="100"></wa-slider>
```

### Hint

Add descriptive hint to a slider with the `hint` attribute. For hints that contain HTML, use the `hint` slot instead.

```html
<wa-slider label="Volume" hint="Controls the volume of the current song." min="0" max="100" value="50"></wa-slider>
```

### Min, Max & Step

Use the `min` and `max` attributes to define the slider's range, and the `step` attribute to control the increment between values.

```html
<wa-slider label="Between zero and one" min="0" max="1" step="0.1" value="0.5" with-tooltip></wa-slider>
```

### Showing a Tooltip

Use the `with-tooltip` attribute to display a tooltip with the current value when the slider is focused or being dragged.

```html
<wa-slider label="Quality" name="quality" min="0" max="100" value="50" with-tooltip></wa-slider>
```

### Showing Markers

Use the `with-markers` attribute to display visual indicators at each step increment. This works best with sliders that have a smaller range of values.

```html
<wa-slider label="Size" name="size" min="0" max="8" value="4" with-markers></wa-slider>
```

### Adding References

Use the `reference` slot to add contextual labels below the slider. References are automatically spaced using `space-between`, making them easy to align with the start, center, and end positions.

```html
<wa-slider
  label="Speed"
  name="speed"
  min="1"
  max="5"
  value="3"
  with-markers
  hint="Controls the speed of the thing you're currently doing."
>
  <span slot="reference">Slow</span>
  <span slot="reference">Medium</span>
  <span slot="reference">Fast</span>
</wa-slider>
```

**Show a reference next to a specific marker.**  
Add `position: absolute` to the reference and set `left`, `right`, `top`, or `bottom` to a percentage that matches the marker's position.

### Range Selection

Use the `range` attribute to enable dual-thumb selection for choosing a range of values. Set the initial thumb positions with the `min-value` and `max-value` attributes.

```html
<wa-slider
  label="Price Range"
  hint="Select minimum and maximum price"
  name="price"
  range
  min="0"
  max="100"
  min-value="20"
  max-value="80"
  with-tooltip
  id="slider__range"
>
  <span slot="reference">$0</span>
  <span slot="reference">$50</span>
  <span slot="reference">$100</span>
</wa-slider>

<script>
  const slider = document.getElementById('slider__range');
  const formatter = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', maximumFractionDigits: 0 });

  customElements.whenDefined('wa-slider').then(() => {
    slider.valueFormatter = value => formatter.format(value);
  });
</script>
```

For range sliders, the `minValue` and `maxValue` properties represent the current positions of the thumbs. When the form is submitted, both values will be included as separate entries with the same name.

```ts
const slider = document.querySelector('wa-slider[range]');

// Get the current values
console.log(`Min value: ${slider.minValue}, Max value: ${slider.maxValue}`);

// Set the values programmatically
slider.minValue = 30;
slider.maxValue = 70;
```

### Vertical Sliders

Set the `orientation` attribute to `vertical` to create a vertical slider. Vertical sliders automatically center themselves and fill the available vertical space.

```html
<div style="display: flex; gap: 1rem;">
  <wa-slider orientation="vertical" label="Volume" name="volume" value="65" style="width: 80px"></wa-slider>

  <wa-slider orientation="vertical" label="Bass" name="bass" value="50" style="width: 80px"></wa-slider>

  <wa-slider orientation="vertical" label="Treble" name="treble" value="40" style="width: 80px"></wa-slider>
</div>
```

Range sliders can also be vertical.

```html
<div style="height: 300px; display: flex; align-items: center; gap: 2rem;">
  <wa-slider
    label="Temperature Range"
    orientation="vertical"
    range
    min="0"
    max="100"
    min-value="30"
    max-value="70"
    with-tooltip
    tooltip-placement="right"
    id="slider__vertical-range"
  >
  </wa-slider>
</div>

<script>
  const slider = document.getElementById('slider__vertical-range');
  slider.valueFormatter = value => {
    return new Intl.NumberFormat('en', {
      style: 'unit',
      unit: 'fahrenheit',
      unitDisplay: 'short',
      minimumFractionDigits: 0,
      maximumFractionDigits: 1,
    }).format(value);
  };
</script>
```

### Size

Control the slider's size with the `size` attribute. Valid options are `xs`, `s`, `m`, `l`, and `xl`.

```html
<div class="wa-stack">
  <wa-slider size="xs" value="50" label="Extra small"></wa-slider>
  <wa-slider size="s" value="50" label="Small"></wa-slider>
  <wa-slider size="m" value="50" label="Medium"></wa-slider>
  <wa-slider size="l" value="50" label="Large"></wa-slider>
  <wa-slider size="xl" value="50" label="Extra large"></wa-slider>
</div>
```

### Indicator Offset

By default, the filled indicator extends from the minimum value to the current position. Use the `indicator-offset` attribute to change the starting point of this visual indicator.

```html
<wa-slider
  label="User Friendliness"
  hint="Did you find our product easy to use?"
  name="value"
  value="0"
  min="-5"
  max="5"
  indicator-offset="0"
  with-markers
  with-tooltip
>
  <span slot="reference">Easy</span>
  <span slot="reference">Moderate</span>
  <span slot="reference">Difficult</span>
</wa-slider>
```

### Disabled

Use the `disabled` attribute to disable a slider.

```html
<wa-slider label="Disabled" value="50" disabled></wa-slider>
```

### Readonly

Use the `readonly` attribute to show a value that users can't change by dragging. Unlike `disabled`, a readonly slider stays focusable and its value is still submitted with the form.

```html
<wa-slider label="Server load" value="72" min="0" max="100" with-tooltip readonly></wa-slider>
```

### Formatting the Value

Customize how values are displayed in tooltips and announced to screen readers using the `valueFormatter` property. Set it to a function that accepts a number and returns a formatted string. The [`Intl.NumberFormat API`](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Intl/NumberFormat) is particularly useful for this.

```html
<!-- Percent -->
<wa-slider
  id="slider__percent"
  label="Percentage"
  name="percentage"
  value="0.5"
  min="0"
  max="1"
  step=".01"
  with-tooltip
></wa-slider
><br />

<script>
  const slider = document.getElementById('slider__percent');
  const formatter = new Intl.NumberFormat('en-US', { style: 'percent' });

  customElements.whenDefined('wa-slider').then(() => {
    slider.valueFormatter = value => formatter.format(value);
  });
</script>

<!-- Duration -->
<wa-slider id="slider__duration" label="Duration" name="duration" value="12" min="0" max="24" with-tooltip></wa-slider
><br />

<script>
  const slider = document.getElementById('slider__duration');
  const formatter = new Intl.NumberFormat('en-US', { style: 'unit', unit: 'hour', unitDisplay: 'long' });

  customElements.whenDefined('wa-slider').then(() => {
    slider.valueFormatter = value => formatter.format(value);
  });
</script>

<!-- Currency -->
<wa-slider id="slider__currency" label="Currency" name="currency" min="0" max="100" value="50" with-tooltip></wa-slider>

<script>
  const slider = document.getElementById('slider__currency');
  const formatter = new Intl.NumberFormat('en-US', {
    style: 'currency',
    currency: 'USD',
    currencyDisplay: 'symbol',
    maximumFractionDigits: 0,
  });

  customElements.whenDefined('wa-slider').then(() => {
    slider.valueFormatter = value => formatter.format(value);
  });
</script>
```

### Reacting to Input

The slider emits an `input` event as the user drags, so you can drive live UI from its value in real time. Here, moving the slider resizes the preview text.

```html
<div class="text-size-demo">
  <p class="text-size-preview">The quick brown fox jumps over the lazy dog.</p>

  <wa-divider></wa-divider>

  <wa-slider label="Text size" min="12" max="48" value="18" with-tooltip></wa-slider>
</div>

<script>
  const demo = document.querySelector('.text-size-demo');
  const slider = demo.querySelector('wa-slider');
  const preview = demo.querySelector('.text-size-preview');

  slider.addEventListener('input', () => {
    preview.style.fontSize = `${slider.value}px`;
  });
</script>

<style>
  .text-size-demo .text-size-preview {
    margin: 0 0 1rem;
    font-size: 18px;
    transition: font-size 75ms ease;
  }
</style>
```

### Filtering with a Range

A range slider's two thumbs make it a natural filter control. Here, dragging the thumbs hides list items whose price falls outside the selected range.

```html
<div class="price-filter-demo">
  <ul class="price-filter-list">
    <li data-price="15">Sticker pack — $15</li>
    <li data-price="30">T-shirt — $30</li>
    <li data-price="55">Hoodie — $55</li>
    <li data-price="80">Backpack — $80</li>
    <li data-price="120">Jacket — $120</li>
  </ul>

  <wa-divider></wa-divider>

  <wa-slider
    id="price-filter"
    label="Price range"
    range
    min="0"
    max="150"
    min-value="0"
    max-value="150"
    with-tooltip
  ></wa-slider>
</div>

<script>
  const demo = document.querySelector('.price-filter-demo');
  const slider = demo.querySelector('wa-slider');
  const items = demo.querySelectorAll('.price-filter-list li');
  const currency = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', maximumFractionDigits: 0 });

  function filter() {
    items.forEach(item => {
      const price = Number(item.dataset.price);
      item.hidden = price < slider.minValue || price > slider.maxValue;
    });
  }

  customElements.whenDefined('wa-slider').then(() => {
    slider.valueFormatter = value => currency.format(value);
    slider.addEventListener('input', filter);
    filter();
  });
</script>

<style>
  .price-filter-demo .price-filter-list {
    list-style: none;
    margin: 0 0 1rem;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    min-height: 13rem;
  }

  .price-filter-demo .price-filter-list li {
    padding: 0.5rem 0.75rem;
    border-radius: var(--wa-border-radius-m);
    background-color: color-mix(in srgb, var(--wa-color-brand-fill-loud) 10%, transparent);
  }
</style>
```
