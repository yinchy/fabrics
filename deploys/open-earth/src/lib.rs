// Everything is driven from the wasm guest; native builds only run the tests.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod buildings;
mod dem;
mod geo;
mod glb;
mod globe;
mod mvt;
mod panel;
mod query;
mod raster;
mod settings;
mod tess;
mod terrain;
mod tiles;

#[cfg(target_arch = "wasm32")]
mod guest;
