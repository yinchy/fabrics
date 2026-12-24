# video-panel

A panel fabric that plays an HLS video stream. Everything specific to this fabric is in
`video-panel.json`: `Data.sPanel` holds the RML and CSS (title strip plus a full-width
`<img>` pointing at a `video://<stream url>` source).

## video_panel.wasm

`video_panel.wasm` is **not custom code**. It is a copy of Sneeze's standard panel module,
`panel.wasm`, renamed so it isn't confused with the stock file.

- SHA-256: `0ed3bb0c288e41215bcb335dee4ab419fd9b4bdbbbb85c565cb29409f1c60e45` (102,474 bytes)
- Built: 2026-12-24 from the working tree of Sneeze `tools/wasm/panel`
  (`cargo build --release --target wasm32-unknown-unknown --target-dir target`, output `panel.wasm`)
- Source: [`tools/wasm/panel`](https://github.com/MetaversalCorp/Sneeze/tree/main/tools/wasm/panel)
  in [MetaversalCorp/Sneeze](https://github.com/MetaversalCorp/Sneeze)

Sneeze does not commit `.wasm` files, so the binary above is a local build.

## Size

`Data.sScale` is `"node"`, so the panel is `Bound.xy` (1.6 x 1.0) metres times the node's
accumulated scale. A parent fabric that attaches this one sets the size with its attachment
node's `Transform.Scale` (scale 10 gives a 16 x 10 m panel). Without `sScale` the panel keeps
the default FOV size: a fixed fraction of the framed view, with `Transform.Scale` ignored,
which is huge in a large scene.

## Requirements

`video://` is handled by the Sneeze engine (`src/deps/video/`), not by this fabric. The
host (for example Rubidium) must be built with that module, or the panel shows a broken image.
