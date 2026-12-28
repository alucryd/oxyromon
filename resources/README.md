# Artwork and screenshots

The wordmark in `logo.svg` uses hand-drawn paths. Its type changes from ink
(`#1b2235`) to ivory (`#fff9ee`) with the viewer's theme. Keep the controller
orange (`#ff8035`) with charcoal controls (`#191d2c`). Leave at least a
button's diameter around the mark when placing it next to text.

For the app, copy the wordmark without the media query to
`frontend/logo-light.svg` (ink) and `frontend/logo.svg` (ivory).
The banner embeds the ivory version so it works as a standalone GitHub image.
The controller alone lives in `frontend/icon.svg`. Copy it to
`docs/theme/favicon.svg` and regenerate the existing Tauri icons from the
repository root with the Tauri CLI.

```sh
out=$(mktemp -d)
cargo tauri icon frontend/icon.svg --output "$out"
for file in desktop/icons/*; do cp "$out/${file##*/}" "$file"; done
```

To render the social preview with ImageMagick and Inkscape, run

```sh
magick -background none resources/banner.svg -background '#101525' -gravity center -extent 1280x640 PNG24:resources/social.png
```

The repository owner can upload `social.png` under **Settings → General → Social preview**.

## Library captures

For the 0.27.0 screenshots, build with `cargo build --features server`, then
run `python docs/demo.py target/debug/oxyromon`. Open
<http://127.0.0.1:18084> in a fresh Chromium profile at 1440 × 900, 100% zoom,
device scale 1, dark theme. Use the default panel widths.

Select **Nintendo - Game Boy** and **Signal Lake (USA)**. Capture the viewport
without browser chrome as `docs/src/images/library.png`. Select **Glass Harbor
(USA)** and capture the ROMs panel (`#roms`) as `docs/src/images/missing.png`.
Wait for the library totals to load before capturing. Stop the demo with Ctrl-C.
