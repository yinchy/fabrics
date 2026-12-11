// Planar geometry in east/north metres (or pixels): rings to polygons, earcut,
// line ribbons.

pub type Pt = (f64, f64);

pub struct Poly
{
   pub outer: Vec<Pt>,
   pub holes: Vec<Vec<Pt>>,
}

pub fn area (ring: &[Pt]) -> f64
{
   let mut sum = 0.0;

   for i in 0..ring.len ()
   {
      let (a, b) = (ring[i], ring[(i + 1) % ring.len ()]);
      sum += a.0 * b.1 - b.0 * a.1;
   }

   sum * 0.5
}

fn tri_area (a: Pt, b: Pt, c: Pt) -> f64
{
   ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)) * 0.5
}

fn clean (ring: &[Pt]) -> Vec<Pt>
{
   let mut out: Vec<Pt> = Vec::with_capacity (ring.len ());

   for p in ring
   {
      if let Some (q) = out.last ()
      {
         if (q.0 - p.0).abs () < 1e-4 && (q.1 - p.1).abs () < 1e-4 { continue; }
      }

      out.push (*p);
   }

   while out.len () > 1
   {
      let (a, b) = (out[0], out[out.len () - 1]);
      if (a.0 - b.0).abs () < 1e-4 && (a.1 - b.1).abs () < 1e-4 { out.pop (); } else { break; }
   }

   out
}

fn inside (p: Pt, ring: &[Pt]) -> bool
{
   let mut yes = false;
   let mut j = ring.len () - 1;

   for i in 0..ring.len ()
   {
      let (a, b) = (ring[i], ring[j]);

      if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
      {
         yes = !yes;
      }

      j = i;
   }

   yes
}

// Vector tiles list each exterior ring followed by its holes. In east/north
// coordinates an exterior winds clockwise and a hole counter-clockwise; a ring
// only counts as a hole when it also lies inside the polygon before it.
// Outers come out counter-clockwise and holes clockwise.
pub fn polygons (rings: &[Vec<Pt>]) -> Vec<Poly>
{
   let mut out: Vec<Poly> = Vec::new ();

   for ring in rings
   {
      let mut r = clean (ring);

      if r.len () < 3 { continue; }

      let a = area (&r);

      if a.abs () < 1e-4 { continue; }

      if a > 0.0 && out.last ().map_or (false, |p| inside (r[0], &p.outer))
      {
         r.reverse ();
         out.last_mut ().unwrap ().holes.push (r);
      }
      else
      {
         if a < 0.0 { r.reverse (); }
         out.push (Poly { outer: r, holes: Vec::new () });
      }
   }

   out
}

// Points are the outer ring then each hole, in order; triangles index them and
// are counter-clockwise.
pub fn indexed (poly: &Poly) -> (Vec<Pt>, Vec<[usize; 3]>)
{
   let mut pts: Vec<Pt> = poly.outer.clone ();
   let mut holes: Vec<usize> = Vec::new ();

   for h in &poly.holes
   {
      holes.push (pts.len ());
      pts.extend_from_slice (h);
   }

   let flat: Vec<f64> = pts.iter ().flat_map (|p| [p.0, p.1]).collect ();
   let Ok (idx) = earcutr::earcut (&flat, &holes, 2) else { return (pts, Vec::new ()) };
   let mut tris = Vec::with_capacity (idx.len () / 3);

   for c in idx.chunks_exact (3)
   {
      let mut t = [c[0], c[1], c[2]];
      let a = tri_area (pts[t[0]], pts[t[1]], pts[t[2]]);

      if a.abs () < 1e-6 { continue; }
      if a < 0.0 { t.swap (1, 2); }

      tris.push (t);
   }

   (pts, tris)
}

// A mitred strip of constant width along a polyline, as quads [left, right,
// right', left'].
pub fn ribbon (line: &[Pt], half: f64) -> Vec<[Pt; 4]>
{
   let mut pts: Vec<Pt> = Vec::with_capacity (line.len ());

   for p in line
   {
      if let Some (q) = pts.last ()
      {
         if (q.0 - p.0).hypot (q.1 - p.1) < 0.05 { continue; }
      }

      pts.push (*p);
   }

   let n = pts.len ();

   if n < 2 { return Vec::new (); }

   let dir = |a: Pt, b: Pt| { let l = (b.0 - a.0).hypot (b.1 - a.1); ((b.0 - a.0) / l, (b.1 - a.1) / l) };
   let mut left: Vec<Pt> = Vec::with_capacity (n);
   let mut right: Vec<Pt> = Vec::with_capacity (n);

   for i in 0..n
   {
      let d0 = if i > 0 { dir (pts[i - 1], pts[i]) } else { dir (pts[0], pts[1]) };
      let d1 = if i + 1 < n { dir (pts[i], pts[i + 1]) } else { d0 };
      let (n0, n1) = ((-d0.1, d0.0), (-d1.1, d1.0));
      let (mx, my) = (n0.0 + n1.0, n0.1 + n1.1);
      let ml = mx.hypot (my);
      let u = if ml < 1e-6 { n0 } else { (mx / ml, my / ml) };
      let s = half / (u.0 * n0.0 + u.1 * n0.1).max (0.35);
      let p = pts[i];

      left.push ((p.0 + u.0 * s, p.1 + u.1 * s));
      right.push ((p.0 - u.0 * s, p.1 - u.1 * s));
   }

   (0..n - 1).map (|i| [left[i], right[i], right[i + 1], left[i + 1]]).collect ()
}

#[cfg(test)]
mod tests
{
   use super::*;

   #[test]
   fn square_with_hole_triangulates_to_its_area ()
   {
      // clockwise exterior then counter-clockwise hole, as a tile stores them
      let rings = vec![
         vec![(0.0, 0.0), (0.0, 10.0), (10.0, 10.0), (10.0, 0.0)],
         vec![(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)],
      ];
      let polys = polygons (&rings);

      assert_eq! (polys.len (), 1);
      assert_eq! (polys[0].holes.len (), 1);

      let (pts, tris) = indexed (&polys[0]);
      let total: f64 = tris.iter ().map (|t| tri_area (pts[t[0]], pts[t[1]], pts[t[2]])).sum ();
      assert! ((total - 84.0).abs () < 1e-6, "area {total}");
   }

   #[test]
   fn ribbon_has_the_requested_width ()
   {
      let quads = ribbon (&[(0.0, 0.0), (10.0, 0.0)], 1.0);

      assert_eq! (quads.len (), 1);
      assert! ((area (&quads[0]).abs () - 20.0).abs () < 1e-9);
   }
}
