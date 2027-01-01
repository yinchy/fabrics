// Scatters lit cubes near the ground and attaches the fireworks fabric, so
// the burst lights have surfaces to fall on.
//
// Settings, in the fabric's JSON:
//    Data.Cubes.nCount     cubes to place (1..48)
//    Data.Cubes.dSizeMin   smallest cube edge, metres
//    Data.Cubes.dSizeMax   largest cube edge, metres
//    Data.Cubes.dSpread    half-width of the scatter, metres
//    Data.Fireworks.sUrl   child fabric URL, relative to this fabric
//
// Build (from this directory):
//    cargo build --target wasm32-unknown-unknown --release --target-dir target
// Output: target/wasm32-unknown-unknown/release/fireworks_cubes.wasm
// Copy that file next to fireworks-cubes.json.
// Serve the parent deploys folder so ../fireworks/fireworks.json resolves.

#![allow (non_snake_case, non_camel_case_types, dead_code)]

use sneeze::*;

const TYPE_NODE: u16 = 8;
const METHOD_MODEL: u16 = 9;
const ATTACHMENT: u8 = 255;

const DEFAULT_COUNT: i32 = 18;
const DEFAULT_SIZE_MIN: f64 = 2.0;
const DEFAULT_SIZE_MAX: f64 = 10.0;
const DEFAULT_SPREAD: f64 = 70.0;
const DEFAULT_FIREWORKS: &str = "../fireworks/fireworks.json";

#[link (wasm_import_module = "Sneeze")]
extern "C"
{
   fn Call (nOffset: i32, nSize: i32) -> i64;
}

struct APP
{
   nSeed: u32,
}

static mut APP_STATE: APP = APP
{
   nSeed: 0x51A7C0DE,
};

struct FIREWORKS_CUBES;

fn App () -> &'static mut APP
{
   unsafe { &mut *core::ptr::addr_of_mut! (APP_STATE) }
}

fn Text (pHost: &HOST, sPath: &str, sDefault: &str) -> String
{
   pHost.Data ().Get (sPath)
      .map (|s| s.trim ().trim_matches ('"').to_string ())
      .filter (|s| !s.is_empty ())
      .unwrap_or_else (|| sDefault.to_string ())
}

fn Number (pHost: &HOST, sPath: &str, dDefault: f64) -> f64
{
   pHost.Data ().Get (sPath)
      .map (|s| s.trim ().trim_matches ('"').parse::<f64> ().unwrap_or (dDefault))
      .unwrap_or (dDefault)
}

fn Whole (pHost: &HOST, sPath: &str, nDefault: i32) -> i32
{
   Number (pHost, sPath, nDefault as f64).round () as i32
}

fn Rand (pApp: &mut APP) -> f64
{
   pApp.nSeed = pApp.nSeed.wrapping_mul (1664525).wrapping_add (1013904223);
   ((pApp.nSeed >> 8) as f64) / 16777216.0
}

fn Rand_Range (pApp: &mut APP, dMin: f64, dMax: f64) -> f64
{
   dMin + (dMax - dMin) * Rand (pApp)
}

fn Attach (pNode: &NODE, aByte: &[u8]) -> bool
{
   if aByte.is_empty () || !pNode.IsValid ()
   {
      return false;
   }

   let mut aPacket = Vec::with_capacity (24);
   aPacket.extend_from_slice (&TYPE_NODE.to_le_bytes ());
   aPacket.extend_from_slice (&METHOD_MODEL.to_le_bytes ());
   aPacket.extend_from_slice (&0u32.to_le_bytes ());
   aPacket.extend_from_slice (&pNode.Composed ().to_le_bytes ());
   aPacket.extend_from_slice (&(aByte.as_ptr () as u32 as i32).to_le_bytes ());
   aPacket.extend_from_slice (&(aByte.len () as i32).to_le_bytes ());

   let nSize = (aPacket.len () - 8) as u32;
   aPacket[4..8].copy_from_slice (&nSize.to_le_bytes ());

   unsafe { Call (aPacket.as_ptr () as i32, aPacket.len () as i32) != 0 }
}

