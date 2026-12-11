# Known Date

`<wa-known-date>`

Stable [Forms](https://webawesome.com/docs/components/?category=forms) [Since 3.8](https://webawesome.com/docs/resources/changelog#wa_380)

Known dates let users enter dates they already know, like birthdays and expirations, in separate day, month, and year fields.

Known Date collects a date the user already knows — a birthday, a passport issue date, an expiration — through three separate fields for day, month, and year. It follows the [UK Government Design System date input pattern](https://design-system.service.gov.uk/components/date-input/): a labeled `<fieldset>` wraps three plain `<input>` elements, the user types each part themselves, and the host submits a single canonical ISO date.

```html
<wa-known-date label="When was your passport issued?"></wa-known-date>
```

**Need a calendar, ranges, or browsing?**  
Use [`<wa-date-input>`](https://webawesome.com/docs/components/date-input) instead. Known Date is intentionally simple: no popup calendar, no auto-advance between fields, and no clever parsing.

## Form Submission

The hidden form value is canonical ISO 8601 (`YYYY-MM-DD`), regardless of the locale used to render the fields:

| Entry | Form value |
| --- | --- |
| Complete, valid date | `YYYY-MM-DD` (e.g. `2007-03-27`) |
| Partial (one or two fields) | _(empty)_ — omitted from form data |
| Invalid date (e.g. 30 February) | _(empty)_ |

```html
<form id="kd-form-demo">
  <wa-known-date name="dob" label="Date of birth" required value="2007-03-27"></wa-known-date>
  <br />
  <wa-button type="submit" appearance="filled" variant="neutral">Submit</wa-button>
</form>

<pre id="kd-form-demo-output"></pre>

<style>
  #kd-form-demo-output {
    margin-block-start: 1rem;
    margin-block-end: 0;
    padding: 0.75rem;
    background: var(--wa-color-surface-lowered);
    border-radius: var(--wa-border-radius-m);
    font-size: 0.875em;
  }

  #kd-form-demo-output:empty {
    display: none;
  }
</style>

<script>
  const form = document.getElementById('kd-form-demo');
  const output = document.getElementById('kd-form-demo-output');

  form.addEventListener('submit', event => {
    event.preventDefault();
    const data = new FormData(form);
    const entries = Object.fromEntries(data.entries());
    const formatted = JSON.stringify(entries, null, 2);
    output.textContent = 'Submitted FormData:\n' + formatted;
  });
</script>
```

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/known-date/known-date.js';
```

React 18 and below use the wrapper instead:

```js
import WaKnownDate from '@awesome.me/webawesome/dist/react/known-date/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `label` — The known date's group label. Alternatively, use the `label` attribute.
- `hint` — Text that describes how to use the known date. Alternatively, use the `hint` attribute.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `name` | `name` | The name submitted with form data. | `string \| null` | `''` |
| `value` | — | The committed value as an ISO `YYYY-MM-DD` string. The setter also accepts a `Date` or `null`. Reading returns an empty string when the value is blank or any field is only partially filled. | `string` | — |
| `defaultValue` | `value` | The default value used for form reset. | `string` | — |
| `disabled` | `disabled` | Disables the known date. | `boolean` | `false` |
| `required` | `required` | Makes the known date required for form submission. | `boolean` | `false` |
| `readonly` | `readonly` | Makes the fields non-editable. | `boolean` | `false` |
| `size` | `size` | The known date's size. | `'xs' \| 's' \| 'm' \| 'l' \| 'xl'` | `'m'` |
| `appearance` | `appearance` | The known date's visual appearance. | `'filled' \| 'outlined' \| 'filled-outlined'` | `'outlined'` |
| `pill` | `pill` | Draws pill-style fields with rounded edges. | `boolean` | `false` |
| `label` | `label` | The known date's label. If you need to display HTML, use the `label` slot instead. | `string` | `''` |
| `hint` | `hint` | The known date's hint. If you need to display HTML, use the `hint` slot instead. | `string` | `''` |
| `autocomplete` | `autocomplete` | Browser autofill family. When set to `bday`, the three fields receive `bday-day`, `bday-month`, and `bday-year` respectively. The field-agnostic directives `off` and `on` are applied to all three fields. Any other value is forwarded only to the year field. | `string` | `''` |
| `min` | `min` | Earliest selectable date as `YYYY-MM-DD`. | `string` | `''` |
| `max` | `max` | Latest selectable date as `YYYY-MM-DD`. | `string` | `''` |
| `locale` | `locale` | BCP-47 locale override. When empty, the inherited `lang` attribute is used. | `string` | `''` |
| `withLabel` | `with-label` | Only required for SSR. Set to `true` if you're slotting in a `label` element. | `boolean` | `false` |
| `withHint` | `with-hint` | Only required for SSR. Set to `true` if you're slotting in a `hint` element. | `boolean` | `false` |
| `valueAsDate` | — | The committed value as a `Date`, or `null` when the value is empty/invalid. | `Date \| null` | — |
| `form` | — | By default, form controls are associated with the nearest containing `<form>` element. This attribute allows you to place the form control outside of a form and associate it with the form that has this `id`. The form must be in the same document or shadow root for this to work. | `HTMLFormElement \| null` | — |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `focus()` | Focuses the first empty field, or the first field when all are filled. | `options: FocusOptions` |
| `blur()` | Removes focus from the known date. | — |
| `setCustomValidity()` | Sets a custom validation message. While the message is set, the form control is invalid and the message is shown when validity is reported. Pass an empty string to clear it. | `message: string` |

### Events

| Name | Description |
| --- | --- |
| `input` | Emitted as the user types in any field. |
| `change` | Emitted when the committed value transitions to a new ISO date. |
| `blur` | Emitted when the control loses focus. |
| `focus` | Emitted when the control gains focus. |
| `wa-invalid` | Emitted when the form control has been checked for validity and its constraints aren't satisfied. |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `blank` | The known date has no committed value. | `:state(blank)` |
| `disabled` | The known date is disabled. | `:state(disabled)` |
| `required` | Applied when the form control is required. | `:state(required)` |
| `optional` | Applied when the form control is not required. | `:state(optional)` |
| `valid` | Applied when the form control passes validation. | `:state(valid)` |
| `invalid` | Applied when the form control fails validation. | `:state(invalid)` |
| `user-valid` | Applied when the form control passes validation after the user has interacted with it. | `:state(user-valid)` |
| `user-invalid` | Applied when the form control fails validation after the user has interacted with it. | `:state(user-invalid)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `form-control` | The form control's outer wrapper. | `::part(form-control)` |
| `form-control-label` | The wrapper inside the legend that styles the visible label text. | `::part(form-control-label)` |
| `form-control-input` | Alias on the fields row matching other form controls. | `::part(form-control-input)` |
| `hint` | The hint's wrapper. | `::part(hint)` |
| `known-date` | The component's outer wrapper. | `::part(known-date)` |
| `fieldset` | The `<fieldset>` element grouping the three fields (or a `role="group"` div). | `::part(fieldset)` |
| `legend` | The `<legend>` element (when a label is present). | `::part(legend)` |
| `fields` | The flex row holding the three field blocks. | `::part(fields)` |
| `field` | Each field block (label + input). | `::part(field)` |
| `field-day` | Added to the day field block. | `::part(field-day)` |
| `field-month` | Added to the month field block. | `::part(field-month)` |
| `field-year` | Added to the year field block. | `::part(field-year)` |
| `field-label` | The text label above each field's input. | `::part(field-label)` |
| `field-input` | The native `<input>` inside a field. | `::part(field-input)` |

## Examples

### Initial Value

Set the `value` attribute to an ISO date to pre-fill the three fields.

```html
<wa-known-date label="Date of birth" value="1990-04-15"></wa-known-date>
```

### Hint

Use the `hint` attribute (or slot) to show an example value. The hint is associated with each field via `aria-describedby`, so screen readers announce it when any field receives focus.

```html
<wa-known-date label="When was your passport issued?" hint="For example, 27 3 2007"></wa-known-date>
```

### Locale-Aware Field Order

The three fields render in the natural order for the inherited `lang` (or the explicit `locale` attribute). The labels stay the same; only the position changes.

```html
<div class="wa-stack">
  <wa-known-date label="UK order" lang="en-GB"></wa-known-date>
  <wa-known-date label="US order" lang="en-US"></wa-known-date>
  <wa-known-date label="Japanese order" lang="ja-JP"></wa-known-date>
</div>
```

### Min & Max

Constrain the accepted range with `min` and `max`. Values outside the range are reported as invalid.

```html
<wa-known-date label="Birthday" min="1900-01-01" max="2099-12-31"></wa-known-date>
```

### Required

Set `required` to make the date input required for form submission. Like other form controls, validation surfaces through the browser's native constraint validation flow: submitting a form with an empty or partially filled date input prevents submission and shows the browser's validation message. No error appears while the user is simply filling in or tabbing between the fields.

```html
<form>
  <wa-known-date label="Date of birth" required></wa-known-date>
  <br />
  <wa-button type="submit" appearance="filled" variant="neutral">Submit</wa-button>
</form>
```

### Disabled

Use the `disabled` attribute to disable a date field.

```html
<wa-known-date label="Birthday" value="2007-03-27" disabled></wa-known-date>
```

### Readonly

Use the `readonly` attribute to keep a value visible but uneditable. Unlike `disabled`, a readonly date field stays focusable and its value is still submitted with the form.

```html
<wa-known-date label="Member since" value="2007-03-27" readonly></wa-known-date>
```

### Autocomplete

Set `autocomplete="bday"` to enable browser autofill for birthdays. The host expands the family into per-field tokens (`bday-day`, `bday-month`, `bday-year`).

```html
<wa-known-date label="Date of birth" autocomplete="bday"></wa-known-date>
```

### Size

```html
<div class="wa-stack">
  <wa-known-date label="Extra small" size="xs"></wa-known-date>
  <wa-known-date label="Small" size="s"></wa-known-date>
  <wa-known-date label="Medium (default)" size="m"></wa-known-date>
  <wa-known-date label="Large" size="l"></wa-known-date>
  <wa-known-date label="Extra large" size="xl"></wa-known-date>
</div>
```

### Appearance

```html
<div class="wa-stack">
  <wa-known-date label="Outlined (default)" appearance="outlined"></wa-known-date>
  <wa-known-date label="Filled" appearance="filled"></wa-known-date>
  <wa-known-date label="Filled outlined" appearance="filled-outlined"></wa-known-date>
</div>
```

### Pill

Use the `pill` attribute to give each field rounded edges.

```html
<wa-known-date label="Pill" pill></wa-known-date>
```
