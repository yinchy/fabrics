// The base globe the page draws under the tiles: an ellipsoid a little below
// sea level, ocean blue with white polar caps. It fills the poles Web Mercator
// does not reach and any gaps seen from space.

use crate::geo::{self, Frame};
use crate::glb::Mesh;

const OCEAN: [u8; 3] = [5, 20, 41];
const ICE: [u8; 3] = [217, 230, 242];
const DEPTH_M: f64 = 1500.0;

pub fn build (frame: &Frame) -> Vec<u8>
{
   let (rows, cols) = (64usize, 128usize);
   let mut mesh = Mesh::default ();

   for j in 0..rows
   {
      let (la0, la1) = (lat (j, rows), lat (j + 1, rows));
      let mid = (la0 + la1) * 0.5;
      let prim = mesh.prim (if mid.abs () > 77.0 * geo::DEG { ICE } else { OCEAN });

      for i in 0..cols
      {
         let (lo0, lo1) = (lon (i, cols), lon (i + 1, cols));
         let mut v = |la: f64, lo: f64| prim.vert (frame.llh (la, lo, -DEPTH_M), frame.dir (geo::up (la, lo)));
         let a = v (la0, lo0);
         let b = v (la0, lo1);
         let c = v (la1, lo1);
         let d = v (la1, lo0);
         prim.tri (a, b, c);
         prim.tri (a, c, d);
      }
   }

   mesh.pack ()
}

fn lat (j: usize, rows: usize) -> f64 { -geo::PI / 2.0 + geo::PI * j as f64 / rows as f64 }
fn lon (i: usize, cols: usize) -> f64 { -geo::PI + 2.0 * geo::PI * i as f64 / cols as f64 }
