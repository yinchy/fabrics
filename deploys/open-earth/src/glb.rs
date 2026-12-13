// Binary glTF writers. Vertices are held as local (east, north, up) and stored
// in glTF Y-up as (east, up, -north); the engine's Rx(+90) maps that back to
// east/north/up. (e, n, u) -> (e, u, -n) is a proper rotation, so winding is
// preserved.

// One primitive per material colour, so a whole layer is one draw.
pub struct Prim
{
   pub rgb: [u8; 3],
   pos: Vec<[f32; 3]>,
   nrm: Vec<[f32; 3]>,
   idx: Vec<u32>,
}

impl Prim
{
   pub fn vert (&mut self, p: [f64; 3], n: [f64; 3]) -> u32
   {
      self.pos.push ([p[0] as f32, p[1] as f32, p[2] as f32]);
      self.nrm.push ([n[0] as f32, n[1] as f32, n[2] as f32]);
      (self.pos.len () - 1) as u32
   }

   pub fn tri (&mut self, a: u32, b: u32, c: u32)
   {
      self.idx.extend_from_slice (&[a, b, c]);
   }
}

#[derive(Default)]
pub struct Mesh
{
   prims: Vec<Prim>,
}

impl Mesh
{
   pub fn prim (&mut self, rgb: [u8; 3]) -> &mut Prim
   {
      if let Some (i) = self.prims.iter ().position (|p| p.rgb == rgb)
      {
         return &mut self.prims[i];
      }

      self.prims.push (Prim { rgb, pos: Vec::new (), nrm: Vec::new (), idx: Vec::new () });
      self.prims.last_mut ().unwrap ()
   }

   pub fn is_empty (&self) -> bool
   {
      self.prims.iter ().all (|p| p.idx.is_empty ())
   }

   pub fn pack (&self) -> Vec<u8>
   {
      let mut g = Gltf::default ();
      let mut primitives = Vec::new ();
      let mut materials = Vec::new ();

      for p in self.prims.iter ().filter (|p| !p.idx.is_empty ())
      {
         let a_pos = g.vec3 (&p.pos, true);
         let a_nrm = g.vec3 (&p.nrm, false);
         let a_idx = g.indices (&p.idx);
         let [r, gr, b] = p.rgb.map (linear);

         primitives.push (format! (
            "{{\"attributes\":{{\"POSITION\":{a_pos},\"NORMAL\":{a_nrm}}},\"indices\":{a_idx},\"material\":{}}}",
            materials.len ()
         ));
         materials.push (format! (
            "{{\"doubleSided\":true,\"pbrMetallicRoughness\":{{\"baseColorFactor\":[{r:.4},{gr:.4},{b:.4},1],\"metallicFactor\":0,\"roughnessFactor\":0.9}}}}"
         ));
      }

      if primitives.is_empty ()
      {
         return Vec::new ();
      }

      g.finish (&primitives.join (","), &materials.join (","), "", "")
   }
}

// One textured primitive: a terrain tile with its imagery. The image bytes
// (JPEG or PNG) are stored as they arrived.
pub fn textured (pos: &[[f32; 3]], nrm: &[[f32; 3]], uv: &[[f32; 2]], idx: &[u32], image: &[u8], b_lit: bool) -> Vec<u8>
{
   let mut g = Gltf::default ();
   let a_pos = g.vec3 (pos, true);
   let a_nrm = g.vec3 (nrm, false);
   let a_uv = g.vec2 (uv);
   let a_idx = g.indices (idx);
   let v_img = g.view (image, None);
   let mime = if image.starts_with (&[0x89, b'P', b'N', b'G']) { "image/png" } else { "image/jpeg" };

   let primitive = format! (
      "{{\"attributes\":{{\"POSITION\":{a_pos},\"NORMAL\":{a_nrm},\"TEXCOORD_0\":{a_uv}}},\"indices\":{a_idx},\"material\":0}}"
   );
   // Unlit like the page's MeshBasicMaterial when b_lit is false: imagery
   // already carries its shading. Lit leaves the normals to the scene lights.
   let material = if b_lit
   {
      "{\"doubleSided\":true,\"pbrMetallicRoughness\":{\"baseColorTexture\":{\"index\":0},\"metallicFactor\":0,\"roughnessFactor\":1}}"
   }
   else
   {
      "{\"doubleSided\":true,\"pbrMetallicRoughness\":{\"baseColorTexture\":{\"index\":0},\"metallicFactor\":0,\"roughnessFactor\":1},\
                   \"extensions\":{\"KHR_materials_unlit\":{}}}"
   };
   let extensions = if b_lit { "" } else { ",\"extensionsUsed\":[\"KHR_materials_unlit\"]" };
   let images = format! (
      ",\"images\":[{{\"bufferView\":{v_img},\"mimeType\":\"{mime}\"}}],\
       \"samplers\":[{{\"magFilter\":9729,\"minFilter\":9987,\"wrapS\":33071,\"wrapT\":33071}}],\
       \"textures\":[{{\"sampler\":0,\"source\":0}}]"
   );

   g.finish (&primitive, material, &images, extensions)
}

#[derive(Default)]
struct Gltf
{
   bin: Vec<u8>,
   views: Vec<String>,
   accessors: Vec<String>,
}

