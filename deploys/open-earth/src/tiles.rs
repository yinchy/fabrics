// Which slippy tiles to draw for an eye position: the page's quadtree walk
// (horizon culling plus screen-space error), run once per view instead of per
// frame, since the guest has no camera of its own.

use crate::geo::{self, V3};

pub const MAX_Z: u32 = 18;
pub const BLD_Z: u32 = 14;

#[derive(Clone, Copy)]
pub struct Lod
{
   // Earth-centred eye.
   pub eye: V3,
   // Pixels per radian of view: screen height / (2 tan(fov / 2)).
   pub k: f64,
   // Refine while a tile's projected width exceeds this many pixels.
   pub threshold: f64,
   pub exag: f64,
   // Earth-centred unit vector the camera starts out looking along. Tiles off
   // to the side and behind still load, at about a third of the detail.
   pub forward: Option<V3>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pick
{
   pub z: u32,
   pub x: u32,
   pub y: u32,
   pub sse: f64,
}

// The tile at sea level for distances, and with room for mountains (r_up) for
// the horizon test. Distances from the sea-level sphere keep near tiles from
// refining to the deepest zoom just because a peak could stand on them.
struct Sphere
{
   c: V3,
   r: f64,
   r_up: f64,
   width: f64,
}

fn sphere (z: u32, x: u32, y: u32, exag: f64) -> Sphere
{
   let mut pts = Vec::with_capacity (9);

   for j in 0..=2
   {
      for i in 0..=2
      {
         let lat = geo::tile_lat (f64::from (y) + f64::from (j) / 2.0, z);
         let lon = geo::tile_lon (f64::from (x) + f64::from (i) / 2.0, z);
         pts.push (geo::llh_to_ecef (lat, lon, 0.0));
      }
   }

   let n = pts.len () as f64;
   let c = pts.iter ().fold ([0.0; 3], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]);
   let r = pts.iter ().map (|p| geo::dist (*p, c)).fold (0.0, f64::max) * 1.05 + 50.0;

   Sphere { c, r, r_up: r + 5000.0 * exag, width: geo::tile_width_m (z, y) }
}

fn visible (s: &Sphere, eye: V3) -> bool
{
   let ro = geo::B - 2000.0;
   let cl = geo::len (eye);

   !(cl > ro && geo::dot (s.c, eye) + s.r_up * cl < ro * ro)
}

fn sse (s: &Sphere, lod: &Lod) -> f64
{
   let d = geo::dist (lod.eye, s.c);
   let e = s.width / (d - s.r).max (1.0) * lod.k;

   match lod.forward
   {
      Some (f) if d > s.r =>
      {
         let to = geo::sub (s.c, lod.eye);
         let c = geo::dot (to, f) / d;
         // cos 80° .. cos 40°: full detail inside a 40° cone.
         let t = ((c - 0.17) / (0.77 - 0.17)).clamp (0.0, 1.0);
         e * (0.33 + 0.67 * t * t * (3.0 - 2.0 * t))
      }
      _ => e,
   }
}

fn walk (z: u32, x: u32, y: u32, lod: &Lod, out: &mut Vec<Pick>)
{
   let s = sphere (z, x, y, lod.exag);

   if z > 0 && !visible (&s, lod.eye)
   {
      return;
   }

   let e = sse (&s, lod);

   if z < MAX_Z && e > lod.threshold
   {
      for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)]
      {
         walk (z + 1, x * 2 + dx, y * 2 + dy, lod, out);
      }

      return;
   }

   out.push (Pick { z, x, y, sse: e });
}

// Highest screen-space error first, so the nearest tiles load first.
pub fn select (lod: &Lod) -> Vec<Pick>
{
   let mut out = Vec::new ();
   walk (0, 0, 0, lod, &mut out);
   out.sort_by (|a, b| b.sse.partial_cmp (&a.sse).unwrap_or (std::cmp::Ordering::Equal));
   out
}

