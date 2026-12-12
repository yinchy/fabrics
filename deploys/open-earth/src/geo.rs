// WGS84 geodesy, Web Mercator tile maths, and the local east/north/up frame the
// scene is built in. Angles are radians unless a name says degrees.

pub const R: f64 = 6_378_137.0;
pub const B: f64 = 6_356_752.314245;
const E2: f64 = 6.694_379_990_14e-3;
pub const PI: f64 = std::f64::consts::PI;
pub const DEG: f64 = PI / 180.0;

pub type V3 = [f64; 3];

pub fn sub (a: V3, b: V3) -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
pub fn dot (a: V3, b: V3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn len (a: V3) -> f64 { dot (a, a).sqrt () }
pub fn dist (a: V3, b: V3) -> f64 { len (sub (a, b)) }

pub fn llh_to_ecef (lat: f64, lon: f64, h: f64) -> V3
{
   let (s, c) = lat.sin_cos ();
   let n = R / (1.0 - E2 * s * s).sqrt ();

   [(n + h) * c * lon.cos (), (n + h) * c * lon.sin (), (n * (1.0 - E2) + h) * s]
}

pub fn ecef_to_llh (p: V3) -> (f64, f64, f64)
{
   let q = p[0].hypot (p[1]);
   let lon = p[1].atan2 (p[0]);

   if q < 1.0
   {
      return (if p[2] >= 0.0 { PI / 2.0 } else { -PI / 2.0 }, lon, p[2].abs () - B);
   }

   let mut lat = p[2].atan2 (q * (1.0 - E2));
   let mut h = 0.0;

   for _ in 0..5
   {
      let s = lat.sin ();
      let n = R / (1.0 - E2 * s * s).sqrt ();
      h = q / lat.cos () - n;
      lat = p[2].atan2 (q * (1.0 - E2 * n / (n + h)));
   }

   (lat, lon, h)
}

// The ellipsoid normal, which is also local up.
pub fn up (lat: f64, lon: f64) -> V3
{
   [lat.cos () * lon.cos (), lat.cos () * lon.sin (), lat.sin ()]
}

pub fn tiles_at (z: u32) -> f64 { f64::from (1u32 << z) }
pub fn tile_lon (x: f64, z: u32) -> f64 { x / tiles_at (z) * 2.0 * PI - PI }
pub fn tile_lat (y: f64, z: u32) -> f64 { (PI * (1.0 - 2.0 * y / tiles_at (z))).sinh ().atan () }

// World Web Mercator fractions, 0..1: x grows east, y grows south.
pub fn merc_x (lon: f64) -> f64 { (lon + PI) / (2.0 * PI) }

pub fn merc_y (lat: f64) -> f64
{
   let lat = lat.clamp (-1.4844, 1.4844);

   (1.0 - (lat.tan () + 1.0 / lat.cos ()).ln () / PI) / 2.0
}

pub fn tile_width_m (z: u32, y: u32) -> f64
{
   2.0 * PI * R * tile_lat (f64::from (y) + 0.5, z).cos () / tiles_at (z)
}

// Great-circle angle between two places.
pub fn angle (lat_a: f64, lon_a: f64, lat_b: f64, lon_b: f64) -> f64
{
   dot (up (lat_a, lon_a), up (lat_b, lon_b)).clamp (-1.0, 1.0).acos ()
}

// East/north/up axes at a place on the ellipsoid; the origin sits at height 0.
#[derive(Clone, Copy)]
pub struct Frame
{
   pub lat: f64,
   pub lon: f64,
   o: V3,
   e: V3,
   n: V3,
   u: V3,
}

impl Frame
{
   pub fn new (lat: f64, lon: f64) -> Self
   {
      let (sl, cl) = lat.sin_cos ();
      let (so, co) = lon.sin_cos ();

      Self
      {
         lat,
         lon,
         o: llh_to_ecef (lat, lon, 0.0),
         e: [-so, co, 0.0],
         n: [-sl * co, -sl * so, cl],
         u: [cl * co, cl * so, sl],
      }
   }

   pub fn dir (&self, v: V3) -> V3 { [dot (v, self.e), dot (v, self.n), dot (v, self.u)] }
   pub fn local (&self, p: V3) -> V3 { self.dir (sub (p, self.o)) }
   pub fn llh (&self, lat: f64, lon: f64, h: f64) -> V3 { self.local (llh_to_ecef (lat, lon, h)) }

   pub fn ecef (&self, l: V3) -> V3
   {
      let mut p = self.o;

      for a in 0..3
      {
         p[a] += self.e[a] * l[0] + self.n[a] * l[1] + self.u[a] * l[2];
      }

      p
   }

   // A direction in this frame as an Earth-centred direction.
   pub fn ecef_dir (&self, l: V3) -> V3
   {
      [0, 1, 2].map (|a| self.e[a] * l[0] + self.n[a] * l[1] + self.u[a] * l[2])
   }

   // Where the Earth's centre lands in this frame.
   pub fn centre (&self) -> V3 { self.local ([0.0; 3]) }

   // The eye and the direction it looks, for a place whose focus is
   // (lat, lon, h). The primary camera offset is turned by the place heading
   // and stretched to `range`, then added in this frame. Heading is degrees
   // clockwise from north. The offset's own direction is the framing: the
   // camera sits on that ray and looks back at the focus.
   pub fn place_eye (&self, lat: f64, lon: f64, h: f64, heading_deg: f64, range: f64, camera: V3) -> (V3, V3)
   {
      let reach = len (camera).max (1e-9);
      let span = range.max (1.0) / reach;
      let (sa, ca) = ((heading_deg - 90.0) * DEG).sin_cos ();
      let f = self.llh (lat, lon, h);
      let c = [camera[0] * span, camera[1] * span, camera[2] * span];
      let eye = self.ecef ([f[0] + ca * c[0] + sa * c[1], f[1] - sa * c[0] + ca * c[1], f[2] + c[2]]);
      let d = [-camera[0] / reach, -camera[1] / reach, -camera[2] / reach];
      let fwd = self.ecef_dir ([ca * d[0] + sa * d[1], -sa * d[0] + ca * d[1], d[2]]);

      (eye, fwd)
   }

   // (x, y, z, w) rotating Earth-centred axes into this frame.
   pub fn quaternion (&self) -> [f64; 4]
   {
      let m = [self.e, self.n, self.u];
      let tr = m[0][0] + m[1][1] + m[2][2];

      if tr > 0.0
      {
         let s = (tr + 1.0).sqrt () * 2.0;
         [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, 0.25 * s]
      }
      else if m[0][0] > m[1][1] && m[0][0] > m[2][2]
      {
         let s = (1.0 + m[0][0] - m[1][1] - m[2][2]).sqrt () * 2.0;
         [0.25 * s, (m[0][1] + m[1][0]) / s, (m[0][2] + m[2][0]) / s, (m[2][1] - m[1][2]) / s]
      }
      else if m[1][1] > m[2][2]
      {
         let s = (1.0 + m[1][1] - m[0][0] - m[2][2]).sqrt () * 2.0;
         [(m[0][1] + m[1][0]) / s, 0.25 * s, (m[1][2] + m[2][1]) / s, (m[0][2] - m[2][0]) / s]
      }
      else
      {
         let s = (1.0 + m[2][2] - m[0][0] - m[1][1]).sqrt () * 2.0;
         [(m[0][2] + m[2][0]) / s, (m[1][2] + m[2][1]) / s, 0.25 * s, (m[1][0] - m[0][1]) / s]
      }
   }
}

#[cfg(test)]
mod tests
{
   use super::*;

   #[test]
   fn ecef_round_trip ()
   {
      let p = llh_to_ecef (0.9, -0.002, 812.0);
      let (lat, lon, h) = ecef_to_llh (p);

      assert! ((lat - 0.9).abs () < 1e-9 && (lon + 0.002).abs () < 1e-9 && (h - 812.0).abs () < 1e-3);
   }

   #[test]
   fn frame_puts_the_origin_at_zero_and_north_on_y ()
   {
      let f = Frame::new (51.5 * DEG, -0.12 * DEG);
      let o = f.llh (51.5 * DEG, -0.12 * DEG, 0.0);
      let n = f.llh (51.501 * DEG, -0.12 * DEG, 0.0);
      let up = f.llh (51.5 * DEG, -0.12 * DEG, 100.0);

      assert! (len (o) < 1e-6);
      assert! (n[1] > 100.0 && n[0].abs () < 1e-6);
      assert! ((up[2] - 100.0).abs () < 1e-6);
   }

   #[test]
   fn place_eye_sits_at_the_range_and_looks_at_the_focus ()
   {
      let f = Frame::new (51.5007 * DEG, -0.1246 * DEG);
      let (eye, fwd) = f.place_eye (51.5007 * DEG, -0.1246 * DEG, 0.0, 35.0, 2600.0, [-883.0, 0.0, 469.0]);
      let focus = f.ecef ([0.0; 3]);
      let to_focus = sub (focus, eye);
      let reach = len (to_focus);

      assert! ((reach - 2600.0).abs () < 1.0);
      assert! (dot (to_focus, fwd) / (reach * len (fwd)) > 0.999);
      assert! (f.local (eye)[2] > 1000.0);
   }

   #[test]
   fn quaternion_matches_the_frame ()
   {
      let f = Frame::new (0.7, 2.1);
      let q = f.quaternion ();
      let v: V3 = [0.3, -0.5, 0.8];
      // v' = q v q*
      let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
      let t = [2.0 * (y * v[2] - z * v[1]), 2.0 * (z * v[0] - x * v[2]), 2.0 * (x * v[1] - y * v[0])];
      let r = [
         v[0] + w * t[0] + (y * t[2] - z * t[1]),
         v[1] + w * t[1] + (z * t[0] - x * t[2]),
         v[2] + w * t[2] + (x * t[1] - y * t[0]),
      ];
      let want = f.dir (v);

      for a in 0..3
      {
         assert! ((r[a] - want[a]).abs () < 1e-9, "{r:?} {want:?}");
      }
   }
}
