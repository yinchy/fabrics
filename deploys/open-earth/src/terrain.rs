// One terrain tile: a Web Mercator grid lifted onto the WGS84 ellipsoid by the
// elevation tile, with skirts that hide cracks against coarser neighbours, and
// the imagery tile (or an ancestor of it) as the texture.

use crate::dem::Grid;
use crate::geo::{self, Frame, V3};
use crate::glb;

pub struct Built
{
   // Tile centre at sea level, in the frame; vertices are relative to it.
   pub center: V3,
   pub glb: Vec<u8>,
   pub width: f64,
   pub top: f64,
}

pub fn build (frame: &Frame, z: u32, x: u32, y: u32, dem: &Grid, exag: f64, img: (u32, u32, u32), image: &[u8], b_lit: bool) -> Built
{
   let n_grid: usize = if z < 3 { 48 } else if z < 8 { 32 } else { 24 };
   let w = n_grid + 1;
   let n = geo::tiles_at (z);
   let (zi, xi, yi) = img;
   let ni = geo::tiles_at (zi);
   let step = 1.0 / n_grid as f64;

   let center = frame.llh (geo::tile_lat (f64::from (y) + 0.5, z), geo::tile_lon (f64::from (x) + 0.5, z), 0.0);
   let width = geo::tile_width_m (z, y);
   let lats: Vec<f64> = (0..w).map (|j| geo::tile_lat (f64::from (y) + j as f64 * step, z)).collect ();
   let lons: Vec<f64> = (0..w).map (|i| geo::tile_lon (f64::from (x) + i as f64 * step, z)).collect ();

   let edge = 4 * w;
   let mut pos: Vec<[f32; 3]> = Vec::with_capacity (w * w + edge);
   let mut nrm: Vec<[f32; 3]> = Vec::with_capacity (w * w + edge);
   let mut uv: Vec<[f32; 2]> = Vec::with_capacity (w * w + edge);
   let mut hs: Vec<f64> = Vec::with_capacity (w * w);
   let mut top = 0.0f64;

   let push = |pos: &mut Vec<[f32; 3]>, nrm: &mut Vec<[f32; 3]>, lat: f64, lon: f64, h: f64|
   {
      let p = frame.llh (lat, lon, h);
      let u = frame.dir (geo::up (lat, lon));
      pos.push ([(p[0] - center[0]) as f32, (p[1] - center[1]) as f32, (p[2] - center[2]) as f32]);
      nrm.push ([u[0] as f32, u[1] as f32, u[2] as f32]);
   };

   for j in 0..w
   {
      let gy = (f64::from (y) + j as f64 * step) / n;

      for i in 0..w
      {
         let gx = (f64::from (x) + i as f64 * step) / n;
         let h = dem.sample (gx, gy) * exag;
         top = top.max (h);
         hs.push (h);
         push (&mut pos, &mut nrm, lats[j], lons[i], h);
         uv.push ([(gx * ni - f64::from (xi)) as f32, (gy * ni - f64::from (yi)) as f32]);
      }
   }

   let mut idx: Vec<u32> = Vec::with_capacity (n_grid * n_grid * 6 + 4 * n_grid * 6);

   for j in 0..n_grid
   {
      for i in 0..n_grid
      {
         let a = (j * w + i) as u32;
         let (b, c) = (a + 1, a + w as u32);
         idx.extend_from_slice (&[a, c, b, b, c, c + 1]);
      }
   }

   let skirt = width * step * 1.2 + 8.0;
   let edges: [Vec<usize>; 4] = [
      (0..w).collect (),
      (0..w).map (|i| n_grid * w + i).collect (),
      (0..w).map (|i| i * w).collect (),
      (0..w).map (|i| i * w + n_grid).collect (),
   ];

   for e in &edges
   {
      let base = pos.len () as u32;

      for &k in e
      {
         let (j, i) = (k / w, k % w);
         push (&mut pos, &mut nrm, lats[j], lons[i], hs[k] - skirt);
         uv.push (uv[k]);
      }

      for i in 0..n_grid
      {
         let (a, b) = (e[i] as u32, e[i + 1] as u32);
         let s = base + i as u32;
         idx.extend_from_slice (&[a, s, b, b, s, s + 1]);
      }
   }

   Built { center, glb: glb::textured (&pos, &nrm, &uv, &idx, image, b_lit), width, top }
}

#[cfg(test)]
mod tests
{
   use super::*;
   use crate::dem;

   #[test]
   fn a_tile_has_grid_skirts_and_texture_coordinates_in_range ()
   {
      let frame = Frame::new (0.9, 0.0);
      let grid = dem::Grid { z: 10, x: 512, y: 340, size: 2, elev: vec![10.0, 20.0, 30.0, 40.0] };
      let jpeg = [0xFF, 0xD8, 0xFF, 0xE0];
      let built = build (&frame, 12, 2049, 1361, &grid, 1.0, (11, 1024, 680), &jpeg, false);
      let j = glb::json_of (&built.glb);
      let count = j["accessors"][0]["count"].as_u64 ().unwrap ();

      assert_eq! (count, 25 * 25 + 4 * 25);
      assert! (built.top >= 10.0 && built.top <= 40.0);
      assert! (built.width > 3000.0 && built.width < 7000.0);

      let lo = j["accessors"][0]["min"].as_array ().unwrap ().iter ().map (|v| v.as_f64 ().unwrap ()).collect::<Vec<_>> ();
      let hi = j["accessors"][0]["max"].as_array ().unwrap ().iter ().map (|v| v.as_f64 ().unwrap ()).collect::<Vec<_>> ();
      // glTF x is east: the tile spans about its width around its centre.
      assert! ((hi[0] - lo[0] - built.width).abs () < built.width * 0.05);
   }
}
