// Terrarium RGB elevation: height = (R * 256 + G + B / 256) - 32768.
// Tiles are the public AWS set, one 256 px PNG per slippy tile, no key.

use std::io::Cursor;

pub struct Grid
{
   pub z: u32,
   pub x: u32,
   pub y: u32,
   pub size: u32,
   pub elev: Vec<f32>,
}

// Sea level everywhere, for open ocean and tiles that do not exist.
pub fn flat (z: u32, x: u32, y: u32) -> Grid
{
   Grid { z, x, y, size: 1, elev: vec![0.0] }
}

pub fn decode (z: u32, x: u32, y: u32, png_bytes: &[u8]) -> Option<Grid>
{
   let mut decoder = png::Decoder::new (Cursor::new (png_bytes));
   decoder.set_transformations (png::Transformations::EXPAND | png::Transformations::STRIP_16);

   let mut reader = decoder.read_info ().ok ()?;
   let mut buf = vec![0u8; reader.output_buffer_size ()];
   let info = reader.next_frame (&mut buf).ok ()?;
   let (w, h) = (info.width, info.height);

   if w == 0 || w != h || w > 2048
   {
      return None;
   }

   let bpp = match info.color_type
   {
      png::ColorType::Rgb => 3,
      png::ColorType::Rgba => 4,
      _ => return None,
   };

   let n = (w as usize) * (h as usize);

   if buf.len () < n * bpp
   {
      return None;
   }

   let mut elev = Vec::with_capacity (n);

   for i in 0..n
   {
      let p = i * bpp;
      let h = f64::from (buf[p]) * 256.0 + f64::from (buf[p + 1]) + f64::from (buf[p + 2]) / 256.0 - 32768.0;
      // The sea floor would show through satellite water, and voids are not heights.
      elev.push (if (0.0..=9000.0).contains (&h) { h as f32 } else { 0.0 });
   }

   Some (Grid { z, x, y, size: w, elev })
}

impl Grid
{
   // Bilinear height; gx, gy are world Web Mercator fractions. Points off the
   // tile clamp to its edge.
   pub fn sample (&self, gx: f64, gy: f64) -> f64
   {
      let n = crate::geo::tiles_at (self.z);
      let s = self.size as usize;
      let m = (s - 1) as f64;
      let px = ((gx * n - f64::from (self.x)) * s as f64 - 0.5).clamp (0.0, m);
      let py = ((gy * n - f64::from (self.y)) * s as f64 - 0.5).clamp (0.0, m);
      let (x0, y0) = (px as usize, py as usize);
      let (x1, y1) = ((x0 + 1).min (s - 1), (y0 + 1).min (s - 1));
      let (fx, fy) = (px - x0 as f64, py - y0 as f64);
      let a = |x: usize, y: usize| f64::from (self.elev[y * s + x]);
      let top = a (x0, y0) * (1.0 - fx) + a (x1, y0) * fx;
      let bot = a (x0, y1) * (1.0 - fx) + a (x1, y1) * fx;

      top * (1.0 - fy) + bot * fy
   }

   pub fn covers (&self, gx: f64, gy: f64) -> bool
   {
      let n = crate::geo::tiles_at (self.z);

      (gx * n).floor () as i64 == i64::from (self.x) && (gy * n).floor () as i64 == i64::from (self.y)
   }

   pub fn bytes (&self) -> usize { self.elev.len () * 4 }
}
