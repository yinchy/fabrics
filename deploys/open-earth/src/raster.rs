// The "Map" imagery: OpenFreeMap vector data drawn into a 512 px texture per
// terrain tile with the page's OpenStreetMap-like palette, then PNG encoded.

use crate::mvt::{self, Feature, Layer};
use crate::tess::{self, Pt};

pub const SIZE: usize = 512;

const BACKGROUND: u32 = 0xf2efe9;
const WATER: u32 = 0xa9d3e3;
const PARK: u32 = 0xcde8bb;
const BUILDING: u32 = 0xddd4cb;
const CASING: u32 = 0xc4b9ab;
const BOUNDARY: u32 = 0x9d86a8;
const NO_DATA: u32 = 0x2b3a46;

struct Canvas
{
   px: Vec<u8>,
}

impl Canvas
{
   fn new (c: u32) -> Self
   {
      let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
      Self { px: rgb.repeat (SIZE * SIZE) }
   }

   fn span (&mut self, y: usize, x0: f64, x1: f64, rgb: [u8; 3])
   {
      // Pixel centres inside [x0, x1).
      let a = (x0 - 0.5).ceil ().max (0.0) as usize;
      let b = ((x1 - 0.5).ceil ().min (SIZE as f64)).max (0.0) as usize;

      for x in a..b
      {
         let i = (y * SIZE + x) * 3;
         self.px[i..i + 3].copy_from_slice (&rgb);
      }
   }

