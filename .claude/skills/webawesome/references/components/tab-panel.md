# Tab Panel

`<wa-tab-panel>`

Stable [Navigation](https://webawesome.com/docs/components/?category=navigation) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Tab panels hold the content shown for a single tab inside a tab group.

This component must be used as a child of [`<wa-tab-group>`](tab-group.md). Please see the [Tab Group docs](tab-group.md) to see examples of this component in action.

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/tab-panel/tab-panel.js';
```

React 18 and below use the wrapper instead:

```js
import WaTabPanel from '@awesome.me/webawesome/dist/react/tab-panel/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The tab panel's content.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `name` | `name` | The tab panel's name. | `string` | `''` |
| `active` | `active` | When true, the tab panel will be shown. | `boolean` | `false` |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--padding` | The tab panel's padding. | — |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `tab-panel` | The component's outer wrapper. | `::part(tab-panel)` |