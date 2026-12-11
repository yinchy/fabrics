// OpenStreetMap buildings from one zoom-14 OpenFreeMap tile, extruded to their
// render heights and seated on the terrain, coloured like the page: the
// building's own colour when tagged, else glassy grey for towers and sandstone
// for the rest, with roofs a shade darker.

use crate::dem::Grid;
use crate::geo::{self, Frame, V3};
use crate::glb::Mesh;
use crate::mvt::Layer;
use crate::tess;
use crate::tiles::BLD_Z;

pub struct Built
{
   pub center: V3,
   pub glb: Vec<u8>,
   pub top: f64,
}

fn colour (s: Option<&str>) -> Option<[u8; 3]>
{
   let s = s?.strip_prefix ('#')?;

   if s.len () != 6
   {
      return None;
   }

   let n = u32::from_str_radix (s, 16).ok ()?;
   // Quantised so a tile keeps few materials.
   Some ([(n >> 16) as u8, (n >> 8) as u8, n as u8].map (|v| (v & 0xe0) | 0x10))
}

fn shade (c: [u8; 3], k: f64) -> [u8; 3]
{
   c.map (|v| (f64::from (v) * k).round () as u8)
}

pub fn build (frame: &Frame, bx: u32, by: u32, layer: &Layer, dem: &Grid, exag: f64) -> Option<Built>
{
   let n = geo::tiles_at (BLD_Z);
   let ext = layer.extent;
   let (lat_c, lon_c) = (geo::tile_lat (f64::from (by) + 0.5, BLD_Z), geo::tile_lon (f64::from (bx) + 0.5, BLD_Z));
   let center = frame.llh (lat_c, lon_c, 0.0);
   let m_lon = geo::R * lat_c.cos ();

   // Tile units to planar east/north metres around the tile centre, and back.
   let to_en = |p: &(i32, i32)|
   {
      let gx = (f64::from (bx) + f64::from (p.0) / ext) / n;
      let gy = (f64::from (by) + f64::from (p.1) / ext) / n;
      let lat = (geo::PI * (1.0 - 2.0 * gy)).sinh ().atan ();
      let lon = gx * 2.0 * geo::PI - geo::PI;
      ((lon - lon_c) * m_lon, (lat - lat_c) * geo::R)
   };
   let at = |e: f64, nn: f64, h: f64| -> [f64; 3]
   {
      let p = frame.llh (lat_c + nn / geo::R, lon_c + e / m_lon, h);
      [p[0] - center[0], p[1] - center[1], p[2] - center[2]]
   };
   let ground = |e: f64, nn: f64| -> f64
   {
      let lat = lat_c + nn / geo::R;
      let lon = lon_c + e / m_lon;
      dem.sample (geo::merc_x (lon), geo::merc_y (lat)) * exag
   };

   let east = frame.dir ([-lon_c.sin (), lon_c.cos (), 0.0]);
   let north = frame.dir ([-lat_c.sin () * lon_c.cos (), -lat_c.sin () * lon_c.sin (), lat_c.cos ()]);
   let up = frame.dir (geo::up (lat_c, lon_c));
   let down = up.map (|v| -v);

   let mut mesh = Mesh::default ();
   let mut top = 0.0f64;

   for f in layer.features.iter ().filter (|f| f.kind == 3 && !f.flag ("hide_3d"))
   {
      let h = f.num ("render_height").filter (|h| *h > 0.3).unwrap_or (6.0);
      let min_h = f.num ("render_min_height").filter (|m| *m > 0.0 && *m < h).unwrap_or (0.0);
      let wall = colour (f.str ("colour")).unwrap_or (if h > 40.0 { [189, 201, 219] } else { [219, 209, 194] });
      let roof = shade (wall, 0.82);
      let rings: Vec<Vec<tess::Pt>> = f.rings.iter ().map (|r| r.iter ().map (to_en).collect ()).collect ();

      for poly in tess::polygons (&rings)
      {
         let m = poly.outer.len () as f64;
         let (se, sn) = poly.outer.iter ().fold ((0.0, 0.0), |a, p| (a.0 + p.0 / m, a.1 + p.1 / m));
         let g = ground (se, sn);
         let roof_h = g + h;
         let floor = if min_h > 0.0 { g + min_h } else { g - 4.0 };

         if roof_h <= floor + 0.5
         {
            continue;
         }

         top = top.max (roof_h);

         let walls = mesh.prim (wall);

         for ring in std::iter::once (&poly.outer).chain (poly.holes.iter ())
         {
            for i in 0..ring.len ()
            {
               let (a, b) = (ring[i], ring[(i + 1) % ring.len ()]);
               let (dx, dy) = (b.0 - a.0, b.1 - a.1);
               let l = dx.hypot (dy);

               if l < 0.05 { continue; }

               let (nx, ny) = (dy / l, -dx / l);
               let nrm = [0, 1, 2].map (|k| east[k] * nx + north[k] * ny);
               let v = walls.vert (at (a.0, a.1, floor), nrm);
               walls.vert (at (b.0, b.1, floor), nrm);
               walls.vert (at (b.0, b.1, roof_h), nrm);
               walls.vert (at (a.0, a.1, roof_h), nrm);
               walls.tri (v, v + 1, v + 2);
               walls.tri (v, v + 2, v + 3);
            }
         }

         let (pts, tris) = tess::indexed (&poly);

         if pts.is_empty ()
         {
            continue;
         }

         let roofs = mesh.prim (roof);
         let r0 = roofs.vert (at (pts[0].0, pts[0].1, roof_h), up);

         for p in pts.iter ().skip (1)
         {
            roofs.vert (at (p.0, p.1, roof_h), up);
         }

         for t in &tris
         {
            roofs.tri (r0 + t[0] as u32, r0 + t[1] as u32, r0 + t[2] as u32);
         }

         if min_h > 0.5
         {
            let under = mesh.prim (shade (wall, 0.6));
            let u0 = under.vert (at (pts[0].0, pts[0].1, floor), down);

            for p in pts.iter ().skip (1)
            {
               under.vert (at (p.0, p.1, floor), down);
            }

            for t in &tris
            {
               under.tri (u0 + t[0] as u32, u0 + t[2] as u32, u0 + t[1] as u32);
            }
         }
      }
   }

   if mesh.is_empty ()
   {
      return None;
   }

   Some (Built { center, glb: mesh.pack (), top })
}

