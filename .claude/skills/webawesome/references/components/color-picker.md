# Color Picker

`<wa-color-picker>`

Stable [Forms](https://webawesome.com/docs/components/?category=forms) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Color pickers let users choose a color from a visual palette or by entering a value. They support HEX, RGB, HSL, and HSV formats with optional alpha channel and swatch presets.

```html
<wa-color-picker label="Select a color"></wa-color-picker>
```

This component works with standard `<form>` elements. See [form controls](https://webawesome.com/docs/form-controls) for form submission and client-side validation.

**Contents:** API · Examples (Label, Hint, Initial Value, Format, Opacity, Uppercase Values, Swatches, Placement, Size, Disabled, Applying the Selected Color)

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/color-picker/color-picker.js';
```

React 18 and below use the wrapper instead:

```js
import WaColorPicker from '@awesome.me/webawesome/dist/react/color-picker/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `label` — The color picker's form label. Alternatively, you can use the `label` attribute.
- `hint` — The color picker's form hint. Alternatively, you can use the `hint` attribute.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `value` | — | The current value of the color picker. The value's format will vary based the `format` attribute. To get the value in a specific format, use the `getFormattedValue()` method. The value is submitted as a name/value pair with form data. | — | — |
| `defaultValue` | `value` | The default value of the form control. Primarily used for resetting the form control. | `string \| null` | — |
| `withLabel` | `with-label` | Only required for SSR. Set to `true` if you're slotting in a `label` element so the server-rendered markup includes the label before the component hydrates on the client. | `boolean` | `false` |
| `withHint` | `with-hint` | Only required for SSR. Set to `true` if you're slotting in a `hint` element so the server-rendered markup includes the hint before the component hydrates on the client. | `boolean` | `false` |
| `label` | `label` | The color picker's label. This will not be displayed, but it will be announced by assistive devices. If you need to display HTML, you can use the `label` slot instead. | `string` | `''` |
| `hint` | `hint` | The color picker's hint. If you need to display HTML, use the `hint` slot instead. | `string` | `''` |
| `format` | `format` | The format to use. If opacity is enabled, these will translate to HEXA, RGBA, HSLA, and HSVA respectively. The color picker will accept user input in any format (including CSS color names) and convert it to the desired format. | `'hex' \| 'rgb' \| 'hsl' \| 'hsv'` | `'hex'` |
| `size` | `size` | Determines the size of the color picker's trigger. | `'xs' \| 's' \| 'm' \| 'l' \| 'xl'` | `'m'` |
| `placement` | `placement` | The preferred placement of the color picker's popup. Note that the actual placement will vary as configured to keep the panel inside of the viewport. | `'top' \| 'top-start' \| 'top-end' \| 'bottom' \| 'bottom-start' \| 'bottom-end' \| 'right' \| 'right-start' \| 'right-end' \| 'left' \| 'left-start' \| 'left-end'` | `'bottom-start'` |
| `withoutFormatToggle` | `without-format-toggle` | Removes the button that lets users toggle between format. | `boolean` | `false` |
| `name` | `name` | The name of the form control, submitted as a name/value pair with form data. | `string \| null` | `null` |
| `disabled` | `disabled` | Disables the color picker. | `boolean` | `false` |
| `open` | `open` | Indicates whether or not the popup is open. You can toggle this attribute to show and hide the popup, or you can use the `show()` and `hide()` methods and this attribute will reflect the popup's open state. | `boolean` | `false` |
| `opacity` | `opacity` | Shows the opacity slider. Enabling this will cause the formatted value to be HEXA, RGBA, or HSLA. | `boolean` | `false` |
| `uppercase` | `uppercase` | By default, values are lowercase. With this attribute, values will be uppercase instead. | `boolean` | `false` |
| `swatches` | `swatches` | One or more predefined color swatches to display as presets in the color picker. Can include any format the color picker can parse, including HEX(A), RGB(A), HSL(A), HSV(A), and CSS color names. Each color must be separated by a semicolon (`;`). Alternatively, you can pass an array of color values or an array of `{ color, label }` objects to this property using JavaScript. When using objects with labels, the label will be used for the swatch's accessible name instead of the raw color value. | `string \| string[] \| WaColorPickerSwatch[]` | `''` |
| `required` | `required` | Makes the color picker a required field. | `boolean` | `false` |
| `form` | — | By default, form controls are associated with the nearest containing `<form>` element. This attribute allows you to place the form control outside of a form and associate it with the form that has this `id`. The form must be in the same document or shadow root for this to work. | `HTMLFormElement \| null` | — |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `getHexString()` | Generates a hex string from HSV values. Hue must be 0-360. All other arguments must be 0-100. | `hue: number, saturation: number, brightness: number, alpha: unknown` |
| `focus()` | Sets focus on the color picker. | `options: FocusOptions` |
| `blur()` | Removes focus from the color picker. | — |
| `getFormattedValue()` | Returns the current value as a string in the specified format. | `format: 'hex' \| 'hexa' \| 'rgb' \| 'rgba' \| 'hsl' \| 'hsla' \| 'hsv' \| 'hsva'` |
| `reportValidity()` | Checks for validity and shows the browser's validation message if the control is invalid. | — |
| `show()` | Shows the color picker panel. | — |
| `hide()` | Hides the color picker panel | — |
| `setCustomValidity()` | Sets a custom validation message. While the message is set, the form control is invalid and the message is shown when validity is reported. Pass an empty string to clear it. | `message: string` |

### Events

| Name | Description |
| --- | --- |
| `change` | Emitted when the color picker's value changes. |
| `input` | Emitted when the color picker receives input. |
| `wa-show` | — |
| `wa-after-show` | — |
| `wa-hide` | — |
| `wa-after-hide` | — |
| `blur` | Emitted when the color picker loses focus. |
| `focus` | Emitted when the color picker receives focus. |
| `wa-invalid` | Emitted when the form control has been checked for validity and its constraints aren't satisfied. |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--grid-width` | The width of the color grid. | — |
| `--grid-height` | The height of the color grid. | — |
| `--grid-handle-size` | The size of the color grid's handle. | — |
| `--slider-height` | The height of the hue and alpha sliders. | — |
| `--slider-handle-size` | The diameter of the slider's handle. | — |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `disabled` | Applied when the form control is disabled. | `:state(disabled)` |
| `required` | Applied when the form control is required. | `:state(required)` |
| `optional` | Applied when the form control is not required. | `:state(optional)` |
| `valid` | Applied when the form control passes validation. | `:state(valid)` |
| `invalid` | Applied when the form control fails validation. | `:state(invalid)` |
| `user-valid` | Applied when the form control passes validation after the user has interacted with it. | `:state(user-valid)` |
| `user-invalid` | Applied when the form control fails validation after the user has interacted with it. | `:state(user-invalid)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `color-picker` | The dropdown panel that holds the grid, sliders, and swatches. | `::part(color-picker)` |
| `trigger` | The color picker's dropdown trigger. | `::part(trigger)` |
| `trigger-container` | The container that wraps the color picker's trigger. | `::part(trigger-container)` |
| `form-control` | The form control that wraps the label, input, and hint. | `::part(form-control)` |
| `form-control-label` | The label. | `::part(form-control-label)` |
| `form-control-input` | The color picker's trigger button. | `::part(form-control-input)` |
| `hint` | The hint's wrapper. | `::part(hint)` |
| `swatches` | The container that holds the swatches. | `::part(swatches)` |
| `swatch` | Each individual swatch. | `::part(swatch)` |
| `grid` | The color grid. | `::part(grid)` |
| `grid-handle` | The color grid's handle. | `::part(grid-handle)` |
| `slider` | Hue and opacity sliders. | `::part(slider)` |
| `slider-handle` | Hue and opacity slider handles. | `::part(slider-handle)` |
| `hue-slider` | The hue slider. | `::part(hue-slider)` |
| `hue-slider-handle` | The hue slider's handle. | `::part(hue-slider-handle)` |
| `opacity-slider` | The opacity slider. | `::part(opacity-slider)` |
| `opacity-slider-handle` | The opacity slider's handle. | `::part(opacity-slider-handle)` |
| `preview` | The preview color. | `::part(preview)` |
| `input` | The text input. | `::part(input)` |
| `eyedropper-button` | The eye dropper button. | `::part(eyedropper-button)` |
| `eyedropper-button__button` | The eye dropper button's exported `button` part. | `::part(eyedropper-button__button)` |
| `eyedropper-button__start` | The eye dropper button's exported `start` part. | `::part(eyedropper-button__start)` |
| `eyedropper-button__label` | The eye dropper button's exported `label` part. | `::part(eyedropper-button__label)` |
| `eyedropper-button__end` | The eye dropper button's exported `end` part. | `::part(eyedropper-button__end)` |
| `eyedropper-button__caret` | The eye dropper button's exported `caret` part. | `::part(eyedropper-button__caret)` |
| `format-button` | The format button. | `::part(format-button)` |
| `format-button__button` | The format button's exported `button` part. | `::part(format-button__button)` |
| `format-button__start` | The format button's exported `start` part. | `::part(format-button__start)` |
| `format-button__label` | The format button's exported `label` part. | `::part(format-button__label)` |
| `format-button__end` | The format button's exported `end` part. | `::part(format-button__end)` |
| `format-button__caret` | The format button's exported `caret` part. | `::part(format-button__caret)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-button>`](button.md)
-   [`<wa-button-group>`](button-group.md)
-   [`<wa-icon>`](icon.md)
-   [`<wa-input>`](input.md)
-   [`<wa-popup>`](popup.md)
-   [`<wa-spinner>`](spinner.md)

## Examples

### Label

Use the `label` attribute to give the color picker an accessible label. For labels that contain HTML, use the `label` slot instead.

```html
<wa-color-picker label="Brand color"></wa-color-picker>
```

### Hint

Add a descriptive hint with the `hint` attribute. For hints that contain HTML, use the `hint` slot instead.

```html
<wa-color-picker label="Accent" hint="Pick something with enough contrast to read against white."></wa-color-picker>
```

### Initial Value

Use the `value` attribute to set a starting color. The value's format follows the `format` attribute, but any parsable color (including CSS color names) is accepted as input.

```html
<wa-color-picker value="#4a90e2" label="Select a color"></wa-color-picker>
```

### Format

Set the color picker's format with the `format` attribute. Valid options are `hex`, `rgb`, `hsl`, and `hsv`. The input still accepts any parsable format regardless of this setting.

To stop people from cycling through formats themselves, add the `without-format-toggle` attribute.

```html
<div class="wa-grid" style="--min-column-size: 12ch;">
  <wa-color-picker format="hex" value="#4a90e2" label="Pick a hex color"></wa-color-picker>
  <wa-color-picker format="rgb" value="rgb(80, 227, 194)" label="Pick an RGB color"></wa-color-picker>
  <wa-color-picker format="hsl" value="hsl(290, 87%, 47%)" label="Pick an HSL color"></wa-color-picker>
  <wa-color-picker format="hsv" value="hsv(55, 89%, 97%)" label="Pick an HSV color"></wa-color-picker>
</div>
```

### Opacity

Use the `opacity` attribute to add an opacity slider. With opacity enabled, the value is shown as HEXA, RGBA, HSLA, or HSVA to match the `format`.

```html
<wa-color-picker value="#f5a623ff" opacity label="Select a color"></wa-color-picker>
```

### Uppercase Values

By default, values are lowercase. Add the `uppercase` attribute to display them in uppercase instead.

```html
<wa-color-picker value="#4a90e2" uppercase label="Select a color"></wa-color-picker>
```

### Swatches

Use the `swatches` attribute to offer preset colors. Any format the picker can parse works (including [CSS color names](https://www.w3schools.com/colors/colors_names.asp)), and each value must be separated by a semicolon (`;`).

```html
<wa-color-picker
  label="Select a color"
  swatches="
    #d0021b; #f5a623; #f8e71c; #8b572a; #7ed321; #417505; #bd10e0; #9013fe;
    #4a90e2; #50e3c2; #b8e986; #000; #444; #888; #ccc; #fff;
  "
></wa-color-picker>
```

To give swatches accessible names, set the `swatches` property in JavaScript to an array of `{ color, label }` objects — each `label` becomes that swatch's accessible name instead of the raw color value. (Their appearance is identical, so this isn't a live example.)

```js
const picker = document.querySelector('wa-color-picker');
picker.swatches = [
  { color: '#d0021b', label: 'Red' },
  { color: '#f5a623', label: 'Orange' },
  { color: '#417505', label: 'Green' },
  { color: '#4a90e2', label: 'Blue' },
];
```

To offer a fully transparent option, include the `transparent` keyword as a swatch. It renders with a checkerboard pattern, and selecting it sets the value to black with zero alpha, e.g. `#00000000`.

```html
<wa-color-picker
  label="Select a color"
  opacity
  swatches="transparent; #d0021b; #f5a623; #f8e71c; #7ed321; #4a90e2; #9013fe; #000;"
></wa-color-picker>
```

Transparent swatches require the `opacity` attribute. Without it, the alpha channel is discarded and selecting the swatch yields opaque black.

### Placement

Set the `placement` attribute to control where the dropdown opens. The actual position may shift to keep the panel inside the viewport.

```html
<div class="wa-cluster wa-align-items-baseline">
  <wa-color-picker placement="top-start" label="Select a color"></wa-color-picker>
  <wa-color-picker placement="bottom-end" label="Select a color"></wa-color-picker>
  <wa-color-picker placement="right" label="Select a color"></wa-color-picker>
  <wa-color-picker placement="left" label="Select a color"></wa-color-picker>
</div>
```

### Size

Use the `size` attribute to change the color picker's trigger size.

```html
<div class="wa-cluster wa-align-items-baseline">
  <wa-color-picker size="xs" label="Extra small"></wa-color-picker>
  <wa-color-picker size="s" label="Small"></wa-color-picker>
  <wa-color-picker size="m" label="Medium"></wa-color-picker>
  <wa-color-picker size="l" label="Large"></wa-color-picker>
  <wa-color-picker size="xl" label="Extra large"></wa-color-picker>
</div>
```

### Disabled

Use the `disabled` attribute to disable a color picker.

```html
<wa-color-picker disabled label="Select a color"></wa-color-picker>
```

### Applying the Selected Color

The color picker emits an `input` event as the user picks, so you can apply the chosen color to your UI in real time. Here, changing the color themes a preview card.

```html
<div class="color-apply-demo">
  <div class="color-apply-preview">
    <wa-icon name="palette"></wa-icon>
    <div>
      <strong>Brand preview</strong>
      <p>Pick a color to theme this card in real time.</p>
    </div>
  </div>

  <wa-divider></wa-divider>

  <wa-color-picker label="Accent color" value="#6e40c9"></wa-color-picker>
</div>

<script>
  const demo = document.querySelector('.color-apply-demo');
  const picker = demo.querySelector('wa-color-picker');
  const preview = demo.querySelector('.color-apply-preview');

  picker.addEventListener('input', () => {
    preview.style.setProperty('--accent', picker.value);
  });
</script>

<style>
  .color-apply-demo .color-apply-preview {
    --accent: #6e40c9;
    display: flex;
    align-items: center;
    gap: var(--wa-space-m);
    margin-block-end: 1rem;
    padding: var(--wa-space-l);
    border-radius: var(--wa-border-radius-l);
    border-inline-start: 4px solid var(--accent);
    background-color: color-mix(in srgb, var(--accent) 12%, transparent);
  }

  .color-apply-demo .color-apply-preview wa-icon {
    color: var(--accent);
    font-size: 1.5rem;
  }

  .color-apply-demo .color-apply-preview strong {
    color: var(--accent);
  }

  .color-apply-demo .color-apply-preview p {
    margin: 0.25rem 0 0;
  }
</style>
```
