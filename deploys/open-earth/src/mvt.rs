// A Mapbox vector tile, just enough of the protobuf to read the OpenFreeMap
// (OpenMapTiles) layers the map style and the 3D buildings use. Geometry stays
// in the tile's own 0..extent coordinates, y down.

pub struct Feature
{
   // 1 point, 2 line, 3 polygon.
   pub kind: u32,
   pub props: Vec<(String, Value)>,
   pub rings: Vec<Vec<(i32, i32)>>,
}

pub struct Layer
{
   pub name: String,
   pub extent: f64,
   pub features: Vec<Feature>,
}

#[derive(Clone)]
pub enum Value
{
   Str (String),
   Num (f64),
   Bool (bool),
}

const KEEP: [&str; 8] = ["building", "water", "waterway", "landcover", "landuse", "park", "transportation", "boundary"];

impl Feature
{
   fn get (&self, key: &str) -> Option<&Value>
   {
      self.props.iter ().find (|(k, _)| k == key).map (|(_, v)| v)
   }

   pub fn str (&self, key: &str) -> Option<&str>
   {
      match self.get (key) { Some (Value::Str (s)) => Some (s.as_str ()), _ => None }
   }

   pub fn num (&self, key: &str) -> Option<f64>
   {
      match self.get (key) { Some (Value::Num (n)) => Some (*n), _ => None }
   }

   pub fn flag (&self, key: &str) -> bool
   {
      match self.get (key) { Some (Value::Bool (b)) => *b, Some (Value::Num (n)) => *n != 0.0, _ => false }
   }
}

pub fn layer<'a> (layers: &'a [Layer], name: &str) -> Option<&'a Layer>
{
   layers.iter ().find (|l| l.name == name)
}

struct Cursor<'a>
{
   b: &'a [u8],
   i: usize,
}