// Unit cube, 1 m on a side, authored in glTF Y-up. The engine's Rx(+90)
// keeps it axis-aligned in the Z-up world. Node scale then sets the edge.
fn Cube_Glb (fR: f32, fG: f32, fB: f32) -> Vec<u8>
{
   let sJson = format! (
      "{{\"asset\":{{\"version\":\"2.0\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0}}],\"meshes\":[{{\"primitives\":[{{\"attributes\":{{\"POSITION\":0,\"NORMAL\":1}},\"indices\":2,\"material\":0}}]}}],\"materials\":[{{\"pbrMetallicRoughness\":{{\"baseColorFactor\":[{:.3},{:.3},{:.3},1],\"metallicFactor\":0,\"roughnessFactor\":0.82}}}}],\"buffers\":[{{\"byteLength\":648}}],\"bufferViews\":[{{\"buffer\":0,\"byteOffset\":0,\"byteLength\":288,\"target\":34962}},{{\"buffer\":0,\"byteOffset\":288,\"byteLength\":72,\"target\":34963}},{{\"buffer\":0,\"byteOffset\":360,\"byteLength\":288,\"target\":34962}}],\"accessors\":[{{\"bufferView\":0,\"componentType\":5126,\"count\":24,\"type\":\"VEC3\",\"min\":[-0.5,-0.5,-0.5],\"max\":[0.5,0.5,0.5]}},{{\"bufferView\":2,\"componentType\":5126,\"count\":24,\"type\":\"VEC3\"}},{{\"bufferView\":1,\"componentType\":5123,\"count\":36,\"type\":\"SCALAR\"}}]}}",
      fR, fG, fB);

   let mut aJson = sJson.into_bytes ();

   while aJson.len () % 4 != 0
   {
      aJson.push (b' ');
   }

   let h = 0.5f32;
   let aFace: [[f32; 3]; 6] =
   [
      [ 0.0,  0.0,  1.0],
      [ 0.0,  0.0, -1.0],
      [ 1.0,  0.0,  0.0],
      [-1.0,  0.0,  0.0],
      [ 0.0,  1.0,  0.0],
      [ 0.0, -1.0,  0.0],
   ];
   let aCorner: [[[f32; 3]; 4]; 6] =
   [
      [[-h, -h,  h], [ h, -h,  h], [ h,  h,  h], [-h,  h,  h]],
      [[ h, -h, -h], [-h, -h, -h], [-h,  h, -h], [ h,  h, -h]],
      [[ h, -h, -h], [ h,  h, -h], [ h,  h,  h], [ h, -h,  h]],
      [[-h, -h,  h], [-h,  h,  h], [-h,  h, -h], [-h, -h, -h]],
      [[-h,  h,  h], [ h,  h,  h], [ h,  h, -h], [-h,  h, -h]],
      [[-h, -h, -h], [ h, -h, -h], [ h, -h,  h], [-h, -h,  h]],
   ];

   let mut aPos = Vec::new ();
   let mut aNrm = Vec::new ();
   let mut aIndex: Vec<u16> = Vec::new ();

   for nFace in 0..6
   {
      let nBase = (nFace * 4) as u16;

      for nCorner in 0..4
      {
         aPos.extend_from_slice (&aCorner[nFace][nCorner]);
         aNrm.extend_from_slice (&aFace[nFace]);
      }

      aIndex.extend_from_slice (&[nBase, nBase + 1, nBase + 2, nBase, nBase + 2, nBase + 3]);
   }

   let mut aBin = Vec::new ();

   for dValue in aPos
   {
      aBin.extend_from_slice (&dValue.to_le_bytes ());
   }

   for nIndex in aIndex
   {
      aBin.extend_from_slice (&nIndex.to_le_bytes ());
   }

   while aBin.len () % 4 != 0
   {
      aBin.push (0);
   }

   for dValue in aNrm
   {
      aBin.extend_from_slice (&dValue.to_le_bytes ());
   }

   let nJson = aJson.len () as u32;
   let nBin  = aBin.len () as u32;
   let nTotal = 12 + 8 + nJson + 8 + nBin;
   let mut aOut = Vec::new ();

   aOut.extend_from_slice (&0x46546C67u32.to_le_bytes ());
   aOut.extend_from_slice (&2u32.to_le_bytes ());
   aOut.extend_from_slice (&nTotal.to_le_bytes ());
   aOut.extend_from_slice (&nJson.to_le_bytes ());
   aOut.extend_from_slice (&0x4E4F534Au32.to_le_bytes ());
   aOut.extend (aJson);
   aOut.extend_from_slice (&nBin.to_le_bytes ());
   aOut.extend_from_slice (&0x004E4942u32.to_le_bytes ());
   aOut.extend (aBin);

   aOut
}

