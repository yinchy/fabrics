# video-panel

A panel fabric that plays an HLS video stream. Everything specific to this fabric is in
`video-panel.json`: `Data.sPanel` holds the RML and CSS (title strip plus a full-width
`<img>` pointing at a `video://<stream url>` source).

## video_panel.wasm

`video_panel.wasm` is **not custom code**. It is a byte-for-byte copy of Sneeze's standard
panel module, `panel.wasm`, renamed so it isn't confused with the stock file.

- SHA-256: `d315992e9eff05d8df03f732cf470d210dd883ecf0ec4fc5bbabe6ef6879e003` (101,619 bytes)
- Copied from: `tools/assets/msf/wasm/panel.wasm` in the Sneeze repo
- Built: 2026-09-25
- Source: [`tools/wasm/panel`](https://github.com/MetaversalCorp/Sneeze/tree/main/tools/wasm/panel)
  in [MetaversalCorp/Sneeze](https://github.com/MetaversalCorp/Sneeze)
  (`cargo build --release --target wasm32-unknown-unknown`, output `panel.wasm`)

Sneeze does not commit `.wasm` files, so the binary above is a local build. The panel source
has changed since it was built (2026-10-27 panel size, density and facing; 2026-11-12 and
2026-11-13 texture filtering and sRGB), so a fresh build from Sneeze `main` will not be
identical.

## Requirements

`video://` is handled by the Sneeze engine (`src/deps/video/`), not by this fabric. The
host (for example Rubidium) must be built with that module, or the panel shows a broken image.