   // Even-odd scanline fill, sampled at pixel centres.
   fn fill (&mut self, rings: &[Vec<Pt>], c: u32)
   {
      let rgb = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
      let mut edges: Vec<(Pt, Pt)> = Vec::new ();
      let (mut y_lo, mut y_hi) = (f64::MAX, f64::MIN);

      for r in rings
      {
         for i in 0..r.len ()
         {
            let (a, b) = (r[i], r[(i + 1) % r.len ()]);

            if a.1 != b.1
            {
               edges.push ((a, b));
               y_lo = y_lo.min (a.1.min (b.1));
               y_hi = y_hi.max (a.1.max (b.1));
            }
         }
      }

      if edges.is_empty () || y_hi < 0.0 || y_lo > SIZE as f64
      {
         return;
      }

      let row0 = (y_lo - 0.5).ceil ().max (0.0) as usize;
      let row1 = ((y_hi - 0.5).ceil ().min (SIZE as f64)).max (0.0) as usize;
      let mut xs: Vec<f64> = Vec::new ();

      for y in row0..row1
      {
         let yc = y as f64 + 0.5;
         xs.clear ();

         for (a, b) in &edges
         {
            if (a.1 <= yc) != (b.1 <= yc)
            {
               xs.push (a.0 + (yc - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
         }

         xs.sort_by (|p, q| p.partial_cmp (q).unwrap_or (std::cmp::Ordering::Equal));

         for pair in xs.chunks_exact (2)
         {
            self.span (y, pair[0], pair[1], rgb);
         }
      }
   }

   fn stroke (&mut self, line: &[Pt], width: f64, c: u32)
   {
      for quad in tess::ribbon (line, width * 0.5)
      {
         self.fill (&[quad.to_vec ()], c);
      }

      // Round the joins of wide lines so bends do not notch.
      if width >= 3.0
      {
         for p in line.iter ().skip (1).take (line.len ().saturating_sub (2))
         {
            self.fill (&[disk (*p, width * 0.5)], c);
         }
      }
   }

   fn png (&self) -> Vec<u8>
   {
      encode (&self.px, SIZE as u32).unwrap_or_default ()
   }
}

fn disk (c: Pt, r: f64) -> Vec<Pt>
{
   (0..12).map (|i| { let a = i as f64 * std::f64::consts::PI / 6.0; (c.0 + r * a.cos (), c.1 + r * a.sin ()) }).collect ()
}

fn encode (rgb: &[u8], size: u32) -> Option<Vec<u8>>
{
   let mut out = Vec::new ();
   {
      let mut enc = png::Encoder::new (&mut out, size, size);
      enc.set_color (png::ColorType::Rgb);
      enc.set_depth (png::BitDepth::Eight);
      enc.set_compression (png::Compression::Fast);
      let mut w = enc.write_header ().ok ()?;
      w.write_image_data (rgb).ok ()?;
   }
   Some (out)
}

// A small single-colour texture for tiles with no imagery.
pub fn solid () -> Vec<u8>
{
   let c = NO_DATA;
   encode (&[(c >> 16) as u8, (c >> 8) as u8, c as u8].repeat (64), 8).unwrap_or_default ()
}

// Vector tile (zv, x >> d, y >> d) drawn into terrain tile (z, x, y).
struct Xf
{
   k: f64,
   ox: f64,
   oy: f64,
}

fn xf (l: &Layer, z: u32, x: u32, y: u32, zv: u32) -> Xf
{
   let d = z - zv;
   let k = SIZE as f64 / l.extent * f64::from (1u32 << d);

   Xf { k, ox: f64::from (x - ((x >> d) << d)) * SIZE as f64, oy: f64::from (y - ((y >> d) << d)) * SIZE as f64 }
}

fn rings_px (f: &Feature, t: &Xf) -> Vec<Vec<Pt>>
{
   f.rings.iter ().map (|r| r.iter ().map (|p| (f64::from (p.0) * t.k - t.ox, f64::from (p.1) * t.k - t.oy)).collect ()).collect ()
}

fn in_view (rings: &[Vec<Pt>], m: f64) -> bool
{
   let (mut a, mut b, mut c, mut d) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);

   for r in rings
   {
      for p in r
      {
         a = a.min (p.0); c = c.max (p.0);
         b = b.min (p.1); d = d.max (p.1);
      }
   }

   c > -m && a < SIZE as f64 + m && d > -m && b < SIZE as f64 + m
}

fn landcover (f: &Feature) -> Option<u32>
{
   let c = |s: &str| match s
   {
      "wood" | "forest" => Some (0xcfe3c1),
      "grass" => Some (0xdfedcf),
      "farmland" => Some (0xeef0d6),
      "wetland" => Some (0xd6e8e1),
      "ice" | "glacier" => Some (0xf5f9fc),
      "sand" => Some (0xf3e9c8),
      "rock" => Some (0xe3dfd9),
      "scrub" => Some (0xd9e8c8),
      _ => None,
   };

   f.str ("subclass").and_then (c).or_else (|| f.str ("class").and_then (c))
}

fn landuse (f: &Feature) -> Option<u32>
{
   match f.str ("class")?
   {
      "residential" => Some (0xebe6e0),
      "commercial" => Some (0xf1e4e4),
      "industrial" => Some (0xebe3ee),
      "retail" => Some (0xf3e2e2),
      "railway" => Some (0xe6e1e6),
      "cemetery" => Some (0xd6e5cf),
      "hospital" => Some (0xf6e7e7),
      "school" | "university" => Some (0xf3efda),
      "stadium" | "pitch" | "playground" => Some (0xd7ecd3),
      _ => None,
   }
}

// Colour, base width in pixels at zoom 13, and drawing order.
fn road (class: &str) -> (u32, f64, usize)
{
   match class
   {
      "motorway" => (0xf2ad4b, 3.4, 8),
      "trunk" => (0xf7c77a, 3.0, 7),
      "primary" => (0xfbe09a, 2.6, 6),
      "secondary" => (0xfff4c0, 2.2, 5),
      "tertiary" => (0xffffff, 1.9, 4),
      "service" => (0xffffff, 0.8, 2),
      "track" => (0xd6c8aa, 0.7, 1),
      "path" => (0xe2a28f, 0.5, 0),
      "rail" => (0x9b9b9b, 0.8, 9),
      "transit" => (0x9b9b9b, 0.6, 9),
      _ => (0xffffff, 1.4, 3),
   }
}

fn fill_layer (g: &mut Canvas, layers: &[Layer], name: &str, z: u32, x: u32, y: u32, zv: u32, colour: impl Fn (&Feature) -> Option<u32>)
{
   let Some (l) = mvt::layer (layers, name) else { return };
   let t = xf (l, z, x, y, zv);

   for f in l.features.iter ().filter (|f| f.kind == 3)
   {
      let Some (c) = colour (f) else { continue };
      let rings = rings_px (f, &t);

      if in_view (&rings, 4.0)
      {
         g.fill (&rings, c);
      }
   }
}

pub fn map_tile (layers: &[Layer], z: u32, x: u32, y: u32, zv: u32) -> Vec<u8>
{
   let mut g = Canvas::new (BACKGROUND);
   let zf = f64::from (z);

   fill_layer (&mut g, layers, "landcover", z, x, y, zv, landcover);
   fill_layer (&mut g, layers, "landuse", z, x, y, zv, landuse);
   fill_layer (&mut g, layers, "park", z, x, y, zv, |_| Some (PARK));
   fill_layer (&mut g, layers, "water", z, x, y, zv, |_| Some (WATER));

   if let Some (l) = mvt::layer (layers, "waterway")
   {
      let t = xf (l, z, x, y, zv);

      for f in l.features.iter ().filter (|f| f.kind == 2)
      {
         let w = ((if f.str ("class") == Some ("river") { 2.4 } else { 1.0 }) * 2f64.powf (zf - 12.0)).clamp (0.6, 18.0);

         for r in rings_px (f, &t).iter ().filter (|r| in_view (std::slice::from_ref (r), 8.0))
         {
            g.stroke (r, w, WATER);
         }
      }
   }

   if z >= 14
   {
      fill_layer (&mut g, layers, "building", z, x, y, zv, |_| Some (BUILDING));
   }

   if let Some (l) = mvt::layer (layers, "transportation")
   {
      let t = xf (l, z, x, y, zv);
      let sc = 2f64.powf (zf - 13.0);
      let mut roads: Vec<(&Feature, Vec<Vec<Pt>>)> = l.features.iter ()
         .filter (|f| f.kind == 2 && !matches! (f.str ("class"), Some ("ferry" | "aerialway" | "pier")))
         .map (|f| (f, rings_px (f, &t)))
         .filter (|(_, r)| in_view (r, 20.0))
         .collect ();

      roads.sort_by_key (|(f, _)| road (f.str ("class").unwrap_or ("")).2);

      for pass in 0..2
      {
         for (f, rings) in &roads
         {
            let class = f.str ("class").unwrap_or ("");
            let (c, base, _) = road (class);
            let w = (base * sc).clamp (0.5, 34.0);
            let rail = class == "rail" || class == "transit";

            if pass == 0 && (rail || z < 12)
            {
               continue;
            }

            let (c, w) = if pass == 0 { (CASING, w + (w * 0.25).max (1.2)) } else { (c, w) };
            let c = if pass == 1 && f.str ("brunnel") == Some ("tunnel") { mix (c, BACKGROUND, 0.55) } else { c };

            for r in rings
            {
               g.stroke (r, w, c);
            }
         }
      }
   }

   if let Some (l) = mvt::layer (layers, "boundary")
   {
      let t = xf (l, z, x, y, zv);

      for f in l.features.iter ().filter (|f| f.kind == 2 && !f.flag ("maritime"))
      {
         let level = f.num ("admin_level").unwrap_or (99.0);

         if level > 4.0 { continue; }

         for r in rings_px (f, &t).iter ().filter (|r| in_view (std::slice::from_ref (r), 4.0))
         {
            g.stroke (r, if level <= 2.0 { 1.6 } else { 1.0 }, BOUNDARY);
         }
      }
   }

   g.png ()
}

fn mix (a: u32, b: u32, t: f64) -> u32
{
   let ch = |s: u32| { let (p, q) = (f64::from ((a >> s) & 255), f64::from ((b >> s) & 255)); ((p * (1.0 - t) + q * t).round () as u32) << s };

   ch (16) | ch (8) | ch (0)
}

#[cfg(test)]
mod tests
{
   use super::*;
   use crate::mvt::{decode, tests::tile, Value};

   fn pixel (png_bytes: &[u8], x: usize, y: usize) -> [u8; 3]
   {
      let mut r = png::Decoder::new (std::io::Cursor::new (png_bytes)).read_info ().unwrap ();
      let mut buf = vec![0u8; r.output_buffer_size ()];
      r.next_frame (&mut buf).unwrap ();
      let i = (y * SIZE + x) * 3;
      [buf[i], buf[i + 1], buf[i + 2]]
   }

   #[test]
   fn water_fills_inside_its_ring_only ()
   {
      // the left half of the tile, in 4096 extent units
      let bytes = tile ("water", &[(0, 0), (0, 4096), (2048, 4096), (2048, 0)], &[("class", Value::Str ("lake".into ()))]);
      let png = map_tile (&decode (&bytes), 10, 3, 3, 10);

      assert_eq! (pixel (&png, 100, 300), [0xa9, 0xd3, 0xe3]);
      assert_eq! (pixel (&png, 400, 300), [0xf2, 0xef, 0xe9]);
   }

   #[test]
   fn deeper_tiles_crop_the_vector_tile ()
   {
      // vector z10 tile, drawn into its z11 child at (1, 0): the right half
      let bytes = tile ("water", &[(0, 0), (0, 4096), (2048, 4096), (2048, 0)], &[]);
      let png = map_tile (&decode (&bytes), 11, 7, 6, 10);

      assert_eq! (pixel (&png, 256, 256), [0xf2, 0xef, 0xe9]);
   }
}
