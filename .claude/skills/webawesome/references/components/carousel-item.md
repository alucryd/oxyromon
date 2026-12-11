# Carousel Item

`<wa-carousel-item>`

Experimental [Media](https://webawesome.com/docs/components/?category=media) [Since 2.0](https://webawesome.com/docs/resources/changelog#wa_200)

Carousel items represent individual slides within a carousel.

This component must be used as a child of [`<wa-carousel>`](carousel.md). Please see the [Carousel docs](carousel.md) to see examples of this component in action.

## API

### Importing

The autoloader and hosted projects load components on demand. To import this one from npm:

```js
import '@awesome.me/webawesome/dist/components/carousel-item/carousel-item.js';
```

React 18 and below use the wrapper instead:

```js
import WaCarouselItem from '@awesome.me/webawesome/dist/react/carousel-item/index.js';
```

For CDN and self-hosted setup, see [Installation](../installation.md).

### Slots

Valid slot names for this component. An element with any other `slot` value is not rendered.

- `(default)` — The carousel item's content..

### CSS Custom Properties

| Name | Description | Default |
| --- | --- | --- |
| `--aspect-ratio` | The slide's aspect ratio. Inherited from the carousel by default. | — |