impl Gltf
{
   fn view (&mut self, bytes: &[u8], target: Option<u32>) -> usize
   {
      align (&mut self.bin);
      let offset = self.bin.len ();
      self.bin.extend_from_slice (bytes);
      let target = target.map (|t| format! (",\"target\":{t}")).unwrap_or_default ();
      self.views.push (format! ("{{\"buffer\":0,\"byteOffset\":{offset},\"byteLength\":{}{target}}}", bytes.len ()));
      self.views.len () - 1
   }

   fn accessor (&mut self, json: String) -> usize
   {
      self.accessors.push (json);
      self.accessors.len () - 1
   }

   fn vec3 (&mut self, v: &[[f32; 3]], bounds: bool) -> usize
   {
      let mut bytes = Vec::with_capacity (v.len () * 12);
      let mut lo = [f32::MAX; 3];
      let mut hi = [f32::MIN; 3];

      for p in v
      {
         let g = [p[0], p[2], -p[1]];

         for a in 0..3
         {
            lo[a] = lo[a].min (g[a]);
            hi[a] = hi[a].max (g[a]);
            bytes.extend_from_slice (&g[a].to_le_bytes ());
         }
      }

      let view = self.view (&bytes, Some (34962));
      let range = if bounds && !v.is_empty ()
      {
         format! (",\"min\":[{},{},{}],\"max\":[{},{},{}]", lo[0], lo[1], lo[2], hi[0], hi[1], hi[2])
      }
      else
      {
         String::new ()
      };

      self.accessor (format! ("{{\"bufferView\":{view},\"componentType\":5126,\"count\":{},\"type\":\"VEC3\"{range}}}", v.len ()))
   }

   fn vec2 (&mut self, v: &[[f32; 2]]) -> usize
   {
      let bytes: Vec<u8> = v.iter ().flat_map (|p| [p[0].to_le_bytes (), p[1].to_le_bytes ()]).flatten ().collect ();
      let view = self.view (&bytes, Some (34962));

      self.accessor (format! ("{{\"bufferView\":{view},\"componentType\":5126,\"count\":{},\"type\":\"VEC2\"}}", v.len ()))
   }

   fn indices (&mut self, idx: &[u32]) -> usize
   {
      let bytes: Vec<u8> = idx.iter ().flat_map (|i| i.to_le_bytes ()).collect ();
      let view = self.view (&bytes, Some (34963));

      self.accessor (format! ("{{\"bufferView\":{view},\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}", idx.len ()))
   }

   fn finish (mut self, primitives: &str, materials: &str, images: &str, extensions: &str) -> Vec<u8>
   {
      align (&mut self.bin);

      let json = format! (
         "{{\"asset\":{{\"version\":\"2.0\"}}{extensions},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0}}],\
          \"meshes\":[{{\"primitives\":[{primitives}]}}],\"materials\":[{materials}]{images},\"buffers\":[{{\"byteLength\":{}}}],\
          \"bufferViews\":[{}],\"accessors\":[{}]}}",
         self.bin.len (), self.views.join (","), self.accessors.join (",")
      );

      pack_glb (&json, &self.bin)
   }
}

pub fn rgb (c: u32) -> [u8; 3]
{
   [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

fn linear (c: u8) -> f64
{
   let s = f64::from (c) / 255.0;

   if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf (2.4) }
}

fn align (bin: &mut Vec<u8>)
{
   while bin.len () % 4 != 0
   {
      bin.push (0);
   }
}

fn pack_glb (json: &str, bin: &[u8]) -> Vec<u8>
{
   let mut js = json.as_bytes ().to_vec ();

   while js.len () % 4 != 0
   {
      js.push (b' ');
   }

   let total = 12 + 8 + js.len () + 8 + bin.len ();
   let mut out = Vec::with_capacity (total);
   out.extend_from_slice (&0x46546C67u32.to_le_bytes ());
   out.extend_from_slice (&2u32.to_le_bytes ());
   out.extend_from_slice (&(total as u32).to_le_bytes ());
   out.extend_from_slice (&(js.len () as u32).to_le_bytes ());
   out.extend_from_slice (&0x4E4F534Au32.to_le_bytes ());
   out.extend_from_slice (&js);
   out.extend_from_slice (&(bin.len () as u32).to_le_bytes ());
   out.extend_from_slice (&0x004E4942u32.to_le_bytes ());
   out.extend_from_slice (bin);
   out
}

#[cfg(test)]
pub fn json_of (glb: &[u8]) -> serde_json::Value
{
   let n = u32::from_le_bytes (glb[12..16].try_into ().unwrap ()) as usize;

   serde_json::from_slice (&glb[20..20 + n]).unwrap ()
}

#[cfg(test)]
mod tests
{
   use super::*;

   #[test]
   fn textured_glb_is_well_formed ()
   {
      let pos = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
      let nrm = [[0.0, 0.0, 1.0]; 3];
      let uv = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
      let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
      let glb = textured (&pos, &nrm, &uv, &[0, 1, 2], &jpeg, false);

      assert_eq! (glb.len () % 4, 0);
      assert_eq! (u32::from_le_bytes (glb[8..12].try_into ().unwrap ()) as usize, glb.len ());

      let j = json_of (&glb);
      assert_eq! (j["images"][0]["mimeType"], "image/jpeg");
      assert_eq! (j["accessors"].as_array ().unwrap ().len (), 4);
      assert_eq! (j["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"], 2);
      assert! (j["extensionsUsed"].as_array ().unwrap ().iter ().any (|v| v == "KHR_materials_unlit"));

      let lit = json_of (&textured (&pos, &nrm, &uv, &[0, 1, 2], &jpeg, true));
      assert! (lit.get ("extensionsUsed").is_none ());
   }
}
