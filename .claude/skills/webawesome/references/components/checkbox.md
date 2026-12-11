# Checkbox

`<wa-checkbox>`

Stable [Forms](https://webawesome.com/docs/components/?category=forms) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Checkboxes let users toggle an option on or off, or select multiple items from a list. They also support an indeterminate state for partial selections in groups.

```html
<wa-checkbox>I agree to the terms and conditions</wa-checkbox>
```

```html
<wa-checkbox checked hint="You can turn this off later in settings.">Remember me</wa-checkbox>
```

This component works with standard `<form>` elements. See [form controls](https://webawesome.com/docs/form-controls) for form submission and client-side validation.

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/checkbox/checkbox.js';
```

React 18 and below use the wrapper instead:

```js
import WaCheckbox from '@awesome.me/webawesome/dist/react/checkbox/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The checkbox's label.
- `hint` — Text that describes how to use the checkbox. Alternatively, you can use the `hint` attribute.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `value` | `value` | The value of the checkbox, submitted as a name/value pair with form data. | `string \| null` | — |
| `size` | `size` | The checkbox's size. | `'xs' \| 's' \| 'm' \| 'l' \| 'xl'` | `'m'` |
| `disabled` | `disabled` | Disables the checkbox. | `boolean` | `false` |
| `indeterminate` | `indeterminate` | Draws the checkbox in an indeterminate state. This is usually applied to checkboxes that represents a "select all/none" behavior when associated checkboxes have a mix of checked and unchecked states. | `boolean` | `false` |
| `checked` | — | Draws the checkbox in a checked state. | — | — |
| `defaultChecked` | `checked` | The default value of the form control. Primarily used for resetting the form control. | `boolean` | — |
| `required` | `required` | Makes the checkbox a required field. | `boolean` | `false` |
| `hint` | `hint` | The checkbox's hint. If you need to display HTML, use the `hint` slot instead. | `string` | `''` |
| `name` | `name` | The name of the input, submitted as a name/value pair with form data. | `string \| null` | `null` |
| `form` | — | By default, form controls are associated with the nearest containing `<form>` element. This attribute allows you to place the form control outside of a form and associate it with the form that has this `id`. The form must be in the same document or shadow root for this to work. | `HTMLFormElement \| null` | — |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `click()` | Simulates a click on the checkbox. | — |
| `focus()` | Sets focus on the checkbox. | `options: FocusOptions` |
| `blur()` | Removes focus from the checkbox. | — |
| `setCustomValidity()` | Sets a custom validation message. While the message is set, the form control is invalid and the message is shown when validity is reported. Pass an empty string to clear it. | `message: string` |

### Events

| Name | Description |
| --- | --- |
| `change` | Emitted when the checked state changes. |
| `blur` | Emitted when the checkbox loses focus. |
| `focus` | Emitted when the checkbox gains focus. |
| `input` | Emitted when the checkbox receives input. |
| `wa-invalid` | Emitted when the form control has been checked for validity and its constraints aren't satisfied. |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--checked-icon-color` | The color of the checked and indeterminate icons. | — |
| `--checked-icon-scale` | The size of the checked and indeterminate icons relative to the checkbox. | — |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `checked` | Applied when the checkbox is checked. | `:state(checked)` |
| `disabled` | Applied when the checkbox is disabled. | `:state(disabled)` |
| `indeterminate` | Applied when the checkbox is in an indeterminate state. | `:state(indeterminate)` |
| `required` | Applied when the form control is required. | `:state(required)` |
| `optional` | Applied when the form control is not required. | `:state(optional)` |
| `valid` | Applied when the form control passes validation. | `:state(valid)` |
| `invalid` | Applied when the form control fails validation. | `:state(invalid)` |
| `user-valid` | Applied when the form control passes validation after the user has interacted with it. | `:state(user-valid)` |
| `user-invalid` | Applied when the form control fails validation after the user has interacted with it. | `:state(user-invalid)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `checkbox` | The component's outer wrapper. | `::part(checkbox)` |
| `control` | The square container that wraps the checkbox's checked state. | `::part(control)` |
| `checked-icon` | The checked icon, a `<wa-icon>` element. | `::part(checked-icon)` |
| `indeterminate-icon` | The indeterminate icon, a `<wa-icon>` element. | `::part(indeterminate-icon)` |
| `label` | The container that wraps the checkbox's label. | `::part(label)` |
| `hint` | The hint's wrapper. | `::part(hint)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-icon>`](icon.md)

## Examples

### Initial Value

Use the `checked` attribute to activate the checkbox.

```html
<wa-checkbox checked>Remember me</wa-checkbox>
```

**`checked` sets the initial value, not the current state.**  
Consistent with native checkboxes, it doesn't reflect later changes. To toggle the checked state with JavaScript, use the `checked` property instead. To target checked checkboxes with CSS, use the `:state(checked)` selector.

### Hint

Add a descriptive hint with the `hint` attribute. For hints that contain HTML, use the `hint` slot instead.

```html
<wa-checkbox hint="You can turn this off later in settings.">Subscribe to the newsletter</wa-checkbox>
```

### Indeterminate

Use the `indeterminate` attribute to make the checkbox indeterminate. This is typically used for a "select all" control when its associated checkboxes have a mix of checked and unchecked states.

```html
<wa-checkbox indeterminate>Select all</wa-checkbox>
```

### Disabled

Use the `disabled` attribute to disable the checkbox.

```html
<wa-checkbox disabled>I accept marketing emails</wa-checkbox>
```

### Size

Use the `size` attribute to change a checkbox's size.

```html
<div class="wa-stack">
  <wa-checkbox size="xs">Extra Small</wa-checkbox>
  <wa-checkbox size="s">Small</wa-checkbox>
  <wa-checkbox size="m">Medium</wa-checkbox>
  <wa-checkbox size="l">Large</wa-checkbox>
  <wa-checkbox size="xl">Extra Large</wa-checkbox>
</div>
```

### Custom Validity

Use the `setCustomValidity()` method to set a custom validation message. This will prevent the form from submitting and make the browser display the error message you provide. To clear the error, call this function with an empty string.

```html
<form class="custom-validity">
  <wa-checkbox>Check me</wa-checkbox>
  <br />
  <wa-button appearance="filled" type="submit" variant="neutral" style="margin-top: 1rem;">Submit</wa-button>
</form>
<script>
  const form = document.querySelector('.custom-validity');
  const checkbox = form.querySelector('wa-checkbox');
  const errorMessage = `Don't forget to check me!`;

  // Set initial validity as soon as the element is defined
  customElements.whenDefined('wa-checkbox').then(async () => {
    await checkbox.updateComplete;
    checkbox.setCustomValidity(errorMessage);
  });

  // Update validity on change
  checkbox.addEventListener('change', () => {
    checkbox.setCustomValidity(checkbox.checked ? '' : errorMessage);
  });

  // Handle submit
  customElements.whenDefined('wa-checkbox').then(() => {
    form.addEventListener('submit', event => {
      event.preventDefault();
      alert('All fields are valid!');
    });
  });
</script>
```
