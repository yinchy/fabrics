# html-panel

Draws a static HTML page, fetched by URL, on an RmlUi panel with a configurable size.

`html_panel.wasm` reads `Data.Page.sUrl`, fetches the page, converts the HTML to RML, and sets it
as the source of one panel node. The panel shows "Loading" while the request is in flight, and an
error card if the page can't be fetched.

## Fabric

```json
"Data": {
   "Page": {
      "sUrl": "sample.html",
      "sCss": ""
   },
   "Panel": {
      "dd3Bound": [1.6, 0.9, 0],
      "nWidth": 1280,
      "nHeight": 720,
      "bDensity": 1,
      "sScale": "fov",
      "sBillboard": "world",
      "sFilter": "mipmap",
      "dp3Position": [0, 0, 0],
      "dq4Rotation": [0, 0, 0, 1],
      "dd3Scale": [1, 1, 1]
   }
}
```

### Page

| Key | Meaning |
|---|---|
| `sUrl` | The page. Absolute (`https://...`), or relative to the fabric file. Required. |
| `sCss` | Extra RCSS appended after the page's own styles. Optional. |

### Panel

Every key is optional. These are the panel node fields from Sneeze's
[`Panel.md`](https://github.com/MetaversalCorp/Sneeze/blob/main/src/deps/ui/Panel.md), with the same
names and defaults.

| Key | Meaning | Default |
|---|---|---|
| `dd3Bound` | Panel size `[x, y, 0]`. Its x/y ratio is the panel's aspect. With `sScale: "node"` it's metres. | `[1.6, 0.9, 0]` |
| `nWidth`, `nHeight` | Raster (layout) size in CSS pixels, up to 4096. `0` follows the bound's aspect; both `0` is 512 tall. | `0`, `0` |
| `bDensity` | `1` to `4`. Multiplies the raster; CSS `dp` units gain texels. | `1` |
| `sScale` | `"fov"` keeps a constant fraction of the view; `"node"` makes the panel `dd3Bound` metres times `dd3Scale`. | `"fov"` |
| `sBillboard` | `"world"`, `"camera"`, or `"off"` (use `dq4Rotation`). | `"world"` |
| `sFilter` | `"mipmap"`, `"nearest"`, or `"linear"`. | `"mipmap"` |
| `dp3Position`, `dq4Rotation`, `dd3Scale` | The panel node's transform. | origin, identity, 1 |

Keep `nWidth : nHeight` equal to the `dd3Bound` x : y ratio, or the page stretches. The sample uses
1280 x 720 on a 1.6 x 0.9 bound. The page lays out at `nWidth` x `nHeight` CSS pixels, so that is
its "window size".

The module writes these settings into the panel node's `PANEL_PROPERTIES` bytes, which Sneeze
added on 2026-10-27, so it needs a host built from that or later.

## What the conversion does

RmlUi is not a browser. The module re-emits the page as RML:

- **Well-formed markup.** Void tags are self-closed, implied closes (`<p>`, `<li>`, `<td>`, `<tr>`,
  `<dt>`/`<dd>`) are added, and stray closing tags are dropped.
- **A default stylesheet.** RmlUi has none, so every element would be inline. A small browser-like
  sheet is prepended (headings, paragraphs, lists, tables, bold/italic, links). The page's own
  `<style>` blocks come after it and win.
- **List markers.** RmlUi draws none, so each `<li>` gets a `<span class="rml-marker">` with a bullet
  or number. Hide them with `.rml-marker { display: none; }` in `Page.sCss`.
- **Entities.** RmlUi decodes only `&lt; &gt; &amp; &quot; &nbsp;`. Named and numeric entities are
  turned into UTF-8 text.
- **Fonts.** A `font-family` the host hasn't loaded draws no text, so every `font-family` and `font`
  shorthand is pointed at Inter, the face Sneeze loads.
- **Dropped.** `<script>`, `<noscript>`, `<iframe>`, `<svg>`, `<canvas>`, `<video>`, `<audio>`, form
  controls, `<head>` content except `<style>`, `on*` handlers, and the CSS at-rules RCSS can't take
  (`@import`, `@font-face`, `@charset`, `@supports`, ...). `@media` and `@keyframes` are kept.

## Limits

- **Static only.** No JavaScript, so pages that build their content in script show little or nothing.
- **No external stylesheets.** `<link rel="stylesheet">` is dropped. Put CSS in a `<style>` block or
  in `Page.sCss`.
- **No remote images.** Sneeze's RmlUi loads `<img src>` from a local file path only.
- **Not interactive.** Links don't navigate, and the panel doesn't scroll. Content past `nHeight` is
  clipped.
- **RCSS is not CSS.** Unsupported properties are ignored, so layouts that need floats, grid, or
  `position: sticky` won't match a browser.

## Build

From this folder:

```
cargo build --release --target wasm32-unknown-unknown --target-dir target
copy target\wasm32-unknown-unknown\release\html_panel.wasm .
```

Tests for the converter and URL resolution run on the host target:

```
cargo test --lib --target x86_64-pc-windows-msvc
```

To see the RML a page turns into:

```
cargo run --example convert --target x86_64-pc-windows-msvc -- sample.html
```