fn Open_Cube (pHost: &HOST, pParent: &NODE, sName: &str, dX: f64, dY: f64, dSize: f64, dYaw: f64, rgb: [f32; 3]) -> bool
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();
   let dHalf = dYaw * 0.5;

   pObject.Parent (pParent.Class (), pParent.ObjectIx ())
          .Name (sName)
          .Position (dX, dY, dSize * 0.5)
          .Rotation (0.0, 0.0, dHalf.sin (), dHalf.cos ())
          .Scale (dSize)
          .Bound (dSize, dSize, dSize);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if !pNode.IsValid ()
   {
      return false;
   }

   let aMesh = Cube_Glb (rgb[0], rgb[1], rgb[2]);

   if !Attach (&pNode, &aMesh)
   {
      pHost.Console ().Error (&format! ("fireworks-cubes: cube mesh failed for {}", sName));
      return false;
   }

   true
}

fn Open_Fireworks (pHost: &HOST, pParent: &NODE, sUrl: &str) -> bool
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Parent (pParent.Class (), pParent.ObjectIx ())
          .Name ("Fireworks")
          .Subtype (ATTACHMENT)
          .Reference (sUrl)
          .Position (0.0, 0.0, 0.0)
          .Rotation (0.0, 0.0, 0.0, 1.0)
          .Bound (90.0, 90.0, 130.0);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if !pNode.IsValid ()
   {
      pHost.Console ().Error ("fireworks-cubes: fireworks attachment failed");
      return false;
   }

   true
}

fn Scatter (pHost: &HOST, pRoot: &NODE, nCount: i32, dSizeMin: f64, dSizeMax: f64, dSpread: f64)
{
   let aRgb: [[f32; 3]; 6] =
   [
      [0.62, 0.58, 0.52],
      [0.48, 0.50, 0.54],
      [0.70, 0.64, 0.55],
      [0.42, 0.46, 0.44],
      [0.58, 0.52, 0.46],
      [0.66, 0.66, 0.62],
   ];
   let mut aPlaced: Vec<[f64; 3]> = Vec::new ();
   let pApp = App ();
   let mut nMade = 0;

   for nI in 0..nCount
   {
      let mut bPlaced = false;

      for _nTry in 0..24
      {
         let dSize = Rand_Range (pApp, dSizeMin, dSizeMax);
         let dX = Rand_Range (pApp, -dSpread, dSpread);
         let dY = Rand_Range (pApp, -dSpread, dSpread);
         let mut bClear = true;

         for aPrev in &aPlaced
         {
            let dDx = dX - aPrev[0];
            let dDy = dY - aPrev[1];
            let dNeed = (dSize + aPrev[2]) * 0.62;

            if dDx * dDx + dDy * dDy < dNeed * dNeed
            {
               bClear = false;
               break;
            }
         }

         if !bClear
         {
            continue;
         }

         let dYaw = Rand_Range (pApp, 0.0, 6.283185307179586);
         let rgb = aRgb[(nI as usize) % aRgb.len ()];
         let sName = format! ("Cube{}", nI + 1);

         if Open_Cube (pHost, pRoot, &sName, dX, dY, dSize, dYaw, rgb)
         {
            aPlaced.push ([dX, dY, dSize]);
            nMade += 1;
            bPlaced = true;
            break;
         }
      }

      if !bPlaced
      {
         pHost.Console ().Warn (&format! ("fireworks-cubes: cube {} was not placed", nI + 1));
      }
   }

   pHost.Console ().Log (&format! ("fireworks-cubes: placed {} cubes", nMade));
}

impl INSTANCE for FIREWORKS_CUBES
{
   fn Open (pHost: &HOST)
   {
      let nCount = Whole (pHost, "Cubes.nCount", DEFAULT_COUNT).clamp (1, 48);
      let dSizeMin = Number (pHost, "Cubes.dSizeMin", DEFAULT_SIZE_MIN).clamp (2.0, 10.0);
      let dSizeMax = Number (pHost, "Cubes.dSizeMax", DEFAULT_SIZE_MAX).clamp (dSizeMin, 10.0);
      let dSpread = Number (pHost, "Cubes.dSpread", DEFAULT_SPREAD).clamp (20.0, 160.0);
      let sFireworks = Text (pHost, "Fireworks.sUrl", DEFAULT_FIREWORKS);

      let mut pRootObject = SNEEZE_ABI_MAPOBJECT::Physical ();
      pRootObject.Name ("FireworksCubes").Bound (dSpread + 12.0, dSpread + 12.0, 20.0);

      let pRoot = pHost.Fabric ().Node_Root (&pRootObject);

      if !pRoot.IsValid ()
      {
         pHost.Console ().Error ("fireworks-cubes: root create failed");
         return;
      }

      Scatter (pHost, &pRoot, nCount, dSizeMin, dSizeMax, dSpread);
      Open_Fireworks (pHost, &pRoot, &sFireworks);
   }
}

sneeze::instance! (FIREWORKS_CUBES);
