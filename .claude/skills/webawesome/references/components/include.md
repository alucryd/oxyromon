# Include

`<wa-include>`

Stable [Helpers](https://webawesome.com/docs/components/?category=helpers) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Fetches an external HTML file and embeds its contents inline on the page. Useful for reusing shared markup like headers, footers, and partials across multiple pages.

```html
<wa-include src="/assets/examples/include.html"></wa-include>
```

Included files are asynchronously requested using `window.fetch()`. Requests are cached, so the same file can be included multiple times, but only one request will be made.

The included content will be inserted into the `<wa-include>` element's default slot so it can be easily accessed and styled through the light DOM.

Included markup is inserted into the page as-is, and scripts run when `allow-scripts` is set. Including untrusted content can lead to XSS attacks.

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/include/include.js';
```

React 18 and below use the wrapper instead:

```js
import WaInclude from '@awesome.me/webawesome/dist/react/include/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Attributes & Properties

| Property | Attribute | Description | Type | Default |
| --- | --- | --- | --- | --- |
| `src` | `src` | The location of the content to include. This can be a URL to an HTML file, a same-page reference to an element's id (e.g. `#my-id`), or a URL with a fragment that targets an element's id within the fetched file (e.g. `/partials.html#my-id`). When targeting an element by id, its content is cloned. If the target is a `<template>`, its child nodes are cloned. Set `without-fragment` to include the whole file regardless of the hash. Be sure you trust the content you are including as it will be executed as code and can result in XSS attacks. | `string` | — |
| `mode` | `mode` | The fetch mode to use. | `'cors' \| 'no-cors' \| 'same-origin'` | `'cors'` |
| `allowScripts` | `allow-scripts` | Allows included scripts to be executed. Be sure you trust the content you are including as it will be executed as code and can result in XSS attacks. | `boolean` | `false` |
| `withoutFragment` | `without-fragment` | Includes the whole fetched file and ignores the hash in `src`. Has no effect on same-page `#id` references. | `boolean` | `false` |

### Events

| Name | Description |
| --- | --- |
| `wa-load` | Emitted when the included file is loaded. |
| `wa-include-error` | Emitted when the included file fails to load due to an error. |

### SSR

Learn more about [Server-Side Rendering (SSR)](https://webawesome.com/docs/ssr).

`<wa-include>` fetches its content asynchronously (like [`<wa-icon>`](icon.md)), so the rendered output isn't available during SSR.

## Examples

### Including Part of a File

To include just one section of a file instead of the whole thing, add the target element's `id` as a hash to the `src`. Only the matching element's content is included. The rest of the file is ignored.

If the file loads but no element has that `id`, the `wa-include-error` event is emitted. Since the request itself succeeded, `event.detail.status` is a success status such as 200.

```html
<wa-include src="/assets/examples/include.html#callout-fragment"></wa-include>
```

### Including a Template

The same `#id` syntax also works against the current page, which is handy for reusing markup you've defined once. It pairs especially well with a `<template>`, whose content stays hidden until it's included.

You get what's _inside_ the target, not the target element itself, either the children of a regular element, or the contents of a `<template>`. The original stays in place, so you can include it any number of times.

```html
<template id="greeting">
  <wa-callout variant="brand">
    <wa-icon slot="icon" name="hand-wave"></wa-icon>
    Hello from a template!
  </wa-callout>
</template>

<wa-include src="#greeting"></wa-include>
```

### Ignoring the Hash

To keep a hash in the `src` but include the whole file, add the `without-fragment` attribute. This is useful when the hash serves another purpose, such as your own code scrolling to that section after the file loads. The `wa-load` event is emitted even if no element has that `id`.

`without-fragment` has no effect on same-page references like `src="#my-id"`.

```html
<wa-include src="/manual.html#install" without-fragment></wa-include>

<script>
  const include = document.querySelector('wa-include');

  include.addEventListener('wa-load', event => {
    if (event.eventPhase === Event.AT_TARGET) {
      const id = decodeURIComponent(new URL(include.src, document.baseURI).hash.slice(1));

      if (id) {
        include.querySelector(`#${CSS.escape(id)}`)?.scrollIntoView();
      }
    }
  });
</script>
```

### Listening for Events

When an include file loads successfully, the `wa-load` event will be emitted. You can listen for this event to add custom loading logic to your includes.

If the request fails, the `wa-include-error` event will be emitted. In this case, `event.detail.status` will contain the resulting HTTP status code of the request, e.g. 404 (not found).

```html
<wa-include src="/assets/examples/include.html"></wa-include>

<script>
  const include = document.querySelector('wa-include');

  include.addEventListener('wa-load', event => {
    if (event.eventPhase === Event.AT_TARGET) {
      console.log('Success');
    }
  });

  include.addEventListener('wa-include-error', event => {
    if (event.eventPhase === Event.AT_TARGET) {
      console.log('Error', event.detail.status);
    }
  });
</script>
```
