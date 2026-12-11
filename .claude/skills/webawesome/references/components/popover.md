# Popover

`<wa-popover>`

Stable [Helpers](https://webawesome.com/docs/components/?category=helpers) [Since 3.0](https://webawesome.com/docs/resources/changelog#wa_300)

Popovers display contextual content and interactive elements in a floating panel anchored to a trigger. Use them for rich tooltips, menus, or any content that appears on demand without navigating away.

```html
<wa-popover for="popover__overview">
  <div style="display: flex; flex-direction: column; gap: 1rem;">
    <p>This popover contains interactive content that users can engage with directly.</p>
    <wa-button appearance="filled" variant="brand" size="s">Take Action</wa-button>
  </div>
</wa-popover>

<wa-button appearance="filled" id="popover__overview">Show popover</wa-button>
```

Unlike [tooltips](tooltip.md), popovers can contain links, buttons, and form controls. They appear without an overlay and close when you click outside or press Escape. Only one popover can be open at a time.

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/popover/popover.js';
```

React 18 and below use the wrapper instead:

```js
import WaPopover from '@awesome.me/webawesome/dist/react/popover/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The popover's content. Interactive elements such as buttons and links are supported.

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `anchor` | — | A virtual anchor only positions the popover. It gets no trigger ARIA and no focus return. | `null \| Element \| VirtualElement` | `null` |
| `placement` | `placement` | The preferred placement of the popover. Note that the actual placement may vary as needed to keep the popover inside of the viewport. | `'top' \| 'top-start' \| 'top-end' \| 'right' \| 'right-start' \| 'right-end' \| 'bottom' \| 'bottom-start' \| 'bottom-end' \| 'left' \| 'left-start' \| 'left-end'` | `'top'` |
| `open` | `open` | Shows or hides the popover. | `boolean` | `false` |
| `distance` | `distance` | The distance in pixels from which to offset the popover away from its target. | `number` | `8` |
| `skidding` | `skidding` | The distance in pixels from which to offset the popover along its target. | `number` | `0` |
| `for` | `for` | The ID of the popover's anchor element. This must be an interactive/focusable element such as a button. | `string \| null` | `null` |
| `withoutArrow` | `without-arrow` | Removes the arrow from the popover. | `boolean` | `false` |

### Methods

| Name | Description | Arguments |
| --- | --- | --- |
| `show()` | Shows the popover. | — |
| `hide()` | Hides the popover. | — |

### Events

| Name | Description |
| --- | --- |
| `wa-show` | Emitted when the popover begins to show. Canceling this event will stop the popover from showing. |
| `wa-after-show` | Emitted after the popover has shown and all animations are complete. |
| `wa-hide` | Emitted when the popover begins to hide. Canceling this event will stop the popover from hiding. |
| `wa-after-hide` | Emitted after the popover has hidden and all animations are complete. |

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--arrow-size` | The size of the tiny arrow that points to the popover (set to zero to remove). | `0.375rem` |
| `--max-width` | The maximum width of the popover's body content. | `25rem` |
| `--show-duration` | The speed of the show animation. | `var(--wa-transition-fast)` |
| `--hide-duration` | The speed of the hide animation. | `var(--wa-transition-fast)` |

### Custom States

| Name | Description | CSS selector |
| --- | --- | --- |
| `open` | Applied when the popover is open. | `:state(open)` |

### CSS Parts

| Name | Description | CSS selector |
| --- | --- | --- |
| `dialog` | The native dialog element that contains the popover content. | `::part(dialog)` |
| `body` | The popover's body where its content is rendered. | `::part(body)` |
| `popup` | The internal `<wa-popup>` element that positions the popover. | `::part(popup)` |
| `popup__popup` | The popup's exported `popup` part. Use this to target the popover's popup container. | `::part(popup__popup)` |
| `popup__arrow` | The popup's exported `arrow` part. Use this to target the popover's arrow. | `::part(popup__arrow)` |

### Dependencies

This component automatically imports the following elements. Sub-dependencies, if any exist, will also be included in this list.

-   [`<wa-popup>`](popup.md)

## Examples

### Anchor

Use [`<wa-button>`](button.md) or `<button>` elements as popover anchors. Connect the popover to its anchor by setting the `for` attribute to match the anchor's `id`.

The popover sets the `aria-haspopup="dialog"` and `aria-expanded` attributes on its anchor and keeps them current, so screen readers announce that the anchor opens a popover and whether it's open.

```html
<wa-button appearance="filled" id="popover__anchor-button">Show Popover</wa-button>

<wa-popover for="popover__anchor-button"> I'm anchored to a Web Awesome button. </wa-popover>

<br /><br />

<button class="wa-filled" id="popover__anchor-native-button">Show Popover</button>

<wa-popover for="popover__anchor-native-button"> I'm anchored to a native button. </wa-popover>
```

**The anchor must exist in the DOM before the popover connects.**  
Otherwise the popover won't attach and you'll see a console warning.

### Opening & Closing

Popovers show when you click their anchor element. You can also control them programmatically by setting the `open` property to `true` or `false`.

Use `data-popover="close"` on any button inside a popover to close it automatically. Closing this way or with Escape returns focus to the anchor.

```html
<wa-popover for="popover__opening">
  <p>The button below has <code>data-popover="close"</code> so clicking it will close the popover.</p>
  <wa-button appearance="filled" data-popover="close" variant="brand">Dismiss</wa-button>
</wa-popover>

<wa-button appearance="filled" id="popover__opening">Show popover</wa-button>
```

### Placement

Use the `placement` attribute to set where the popover appears relative to its anchor. The popover will automatically reposition if there isn't enough space in the preferred location. The default placement is `top`.

```html
<div style="display: flex; gap: 1rem; flex-wrap: wrap; align-items: center;">
  <wa-button appearance="filled" id="popover__top">Top</wa-button>
  <wa-popover for="popover__top" placement="top">I'm on the top</wa-popover>

  <wa-button appearance="filled" id="popover__bottom">Bottom</wa-button>
  <wa-popover for="popover__bottom" placement="bottom">I'm on the bottom</wa-popover>

  <wa-button appearance="filled" id="popover__left">Left</wa-button>
  <wa-popover for="popover__left" placement="left">I'm on the left</wa-popover>

  <wa-button appearance="filled" id="popover__right">Right</wa-button>
  <wa-popover for="popover__right" placement="right">I'm on the right</wa-popover>
</div>
```

### Distance

Use the `distance` attribute to control how far the popover appears from its anchor.

```html
<div style="display: flex; gap: 1rem; align-items: center;">
  <wa-button appearance="filled" id="popover__distance-near">Near</wa-button>
  <wa-popover for="popover__distance-near" distance="0">I'm very close</wa-popover>

  <wa-button appearance="filled" id="popover__distance-far">Far</wa-button>
  <wa-popover for="popover__distance-far" distance="30">I'm farther away</wa-popover>
</div>
```

### Arrow Size

Use the `--arrow-size` custom property to change the size of the popover's arrow. To remove it, use the `without-arrow` attribute.

```html
<div style="display: flex; gap: 1rem; align-items: center;">
  <wa-button appearance="filled" id="popover__big-arrow">Big arrow</wa-button>
  <wa-popover for="popover__big-arrow" style="--arrow-size: 8px;">I have a big arrow</wa-popover>

  <wa-button appearance="filled" id="popover__no-arrow">No arrow</wa-button>
  <wa-popover for="popover__no-arrow" without-arrow>I don't have an arrow</wa-popover>
</div>
```

### Max Width

Use the `--max-width` custom property to control the maximum width of the popover.

```html
<wa-button appearance="filled" id="popover__max-width">Toggle me</wa-button>
<wa-popover for="popover__max-width" style="--max-width: 160px;">
  Popovers will usually grow to be much wider, but this one has a custom max width that forces text to wrap.
</wa-popover>
```

### Initial Focus

Use the [`autofocus`](https://developer.mozilla.org/en-US/docs/Web/HTML/Global_attributes/autofocus) global attribute to move focus to a specific form control when the popover opens.

```html
<wa-popover for="popover__autofocus">
  <div style="display: flex; flex-direction: column; gap: 1rem;">
    <wa-textarea autofocus placeholder="What's on your mind?" size="s" resize="none" rows="2"></wa-textarea>
    <wa-button appearance="filled" variant="brand" size="s" data-popover="close"> Submit </wa-button>
  </div>
</wa-popover>

<wa-button appearance="filled" id="popover__autofocus">
  <wa-icon name="comment" slot="start"></wa-icon>
  Feedback
</wa-button>
```