#[cfg(test)]
mod tests
{
   use super::*;
   use crate::dem;
   use crate::mvt::{decode, layer, tests::tile, Value};

   #[test]
   fn a_footprint_becomes_walls_and_a_roof_at_its_height ()
   {
      let (bx, by) = (8186, 5448);
      let frame = Frame::new (geo::tile_lat (f64::from (by) + 0.5, BLD_Z), geo::tile_lon (f64::from (bx) + 0.5, BLD_Z));
      let bytes = tile ("building", &[(2000, 2000), (2100, 2000), (2100, 2100), (2000, 2100)], &[("render_height", Value::Num (42.0))]);
      let layers = decode (&bytes);
      let grid = dem::Grid { z: BLD_Z, x: bx, y: by, size: 1, elev: vec![15.0] };
      let built = build (&frame, bx, by, layer (&layers, "building").unwrap (), &grid, 1.0).unwrap ();

      assert! ((built.top - 57.0).abs () < 1e-6, "top {}", built.top);

      let j = crate::glb::json_of (&built.glb);
      // walls and roof
      assert_eq! (j["meshes"][0]["primitives"].as_array ().unwrap ().len (), 2);
      // glTF y is up: the roof sits at ground + height near the frame origin.
      let hi = j["accessors"][0]["max"][1].as_f64 ().unwrap ();
      assert! ((hi - 57.0).abs () < 0.5, "max y {hi}");
   }
}