impl<'a> Cursor<'a>
{
   fn new (b: &'a [u8]) -> Self { Self { b, i: 0 } }
   fn more (&self) -> bool { self.i < self.b.len () }

   fn varint (&mut self) -> Option<u64>
   {
      let mut n = 0u64;
      let mut s = 0;

      while self.i < self.b.len () && s <= 63
      {
         let c = self.b[self.i];
         self.i += 1;
         n |= u64::from (c & 0x7f) << s;

         if c < 128
         {
            return Some (n);
         }

         s += 7;
      }

      None
   }

   fn take (&mut self, n: usize) -> Option<&'a [u8]>
   {
      if self.i + n > self.b.len ()
      {
         return None;
      }

      let s = &self.b[self.i..self.i + n];
      self.i += n;
      Some (s)
   }

   fn bytes (&mut self) -> Option<&'a [u8]>
   {
      let n = self.varint ()? as usize;
      self.take (n)
   }

   fn skip (&mut self, wire: u32) -> Option<()>
   {
      match wire
      {
         0 => { self.varint ()?; }
         1 => { self.take (8)?; }
         2 => { self.bytes ()?; }
         5 => { self.take (4)?; }
         _ => return None,
      }

      Some (())
   }
}

fn zigzag (n: u32) -> i32
{
   ((n >> 1) as i32) ^ -((n & 1) as i32)
}

fn packed (bytes: &[u8]) -> Vec<u32>
{
   let mut c = Cursor::new (bytes);
   let mut out = Vec::new ();

   while let Some (n) = c.varint ()
   {
      out.push (n as u32);
   }

   out
}

fn parse_value (bytes: &[u8]) -> Value
{
   let mut c = Cursor::new (bytes);
   let mut value = Value::Num (0.0);

   while c.more ()
   {
      let Some (key) = c.varint () else { break };
      let wire = (key & 7) as u32;

      value = match (key >> 3, wire)
      {
         (1, 2) => match c.bytes () { Some (s) => Value::Str (String::from_utf8_lossy (s).into_owned ()), None => break },
         (2, 5) => match c.take (4) { Some (b) => Value::Num (f64::from (f32::from_le_bytes ([b[0], b[1], b[2], b[3]]))), None => break },
         (3, 1) => match c.take (8) { Some (b) => Value::Num (f64::from_le_bytes (b.try_into ().unwrap ())), None => break },
         (4, 0) | (5, 0) => match c.varint () { Some (n) => Value::Num (n as f64), None => break },
         (6, 0) => match c.varint () { Some (n) => Value::Num (f64::from (zigzag (n as u32))), None => break },
         (7, 0) => match c.varint () { Some (n) => Value::Bool (n != 0), None => break },
         _ => { if c.skip (wire).is_none () { break; } continue; }
      };
   }

   value
}

fn decode_rings (words: &[u32]) -> Vec<Vec<(i32, i32)>>
{
   let mut rings = Vec::new ();
   let mut ring: Vec<(i32, i32)> = Vec::new ();
   let (mut x, mut y) = (0i32, 0i32);
   let mut i = 0;

   while i < words.len ()
   {
      let cmd = words[i] & 7;
      let count = (words[i] >> 3) as usize;
      i += 1;

      if cmd == 1 || cmd == 2
      {
         for _ in 0..count
         {
            if i + 1 >= words.len ()
            {
               return rings;
            }

            x = x.wrapping_add (zigzag (words[i]));
            y = y.wrapping_add (zigzag (words[i + 1]));
            i += 2;

            if cmd == 1 && !ring.is_empty ()
            {
               if ring.len () >= 2 { rings.push (std::mem::take (&mut ring)); } else { ring.clear (); }
            }

            ring.push ((x, y));
         }
      }
      else if cmd == 7
      {
         if ring.len () >= 3 { rings.push (std::mem::take (&mut ring)); } else { ring.clear (); }
      }
      else
      {
         break;
      }
   }

   if !ring.is_empty ()
   {
      rings.push (ring);
   }

   rings
}

fn inflate (bytes: &[u8]) -> std::borrow::Cow<'_, [u8]>
{
   if bytes.starts_with (&[0x1f, 0x8b])
   {
      let mut out = Vec::new ();

      if std::io::Read::read_to_end (&mut flate2::read::GzDecoder::new (bytes), &mut out).is_ok ()
      {
         return std::borrow::Cow::Owned (out);
      }
   }

   std::borrow::Cow::Borrowed (bytes)
}

pub fn decode (bytes: &[u8]) -> Vec<Layer>
{
   let bytes = inflate (bytes);
   let mut tile = Cursor::new (&bytes);
   let mut layers = Vec::new ();

   while tile.more ()
   {
      let Some (key) = tile.varint () else { break };

      if key >> 3 == 3 && key & 7 == 2
      {
         let Some (b) = tile.bytes () else { break };

         if let Some (l) = decode_layer (b)
         {
            layers.push (l);
         }
      }
      else if tile.skip ((key & 7) as u32).is_none ()
      {
         break;
      }
   }

   layers
}

fn decode_layer (b: &[u8]) -> Option<Layer>
{
   let mut c = Cursor::new (b);
   let mut name = String::new ();
   let mut extent = 4096.0;
   let mut keys: Vec<String> = Vec::new ();
   let mut values: Vec<Value> = Vec::new ();
   let mut raw: Vec<&[u8]> = Vec::new ();

   while c.more ()
   {
      let key = c.varint ()?;

      match (key >> 3, (key & 7) as u32)
      {
         (1, 2) =>
         {
            name = String::from_utf8_lossy (c.bytes ()?).into_owned ();

            if !KEEP.contains (&name.as_str ())
            {
               return None;
            }
         }
         (2, 2) => raw.push (c.bytes ()?),
         (3, 2) => keys.push (String::from_utf8_lossy (c.bytes ()?).into_owned ()),
         (4, 2) => values.push (parse_value (c.bytes ()?)),
         (5, 0) => { let n = c.varint ()?; if n > 0 { extent = n as f64; } }
         (_, wire) => c.skip (wire)?,
      }
   }

   if !KEEP.contains (&name.as_str ())
   {
      return None;
   }

   let features = raw.into_iter ().filter_map (|f| decode_feature (f, &keys, &values)).collect ();

   Some (Layer { name, extent, features })
}

fn decode_feature (b: &[u8], keys: &[String], values: &[Value]) -> Option<Feature>
{
   let mut c = Cursor::new (b);
   let (mut tags, mut geom, mut kind) = (Vec::new (), Vec::new (), 0u32);

   while c.more ()
   {
      let key = c.varint ()?;

      match (key >> 3, (key & 7) as u32)
      {
         (2, 2) => tags = packed (c.bytes ()?),
         (3, 0) => kind = c.varint ()? as u32,
         (4, 2) => geom = packed (c.bytes ()?),
         (_, wire) => c.skip (wire)?,
      }
   }

   let props = tags.chunks_exact (2)
      .filter_map (|t| Some ((keys.get (t[0] as usize)?.clone (), values.get (t[1] as usize)?.clone ())))
      .collect ();
   let rings = decode_rings (&geom);

   if rings.is_empty ()
   {
      return None;
   }

   Some (Feature { kind, props, rings })
}

#[cfg(test)]
pub mod tests
{
   use super::*;

