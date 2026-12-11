# Radio

`<wa-radio>`

Stable [Forms](https://webawesome.com/docs/components/?category=forms) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Radios represent a single option within a mutually exclusive set. Use them inside a radio group when users must pick exactly one choice from a small list.

This component must be used as a child of [`<wa-radio-group>`](radio-group.md). Please see the [Radio Group docs](radio-group.md) to see examples of this component in action.

```html
<wa-radio-group label="Network">
  <wa-radio value="off">Off</wa-radio>
  <wa-radio value="wifi" data-anatomy-subject="true">Wi-Fi</wa-radio>
  <wa-radio value="all">Everything</wa-radio>
</wa-radio-group>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/radio/radio.js';
```

React 18 and below use the wrapper instead:

```js
import WaRadio from '@awesome.me/webawesome/dist/react/radio/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The radio's label.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `value` | `value` | The radio's value. When selected, the radio group will receive this value. | `string` | — |
| `appearance` | `appearance` | The radio's visual appearance. | `'default' \| 'button'` | `'default'` |
| `size` | `size` | The radio's size. When used inside a radio group, the size will be determined by the radio group's size, which will override this attribute. | `'xs' \| 's' \| 'm' \| 'l' \| 'xl'` | — |
| `disabled` | `disabled` | Disables the radio. | `boolean` | `false` |
| `name` | `name` | The name of the input, submitted as a name/value pair with form data. | `string \| null` | `null` |
| `form` | — | By default, form controls are associated with the nearest containing `<form>` element. This attribute allows you to place the form control outside of a form and associate it with the form that has this `id`. The form must be in the same document or shadow root for this to work. | `HTMLFormElement \| null` | — |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `setCustomValidity()` | Sets a custom validation message. While the message is set, the form control is invalid and the message is shown when validity is reported. Pass an empty string to clear it. | `message: string` |

### Events

| Name | Description |
| --- | --- |
| `blur` | Emitted when the control loses focus. |
| `focus` | Emitted when the control gains focus. |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--checked-icon-color` | The color of the checked icon. | — |
| `--checked-icon-scale` | The size of the checked icon relative to the radio. | — |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `checked` | Applied when the control is checked. | `:state(checked)` |
| `disabled` | Applied when the control is disabled. | `:state(disabled)` |
| `required` | Applied when the form control is required. | `:state(required)` |
| `optional` | Applied when the form control is not required. | `:state(optional)` |
| `valid` | Applied when the form control passes validation. | `:state(valid)` |
| `invalid` | Applied when the form control fails validation. | `:state(invalid)` |
| `user-valid` | Applied when the form control passes validation after the user has interacted with it. | `:state(user-valid)` |
| `user-invalid` | Applied when the form control fails validation after the user has interacted with it. | `:state(user-invalid)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `control` | The circular container that wraps the radio's checked state. | `::part(control)` |
| `checked-icon` | The checked icon. | `::part(checked-icon)` |
| `label` | The container that wraps the radio's label. | `::part(label)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-icon>`](icon.md)