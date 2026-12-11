# Tab

`<wa-tab>`

Stable [Navigation](https://webawesome.com/docs/components/?category=navigation) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Tabs label and activate an individual panel inside a tab group.

This component must be used as a child of [`<wa-tab-group>`](tab-group.md). Please see the [Tab Group docs](tab-group.md) to see examples of this component in action.

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/tab/tab.js';
```

React 18 and below use the wrapper instead:

```js
import WaTab from '@awesome.me/webawesome/dist/react/tab/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The tab's label.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `panel` | `panel` | The name of the tab panel this tab is associated with. The panel must be located in the same tab group. | `string` | `''` |
| `disabled` | `disabled` | Disables the tab and prevents selection. | `boolean` | `false` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `tab` | The component's outer wrapper. | `::part(tab)` |