   fn varint (out: &mut Vec<u8>, mut n: u64)
   {
      loop
      {
         let b = (n & 0x7f) as u8;
         n >>= 7;
         if n == 0 { out.push (b); break; }
         out.push (b | 0x80);
      }
   }

   fn field (out: &mut Vec<u8>, tag: u64, body: &[u8])
   {
      varint (out, tag << 3 | 2);
      varint (out, body.len () as u64);
      out.extend_from_slice (body);
   }

   fn zz (n: i32) -> u64 { ((n << 1) ^ (n >> 31)) as u32 as u64 }

   // A one-layer tile holding a single polygon (closed ring) with a few props.
   pub fn tile (layer: &str, ring: &[(i32, i32)], props: &[(&str, Value)]) -> Vec<u8>
   {
      let mut geom = Vec::new ();
      varint (&mut geom, 1 << 3 | 1);
      varint (&mut geom, zz (ring[0].0));
      varint (&mut geom, zz (ring[0].1));
      varint (&mut geom, ((ring.len () - 1) as u64) << 3 | 2);

      for w in ring.windows (2)
      {
         varint (&mut geom, zz (w[1].0 - w[0].0));
         varint (&mut geom, zz (w[1].1 - w[0].1));
      }

      varint (&mut geom, 1 << 3 | 7);

      let mut tags = Vec::new ();
      for i in 0..props.len () { varint (&mut tags, i as u64); varint (&mut tags, i as u64); }

      let mut feat = Vec::new ();
      field (&mut feat, 2, &tags);
      varint (&mut feat, 3 << 3);
      varint (&mut feat, 3);
      field (&mut feat, 4, &geom);

      let mut lay = Vec::new ();
      field (&mut lay, 1, layer.as_bytes ());
      field (&mut lay, 2, &feat);

      for (k, _) in props { field (&mut lay, 3, k.as_bytes ()); }

      for (_, v) in props
      {
         let mut val = Vec::new ();
         match v
         {
            Value::Str (s) => field (&mut val, 1, s.as_bytes ()),
            Value::Num (n) => { varint (&mut val, 3 << 3 | 1); val.extend_from_slice (&n.to_le_bytes ()); }
            Value::Bool (b) => { varint (&mut val, 7 << 3); varint (&mut val, *b as u64); }
         }
         field (&mut lay, 4, &val);
      }

      varint (&mut lay, 5 << 3);
      varint (&mut lay, 4096);

      let mut out = Vec::new ();
      field (&mut out, 3, &lay);
      out
   }

   #[test]
   fn reads_a_polygon_and_its_props ()
   {
      let bytes = tile ("building", &[(100, 100), (200, 100), (200, 200), (100, 200)],
         &[("render_height", Value::Num (30.0)), ("colour", Value::Str ("#aabbcc".into ()))]);
      let layers = decode (&bytes);
      let b = layer (&layers, "building").unwrap ();

      assert_eq! (b.features.len (), 1);
      assert_eq! (b.features[0].kind, 3);
      assert_eq! (b.features[0].rings[0].len (), 4);
      assert_eq! (b.features[0].num ("render_height"), Some (30.0));
      assert_eq! (b.features[0].str ("colour"), Some ("#aabbcc"));
   }
}
