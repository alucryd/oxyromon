# Input

`<wa-input>`

Stable [Forms](https://webawesome.com/docs/components/?category=forms) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Inputs collect single-line data from the user, such as text, numbers, email addresses, and passwords. They support labels, hints, validation, and prefix or suffix slots.

```html
<wa-input label="Name"></wa-input>
```

```html
<wa-input type="password" label="Password" hint="Must be at least 8 characters." value="correcthorse">
  <wa-icon slot="start" name="lock"></wa-icon>
</wa-input>
```

This component works with standard `<form>` elements. See [form controls](https://webawesome.com/docs/form-controls) for form submission and client-side validation.

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/input/input.js';
```

React 18 and below use the wrapper instead:

```js
import WaInput from '@awesome.me/webawesome/dist/react/input/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `label` — The input's label. Alternatively, you can use the `label` attribute.
- `start` — An element, such as `<wa-icon>`, placed at the start of the input control.
- `end` — An element, such as `<wa-icon>`, placed at the end of the input control.
- `clear-icon` — An icon to use in lieu of the default clear icon.
- `show-password-icon` — An icon to use in lieu of the default show password icon.
- `hide-password-icon` — An icon to use in lieu of the default hide password icon.
- `hint` — Text that describes how to use the input. Alternatively, you can use the `hint` attribute.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `type` | `type` | The type of input. Works the same as a native `<input>` element, but only a subset of types are supported. Defaults to `text`. | `'date' \| 'datetime-local' \| 'email' \| 'number' \| 'password' \| 'search' \| 'tel' \| 'text' \| 'time' \| 'url'` | `'text'` |
| `value` | — | The current value of the input, submitted as a name/value pair with form data. | — | — |
| `defaultValue` | `value` | The default value of the form control. Primarily used for resetting the form control. | `string \| null` | — |
| `size` | `size` | The input's size. | `'xs' \| 's' \| 'm' \| 'l' \| 'xl'` | `'m'` |
| `appearance` | `appearance` | The input's visual appearance. | `'filled' \| 'outlined' \| 'filled-outlined'` | `'outlined'` |
| `pill` | `pill` | Draws a pill-style input with rounded edges. | `boolean` | `false` |
| `label` | `label` | The input's label. If you need to display HTML, use the `label` slot instead. | `string` | `''` |
| `hint` | `hint` | The input's hint. If you need to display HTML, use the `hint` slot instead. | `string` | `''` |
| `withClear` | `with-clear` | Adds a clear button when the input is not empty. | `boolean` | `false` |
| `placeholder` | `placeholder` | Placeholder text to show as a hint when the input is empty. | `string` | `''` |
| `readonly` | `readonly` | Makes the input readonly. | `boolean` | `false` |
| `passwordToggle` | `password-toggle` | Adds a button to toggle the password's visibility. Only applies to password types. | `boolean` | `false` |
| `passwordVisible` | `password-visible` | Determines whether or not the password is currently visible. Only applies to password input types. | `boolean` | `false` |
| `withoutSpinButtons` | `without-spin-buttons` | Hides the browser's built-in increment/decrement spin buttons for number inputs. | `boolean` | `false` |
| `required` | `required` | Makes the input a required field. | `boolean` | `false` |
| `pattern` | `pattern` | A regular expression pattern to validate input against. | `string` | — |
| `minlength` | `minlength` | The minimum length of input that will be considered valid. | `number` | — |
| `maxlength` | `maxlength` | The maximum length of input that will be considered valid. | `number` | — |
| `min` | `min` | The input's minimum value. Only applies to date and number input types. | `number \| string` | — |
| `max` | `max` | The input's maximum value. Only applies to date and number input types. | `number \| string` | — |
| `step` | `step` | Specifies the granularity that the value must adhere to, or the special value `any` which means no stepping is implied, allowing any numeric value. Only applies to date and number input types. | `number \| 'any'` | — |
| `autocapitalize` | `autocapitalize` | Controls whether and how text input is automatically capitalized as it is entered by the user. | `'off' \| 'none' \| 'on' \| 'sentences' \| 'words' \| 'characters'` | — |
| `autocorrect` | `autocorrect` | Indicates whether the browser's autocorrect feature is on or off. When set as an attribute, use `"off"` or `"on"`. When set as a property, use `true` or `false`. | `boolean` | — |
| `autocomplete` | `autocomplete` | Specifies what permission the browser has to provide assistance in filling out form field values. Refer to [this page on MDN](https://developer.mozilla.org/en-US/docs/Web/HTML/Attributes/autocomplete) for available values. | `string` | — |
| `autofocus` | `autofocus` | Indicates that the input should receive focus on page load. | `boolean` | — |
| `enterkeyhint` | `enterkeyhint` | Used to customize the label or icon of the Enter key on virtual keyboards. | `'enter' \| 'done' \| 'go' \| 'next' \| 'previous' \| 'search' \| 'send'` | — |
| `spellcheck` | `spellcheck` | Enables spell checking on the input. | `boolean` | `true` |
| `inputmode` | `inputmode` | Tells the browser what type of data will be entered by the user, allowing it to display the appropriate virtual keyboard on supportive devices. | `'none' \| 'text' \| 'decimal' \| 'numeric' \| 'tel' \| 'search' \| 'email' \| 'url'` | — |
| `withLabel` | `with-label` | Only required for SSR. Set to `true` if you're slotting in a `label` element so the server-rendered markup includes the label before the component hydrates on the client. | `boolean` | `false` |
| `withHint` | `with-hint` | Only required for SSR. Set to `true` if you're slotting in a `hint` element so the server-rendered markup includes the hint before the component hydrates on the client. | `boolean` | `false` |
| `name` | `name` | The name of the input, submitted as a name/value pair with form data. | `string \| null` | `null` |
| `disabled` | `disabled` | Disables the form control. | `boolean` | `false` |
| `form` | — | By default, form controls are associated with the nearest containing `<form>` element. This attribute allows you to place the form control outside of a form and associate it with the form that has this `id`. The form must be in the same document or shadow root for this to work. | `HTMLFormElement \| null` | — |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `focus()` | Sets focus on the input. | `options: FocusOptions` |
| `blur()` | Removes focus from the input. | — |
| `select()` | Selects all the text in the input. | — |
| `setSelectionRange()` | Sets the start and end positions of the text selection (0-based). | `selectionStart: number, selectionEnd: number, selectionDirection: 'forward' \| 'backward' \| 'none'` |
| `setRangeText()` | Replaces a range of text with a new string. | `replacement: string, start: number, end: number, selectMode: 'select' \| 'start' \| 'end' \| 'preserve'` |
| `showPicker()` | Displays the browser picker for an input element (only works if the browser supports it for the input type). | — |
| `stepUp()` | Increments the value of a numeric input type by the value of the step attribute. | — |
| `stepDown()` | Decrements the value of a numeric input type by the value of the step attribute. | — |
| `setCustomValidity()` | Sets a custom validation message. While the message is set, the form control is invalid and the message is shown when validity is reported. Pass an empty string to clear it. | `message: string` |

### Events

| Name | Description |
| --- | --- |
| `input` | Emitted when the control receives input. |
| `change` | Emitted when an alteration to the control's value is committed by the user. |
| `blur` | Emitted when the control loses focus. |
| `focus` | Emitted when the control gains focus. |
| `wa-clear` | Emitted when the clear button is activated. |
| `wa-invalid` | Emitted when the form control has been checked for validity and its constraints aren't satisfied. |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `blank` | The input is empty. | `:state(blank)` |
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
| `form-control-label` | The label. | `::part(form-control-label)` |
| `hint` | The hint's wrapper. | `::part(hint)` |
| `input-wrapper` | The component's outer wrapper. | `::part(input-wrapper)` |
| `input` | The internal `<input>` control. | `::part(input)` |
| `start` | The container that wraps the `start` slot. | `::part(start)` |
| `clear-button` | The clear button. | `::part(clear-button)` |
| `password-toggle-button` | The password toggle button. | `::part(password-toggle-button)` |
| `end` | The container that wraps the `end` slot. | `::part(end)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-icon>`](icon.md)

## Examples

### Label

Use the `label` attribute to give the input an accessible label. For labels that contain HTML, use the `label` slot instead.

```html
<wa-input label="What is your name?"></wa-input>
```

### Hint

Add descriptive hint to an input with the `hint` attribute. For hints that contain HTML, use the `hint` slot instead.

```html
<wa-input label="Nickname" hint="What would you like people to call you?"></wa-input>
```

### Placeholder

Use the `placeholder` attribute to add a placeholder.

```html
<wa-input label="Search" placeholder="Search the docs"></wa-input>
```

### Clearable

Add the `with-clear` attribute to add a clear button when the input has content.

```html
<wa-input placeholder="Clearable" with-clear></wa-input>
```

### Toggle Password

Add the `password-toggle` attribute to add a toggle button that will show the password when activated.

```html
<wa-input type="password" placeholder="Password Toggle" password-toggle></wa-input>
```

### Appearance

Use the `appearance` attribute to change the input's visual appearance.

```html
<div class="wa-stack">
  <wa-input appearance="outlined" placeholder="outlined"></wa-input>
  <wa-input appearance="filled" placeholder="filled"></wa-input>
  <wa-input appearance="filled-outlined" placeholder="filled-outlined"></wa-input>
</div>
```

### Disabled

Use the `disabled` attribute to disable an input.

```html
<wa-input placeholder="Disabled" disabled></wa-input>
```

### Readonly

Use the `readonly` attribute to keep a value visible but uneditable. Unlike `disabled`, a readonly input stays focusable and its value is still submitted with the form.

```html
<wa-input label="Account ID" value="WA-2049" readonly></wa-input>
```

### Size

Use the `size` attribute to change an input's size.

```html
<div class="wa-stack">
  <wa-input size="xs" placeholder="Extra small"></wa-input>
  <wa-input size="s" placeholder="Small"></wa-input>
  <wa-input size="m" placeholder="Medium"></wa-input>
  <wa-input size="l" placeholder="Large"></wa-input>
  <wa-input size="xl" placeholder="Extra large"></wa-input>
</div>
```

### Pill

Use the `pill` attribute to give inputs rounded edges.

```html
<wa-input placeholder="Search" pill></wa-input>
```

### Input Types

The `type` attribute controls the type of input the browser renders.

```html
<div class="wa-stack">
  <wa-input type="email" placeholder="Email"></wa-input>
  <wa-input type="number" placeholder="Number"></wa-input>
  <wa-input type="date" placeholder="Date"></wa-input>
</div>
```

### Start & End Decorations

Use the `start` and `end` slots to add presentational elements like [`<wa-icon>`](icon.md) within the input.

```html
<div class="wa-stack">
  <wa-input label="Search" placeholder="Search the docs">
    <wa-icon name="magnifying-glass" slot="start"></wa-icon>
  </wa-input>
  <wa-input label="Website" placeholder="example.com">
    <wa-icon name="globe" slot="start"></wa-icon>
    <wa-icon name="circle-info" slot="end"></wa-icon>
  </wa-input>
</div>
```

### Customizing Label Position

Use [CSS parts](#css-parts) to customize the way form controls are drawn. This example uses CSS grid to position the label to the left of the control, but the possible orientations are nearly endless. The same technique works for inputs, textareas, radio groups, and similar form controls. The label part is a flex container, so align it with `justify-content` rather than `text-align`.

**Labels sit at the end of their column so every one is the same distance from its field.** Start-aligned labels leave a different-sized gap on each row, which makes it harder to see which label belongs to which field.

```html
<div class="label-on-left">
  <wa-input label="Name" hint="Enter your name"></wa-input>
  <wa-input label="Email address" type="email" hint="Enter your email"></wa-input>
  <wa-textarea label="Bio" hint="Tell us something about yourself"></wa-textarea>
</div>

<style>
  .label-on-left {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--wa-space-l);
    align-items: center;

    wa-input,
    wa-textarea {
      grid-column: 1 / -1;
      grid-row-end: span 2;
      display: grid;
      grid-template-columns: subgrid;
      gap: 0 var(--wa-space-l);
      align-items: center;
    }

    wa-textarea {
      align-items: start;

      &::part(form-control-label) {
        padding-block-start: var(--wa-form-control-padding-block);
      }
    }

    ::part(form-control-label) {
      justify-content: end;
    }

    ::part(hint) {
      grid-column: 2;
    }
  }
</style>
```