// Coarsens the threshold until the set fits the tile budget.
pub fn select_within (lod: &Lod, max: usize) -> Vec<Pick>
{
   let mut l = *lod;

   loop
   {
      let picks = select (&l);

      if picks.len () <= max || l.threshold > 1e5
      {
         return picks;
      }

      l.threshold *= 1.2;
   }
}

// Building tiles (zoom 14) under the drawn tiles of zoom 14 and deeper,
// nearest first.
pub fn building_tiles (picks: &[Pick], eye: V3, max: usize) -> Vec<(u32, u32)>
{
   let mut want: Vec<(u32, u32, f64)> = Vec::new ();

   for p in picks.iter ().filter (|p| p.z >= BLD_Z)
   {
      let d = p.z - BLD_Z;
      let (bx, by) = (p.x >> d, p.y >> d);

      if want.iter ().any (|w| w.0 == bx && w.1 == by)
      {
         continue;
      }

      let c = geo::llh_to_ecef (geo::tile_lat (f64::from (by) + 0.5, BLD_Z), geo::tile_lon (f64::from (bx) + 0.5, BLD_Z), 0.0);
      want.push ((bx, by, geo::dist (c, eye)));
   }

   want.sort_by (|a, b| a.2.partial_cmp (&b.2).unwrap_or (std::cmp::Ordering::Equal));
   want.into_iter ().take (max).map (|w| (w.0, w.1)).collect ()
}

#[cfg(test)]
mod tests
{
   use super::*;
   use crate::geo::DEG;

   fn eye_over (lat: f64, lon: f64, h: f64) -> V3
   {
      geo::llh_to_ecef (lat * DEG, lon * DEG, h)
   }

   fn lod (eye: V3, threshold: f64) -> Lod
   {
      Lod { eye, k: 1000.0, threshold, exag: 1.0, forward: None }
   }

   // Looking north-east and 30° down from the eye.
   fn forward_at (lat: f64, lon: f64) -> V3
   {
      let f = geo::Frame::new (lat * DEG, lon * DEG);
      let o = f.ecef ([0.0; 3]);
      let p = f.ecef ([0.61, 0.61, -0.5]);
      let d = geo::sub (p, o);
      let l = geo::len (d);
      [d[0] / l, d[1] / l, d[2] / l]
   }

   #[test]
   fn near_tiles_are_fine_and_far_tiles_coarse ()
   {
      let eye = eye_over (51.5, -0.12, 1200.0);
      let all = select (&lod (eye, 290.0));
      let ahead = select (&Lod { forward: Some (forward_at (51.5, -0.12)), ..lod (eye, 290.0) });
      let picks = select_within (&Lod { forward: Some (forward_at (51.5, -0.12)), ..lod (eye, 290.0) }, 260);
      let zmax = picks.iter ().map (|p| p.z).max ().unwrap ();
      let zmin = picks.iter ().map (|p| p.z).min ().unwrap ();

      assert! (ahead.len () * 2 < all.len (), "{} ahead of {}", ahead.len (), all.len ());
      assert! (picks.len () <= 260);
      assert! (zmax >= 15, "finest {zmax}");
      assert! (zmin <= 9, "coarsest {zmin}");
      assert! (!building_tiles (&picks, eye, 18).is_empty ());
   }

   #[test]
   fn tiles_do_not_overlap ()
   {
      let lod = lod (eye_over (45.97, 7.66, 6000.0), 290.0);
      let picks = select (&lod);

      for a in &picks
      {
         for b in &picks
         {
            if a.z < b.z
            {
               let d = b.z - a.z;
               assert! (!(b.x >> d == a.x && b.y >> d == a.y), "{a:?} contains {b:?}");
            }
         }
      }
   }

   #[test]
   fn the_globe_from_space_is_a_handful_of_tiles ()
   {
      let picks = select (&lod (eye_over (25.0, 5.0, 2.2e7), 290.0));

      assert! (picks.len () < 80, "{} tiles", picks.len ());
      assert! (picks.iter ().all (|p| p.z <= 4));
   }

   #[test]
   fn the_budget_is_respected ()
   {
      assert! (select_within (&lod (eye_over (40.7, -74.0, 800.0), 150.0), 120).len () <= 120);
   }
}
