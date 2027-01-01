// Fires a looping sequence of coloured fireworks. Every burst is a line
// list with per-vertex colour, so several shells can fly at once without
// triangle meshes or a particle system.
//
// Settings, in the fabric's JSON:
//    Data.Show.nSparks     sparks per burst (16..96)
//    Data.Show.nMaxLive    shells in the air at once (1..10)
//    Data.Show.dInterval   seconds between launches
//
// Build (from this directory):
//    cargo build --target wasm32-unknown-unknown --release --target-dir target
// Output: target/wasm32-unknown-unknown/release/fireworks.wasm
// Copy that file next to fireworks.json.

#![allow (non_snake_case, non_camel_case_types, dead_code)]

use sneeze::*;

const TICK_MS: i32 = 16;
const TYPE_NODE: u16 = 8;
const METHOD_MODEL: u16 = 9;

const DEFAULT_SPARKS: i32 = 48;
const DEFAULT_MAX_LIVE: i32 = 6;
const DEFAULT_INTERVAL: f64 = 0.90;

const GRAVITY: f64 = -4.2;
const DRAG: f64 = 0.38;
const GROUND_Z: f64 = 0.04;
const BURST_Z: f64 = 100.0;
const LIGHT_POINT: u8 = 1;
// Candela. Reach is about sqrt(intensity) metres. The fade uses this peak.
const LIGHT_PEAK: f32 = 16000.0;
const LIGHT_FLASH_M: f64 = 200.0;
// Burst frame plus the next fade tick: two frames at the 16 ms show tick.
const LIGHT_FLASH_FRAMES: u8 = 1;
const LIGHT_SCALE_EPS: f64 = 0.01;

#[link (wasm_import_module = "Sneeze")]
extern "C"
{
   fn Call (nOffset: i32, nSize: i32) -> i64;
}

#[derive (Clone, Copy)]
enum BURST
{
   Peony,
   Willow,
   Ring,
   Crossette,
}

struct SPARK
{
   aPos:   [f64; 3],
   aPrev:  [f64; 3],
   aVel:   [f64; 3],
   rgb:    [f32; 3],
   dLife:  f64,
   dAge:   f64,
   dDrag:  f64,
   nArm:   u8,
   dTwist: f64,
}

struct SHELL
{
   aPos:     [f64; 3],
   aPrev:    [f64; 3],
   aVel:     [f64; 3],
   aPad:     [f64; 3],
   rgb:      [f32; 3],
   eBurst:   BURST,
   dBurstZ:  f64,
   dFuse:    f64,
   dAge:     f64,
   bBurst:   bool,
   aSpark:   Vec<SPARK>,
   pLight:   Option<NODE>,
   dLightScale: f64,
   nFlash:   u8,
}

#[derive (Clone, Copy)]
struct SHOT
{
   dWait:  f64,
   aPad:   [f64; 3],
   rgb:    [f32; 3],
   eBurst: BURST,
   dLift:  f64,
}

struct APP
{
   pRoot:     Option<NODE>,
   pShow:     Option<NODE>,
   twTimer:   u64,
   nNow:      i64,
   dClock:    f64,
   dLaunch:   f64,
   nShot:     usize,
   nSparks:   i32,
   nMaxLive:  i32,
   dInterval: f64,
   nSeed:     u32,
   aShell:    Vec<SHELL>,
   aShot:     Vec<SHOT>,
}

static mut APP_STATE: APP = APP
{
   pRoot:     None,
   pShow:     None,
   twTimer:   0,
   nNow:      0,
   dClock:    0.0,
   dLaunch:   0.0,
   nShot:     0,
   nSparks:   DEFAULT_SPARKS,
   nMaxLive:  DEFAULT_MAX_LIVE,
   dInterval: DEFAULT_INTERVAL,
   nSeed:     0xC0FFEE,
   aShell:    Vec::new (),
   aShot:     Vec::new (),
};

struct FIREWORKS;

fn App () -> &'static mut APP
{
   unsafe { &mut *core::ptr::addr_of_mut! (APP_STATE) }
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

fn Open_Mesh (pHost: &HOST, pRoot: &NODE, sName: &str, aByte: &[u8], aBound: [f64; 3]) -> Option<NODE>
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Parent (pRoot.Class (), pRoot.ObjectIx ())
          .Name (sName)
          .Position (0.0, 0.0, 0.0)
          .Rotation (0.0, 0.0, 0.0, 1.0)
          .Scale_Axes (1.0, 1.0, 1.0)
          .Bound (aBound[0], aBound[1], aBound[2]);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if pNode.IsValid () && Attach (&pNode, aByte)
   {
      Some (pNode)
   }
   else
   {
      None
   }
}

// Scene metres are Z-up. glTF is Y-up, and the engine's Rx(+90) sends
// (x, y, z) to (x, -z, y), so store (east, up, -north).
fn Gltf_Point (aP: [f64; 3]) -> [f32; 3]
{
   [aP[0] as f32, aP[2] as f32, -aP[1] as f32]
}

struct LINES
{
   aPos:   Vec<f32>,
   aColor: Vec<f32>,
   aIndex: Vec<u16>,
   aMin:   [f32; 3],
   aMax:   [f32; 3],
}

impl LINES
{
   fn New () -> Self
   {
      LINES
      {
         aPos:   Vec::new (),
         aColor: Vec::new (),
         aIndex: Vec::new (),
         aMin:   [f32::MAX, f32::MAX, f32::MAX],
         aMax:   [f32::MIN, f32::MIN, f32::MIN],
      }
   }

   fn Vert (&mut self, aP: [f64; 3], rgb: [f32; 3], fAlpha: f32) -> u16
   {
      let aG = Gltf_Point (aP);
      let nIx = (self.aPos.len () / 3) as u16;

      for nI in 0..3
      {
         self.aMin[nI] = self.aMin[nI].min (aG[nI]);
         self.aMax[nI] = self.aMax[nI].max (aG[nI]);
         self.aPos.push (aG[nI]);
      }

      self.aColor.extend_from_slice (&[rgb[0], rgb[1], rgb[2], fAlpha]);
      nIx
   }

   fn Seg (&mut self, aA: [f64; 3], aB: [f64; 3], rgbA: [f32; 3], rgbB: [f32; 3], fAlphaA: f32, fAlphaB: f32)
   {
      let dX = aB[0] - aA[0];
      let dY = aB[1] - aA[1];
      let dZ = aB[2] - aA[2];

      if dX * dX + dY * dY + dZ * dZ < 1.0e-8
      {
         return;
      }

      let nA = self.Vert (aA, rgbA, fAlphaA);
      let nB = self.Vert (aB, rgbB, fAlphaB);
      self.aIndex.extend_from_slice (&[nA, nB]);
   }

   fn Empty (&self) -> bool
   {
      self.aIndex.is_empty ()
   }

   fn Pack (&self) -> Vec<u8>
   {
      if self.Empty ()
      {
         return Vec::new ();
      }

      let mut aBin: Vec<u8> = Vec::new ();

      for fValue in &self.aPos
      {
         aBin.extend_from_slice (&fValue.to_le_bytes ());
      }

      let nPosBytes = aBin.len ();

      for fValue in &self.aColor
      {
         aBin.extend_from_slice (&fValue.to_le_bytes ());
      }

      let nColorBytes = aBin.len () - nPosBytes;

      while aBin.len () % 4 != 0
      {
         aBin.push (0);
      }

      let nIndexOff = aBin.len ();

      for nIndex in &self.aIndex
      {
         aBin.extend_from_slice (&nIndex.to_le_bytes ());
      }

      let nIndexBytes = aBin.len () - nIndexOff;

      while aBin.len () % 4 != 0
      {
         aBin.push (0);
      }

      let nVertex = self.aPos.len () / 3;
      let sJson = format! (
         "{{\"asset\":{{\"version\":\"2.0\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0}}],\
          \"meshes\":[{{\"primitives\":[{{\"attributes\":{{\"POSITION\":0,\"COLOR_0\":1}},\"indices\":2,\"material\":0,\"mode\":1}}]}}],\
          \"materials\":[{{\"doubleSided\":true,\"alphaMode\":\"BLEND\",\"pbrMetallicRoughness\":{{\"baseColorFactor\":[1,1,1,1],\"metallicFactor\":0,\"roughnessFactor\":1}}}}],\
          \"buffers\":[{{\"byteLength\":{}}}],\
          \"bufferViews\":[\
          {{\"buffer\":0,\"byteOffset\":0,\"byteLength\":{},\"target\":34962}},\
          {{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":34962}},\
          {{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":34963}}],\
          \"accessors\":[\
          {{\"bufferView\":0,\"componentType\":5126,\"count\":{},\"type\":\"VEC3\",\"min\":[{:.5},{:.5},{:.5}],\"max\":[{:.5},{:.5},{:.5}]}},\
          {{\"bufferView\":1,\"componentType\":5126,\"count\":{},\"type\":\"VEC4\"}},\
          {{\"bufferView\":2,\"componentType\":5123,\"count\":{},\"type\":\"SCALAR\"}}]}}",
         aBin.len (),
         nPosBytes,
         nPosBytes, nColorBytes,
         nIndexOff, nIndexBytes,
         nVertex, self.aMin[0], self.aMin[1], self.aMin[2], self.aMax[0], self.aMax[1], self.aMax[2],
         nVertex,
         self.aIndex.len ()
      );

      Pack_Glb (&sJson, &aBin)
   }
}

fn Pack_Glb (sJson: &str, aBin: &[u8]) -> Vec<u8>
{
   let mut aJson = sJson.as_bytes ().to_vec ();

   while aJson.len () % 4 != 0
   {
      aJson.push (b' ');
   }

   let nTotal = 12 + 8 + aJson.len () + 8 + aBin.len ();
   let mut aOut = Vec::with_capacity (nTotal);

   aOut.extend_from_slice (&0x46546C67u32.to_le_bytes ());
   aOut.extend_from_slice (&2u32.to_le_bytes ());
   aOut.extend_from_slice (&(nTotal as u32).to_le_bytes ());
   aOut.extend_from_slice (&(aJson.len () as u32).to_le_bytes ());
   aOut.extend_from_slice (&0x4E4F534Au32.to_le_bytes ());
   aOut.extend_from_slice (&aJson);
   aOut.extend_from_slice (&(aBin.len () as u32).to_le_bytes ());
   aOut.extend_from_slice (&0x004E4942u32.to_le_bytes ());
   aOut.extend_from_slice (aBin);
   aOut
}

fn Placeholder_Glb () -> Vec<u8>
{
   let mut pLines = LINES::New ();
   pLines.Seg ([0.0, 0.0, 0.0], [0.0, 0.0, 0.2], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0, 0.0);
   pLines.Pack ()
}

fn Pads () -> [[f64; 3]; 5]
{
   [
      [-8.0, -4.0, 0.0],
      [ 0.0,  2.0, 0.0],
      [ 8.0, -3.0, 0.0],
      [-4.0,  6.0, 0.0],
      [ 5.0,  5.5, 0.0],
   ]
}

fn Shot_List (dInterval: f64) -> Vec<SHOT>
{
   let aPad = Pads ();
   let aSpec: [(usize, [f32; 3], BURST, f64); 16] =
   [
      (1, [1.00, 0.84, 0.28], BURST::Peony,     40.2),
      (0, [1.00, 0.22, 0.28], BURST::Willow,    39.4),
      (2, [0.28, 0.86, 1.00], BURST::Ring,      39.8),
      (3, [0.55, 1.00, 0.38], BURST::Peony,     41.0),
      (4, [0.86, 0.42, 1.00], BURST::Crossette, 40.0),
      (1, [1.00, 0.55, 0.18], BURST::Willow,    39.6),
      (2, [1.00, 0.92, 0.70], BURST::Peony,     41.4),
      (0, [0.30, 0.62, 1.00], BURST::Ring,      39.5),
      (4, [1.00, 0.30, 0.62], BURST::Peony,     40.6),
      (3, [0.40, 1.00, 0.86], BURST::Crossette, 39.2),
      (1, [1.00, 0.18, 0.18], BURST::Willow,    40.8),
      (2, [0.98, 0.78, 0.22], BURST::Ring,      40.1),
      (0, [0.72, 0.40, 1.00], BURST::Peony,     39.9),
      (4, [0.35, 1.00, 0.55], BURST::Willow,    40.4),
      (3, [1.00, 0.48, 0.22], BURST::Crossette, 39.7),
      (1, [0.95, 0.95, 1.00], BURST::Peony,     41.6),
   ];

   aSpec.iter ().enumerate ().map (|(nI, pSpec)| SHOT
   {
      dWait:  if nI == 0 { 0.45 } else { dInterval },
      aPad:   aPad[pSpec.0],
      rgb:    pSpec.1,
      eBurst: pSpec.2,
      dLift:  pSpec.3,
   }).collect ()
}

fn Launch (pApp: &mut APP, pShot: &SHOT)
{
   let dJitterX = Rand_Range (pApp, -0.8, 0.8);
   let dJitterY = Rand_Range (pApp, -0.8, 0.8);
   let aPos = [pShot.aPad[0] + dJitterX, pShot.aPad[1] + dJitterY, 0.4];
   let dBurstZ = BURST_Z * Rand_Range (pApp, 0.90, 1.10);

   pApp.aShell.push (SHELL
   {
      aPos,
      aPrev:  aPos,
      aVel:   [dJitterX * 0.15, dJitterY * 0.15, pShot.dLift],
      aPad:   pShot.aPad,
      rgb:    pShot.rgb,
      eBurst: pShot.eBurst,
      dBurstZ,
      dFuse:  8.0,
      dAge:   0.0,
      bBurst: false,
      aSpark: Vec::new (),
      pLight: None,
      dLightScale: 0.0,
      nFlash: 0,
   });
}

fn Rgb_Word (rgb: [f32; 3]) -> u32
{
   let nR = (rgb[0].clamp (0.0, 1.0) * 255.0).round () as u32;
   let nG = (rgb[1].clamp (0.0, 1.0) * 255.0).round () as u32;
   let nB = (rgb[2].clamp (0.0, 1.0) * 255.0).round () as u32;

   (nR << 16) | (nG << 8) | nB
}

fn Open_Burst_Light (pHost: &HOST, pRoot: &NODE, aPos: [f64; 3], rgb: [f32; 3]) -> Option<NODE>
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Light ();

   pObject.Parent (pRoot.Class (), pRoot.ObjectIx ())
          .Name ("Burst")
          .Type (LIGHT_POINT)
          .Position (aPos[0], aPos[1], aPos[2])
          .Rotation (0.0, 0.0, 0.0, 1.0)
          .Scale (Flash_Scale ())
          .Properties_Light (0.0, 0.0, Rgb_Word (rgb), LIGHT_PEAK);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if pNode.IsValid () { Some (pNode) } else { None }
}

fn Close_Burst_Light (pHost: &HOST, pShell: &mut SHELL)
{
   if let Some (pLight) = pShell.pLight.take ()
   {
      pHost.Fabric ().Node_Close (pLight);
   }

   pShell.dLightScale = 0.0;
}

fn Flash_Scale () -> f64
{
   LIGHT_FLASH_M / (LIGHT_PEAK as f64).sqrt ()
}

// A 200 m flash lasts the burst frame and one more tick. After that,
// intensity follows scale squared, so sqrt(fade) fades the light with the burst.
fn Fade_Burst_Light (pShell: &mut SHELL)
{
   let Some (pLight) = pShell.pLight else { return };
   let mut fFade = 0.0f32;

   for pSpark in &pShell.aSpark
   {
      fFade = fFade.max (Fade (pSpark.dAge, pSpark.dLife));
   }

   let dScale = if pShell.nFlash > 0
   {
      pShell.nFlash -= 1;
      Flash_Scale ()
   }
   else
   {
      (fFade as f64).max (0.0).sqrt ()
   };

   if (dScale - pShell.dLightScale).abs () >= LIGHT_SCALE_EPS
   {
      pLight.Scale (dScale);
      pShell.dLightScale = dScale;
   }
}

fn Dir_Sphere (nI: usize, nN: usize, dTwist: f64) -> [f64; 3]
{
   let dY = 1.0 - (nI as f64 + 0.5) * 2.0 / nN as f64;
   let dR = (1.0 - dY * dY).max (0.0).sqrt ();
   let dT = nI as f64 * 2.399963229728653 + dTwist;

   [dR * dT.cos (), dR * dT.sin (), dY]
}

// Upper sparks fly 50% farther out, so the crown of the burst opens wider.
fn Spread_Top (aDir: [f64; 3], dSpeed: f64) -> f64
{
   if aDir[2] > 0.0 { dSpeed * 1.5 } else { dSpeed }
}

fn Burst (pHost: &HOST, pApp: &mut APP, pShell: &mut SHELL)
{
   let nN = pApp.nSparks.max (16) as usize;
   let dTwist = Rand (pApp) * 6.283185307179586;

   pShell.bBurst = true;
   pShell.aSpark.clear ();

   match pShell.eBurst
   {
      BURST::Peony =>
      {
         for nI in 0..nN
         {
            let aDir = Dir_Sphere (nI, nN, dTwist);
            let dSpeed = Spread_Top (aDir, Rand_Range (pApp, 7.2, 9.6));
            Spawn_Spark (pApp, pShell, aDir, dSpeed, 3.4, 0.28, pShell.rgb);
         }
      }
      BURST::Willow =>
      {
         let rgbTip = [
            (pShell.rgb[0] * 0.55 + 0.45).min (1.0),
            (pShell.rgb[1] * 0.45 + 0.28).min (1.0),
            (pShell.rgb[2] * 0.25).min (1.0),
         ];

         for nI in 0..nN
         {
            let mut aDir = Dir_Sphere (nI, nN, dTwist);
            aDir[2] = aDir[2] * 0.45 + 0.35;
            let dLen = (aDir[0] * aDir[0] + aDir[1] * aDir[1] + aDir[2] * aDir[2]).sqrt ().max (0.001);
            aDir[0] /= dLen;
            aDir[1] /= dLen;
            aDir[2] /= dLen;
            let dSpeed = Spread_Top (aDir, Rand_Range (pApp, 4.4, 6.2));
            let rgb = if nI % 3 == 0 { rgbTip } else { pShell.rgb };
            Spawn_Spark (pApp, pShell, aDir, dSpeed, 5.2, 0.42, rgb);
         }
      }
      BURST::Ring =>
      {
         for nI in 0..nN
         {
            let dT = nI as f64 * 6.283185307179586 / nN as f64 + dTwist;
            let dTilt = Rand_Range (pApp, -0.12, 0.12);
            let aDir = [dT.cos (), dT.sin (), dTilt];
            let dSpeed = Rand_Range (pApp, 7.6, 9.2) * 1.5;
            Spawn_Spark (pApp, pShell, aDir, dSpeed, 3.6, 0.26, pShell.rgb);
         }
      }
      BURST::Crossette =>
      {
         let nArm = 8;
         for nI in 0..nArm
         {
            let dT = nI as f64 * 6.283185307179586 / nArm as f64 + dTwist;
            let aDir = [dT.cos (), dT.sin (), 0.18];
            Spawn_Spark (pApp, pShell, aDir, 10.5 * 1.5, 2.8, 0.18, pShell.rgb);
         }

         for nI in 0..(nN / 2)
         {
            let aDir = Dir_Sphere (nI, nN / 2, dTwist + 0.7);
            let dSpeed = Spread_Top (aDir, Rand_Range (pApp, 4.8, 6.4));
            Spawn_Spark (pApp, pShell, aDir, dSpeed, 2.6, 0.32, [1.0, 0.95, 0.82]);
         }
      }
   }

   if let Some (pRoot) = pApp.pRoot
   {
      pShell.pLight = Open_Burst_Light (pHost, &pRoot, pShell.aPos, pShell.rgb);
      pShell.dLightScale = Flash_Scale ();
      pShell.nFlash = LIGHT_FLASH_FRAMES;
   }
}

fn Spawn_Spark (pApp: &mut APP, pShell: &mut SHELL, aDir: [f64; 3], dSpeed: f64, dLife: f64, dDrag: f64, rgb: [f32; 3])
{
   let dJ = Rand_Range (pApp, 0.92, 1.08);
   let nArm = 4 + (Rand (pApp) * 5.0).floor () as u8;
   let dTwist = Rand (pApp) * 6.283185307179586;
   pShell.aSpark.push (SPARK
   {
      aPos:  pShell.aPos,
      aPrev: pShell.aPos,
      aVel:  [aDir[0] * dSpeed * dJ, aDir[1] * dSpeed * dJ, aDir[2] * dSpeed * dJ + pShell.aVel[2] * 0.08],
      rgb,
      dLife: dLife * Rand_Range (pApp, 0.88, 1.12),
      dAge:  0.0,
      dDrag,
      nArm:  nArm.clamp (4, 8),
      dTwist,
   });
}

fn Integrate (aPos: &mut [f64; 3], aVel: &mut [f64; 3], dDrag: f64, dDt: f64)
{
   aVel[0] *= 1.0 - dDrag * dDt;
   aVel[1] *= 1.0 - dDrag * dDt;
   aVel[2] = aVel[2] * (1.0 - dDrag * dDt) + GRAVITY * dDt;
   aPos[0] += aVel[0] * dDt;
   aPos[1] += aVel[1] * dDt;
   aPos[2] += aVel[2] * dDt;
}

fn Step (pHost: &HOST, pApp: &mut APP, dDt: f64)
{
   pApp.dClock += dDt;
   pApp.dLaunch -= dDt;

   if pApp.dLaunch <= 0.0
   {
      if (pApp.aShell.len () as i32) < pApp.nMaxLive
      {
         if pApp.nShot >= pApp.aShot.len ()
         {
            pApp.nShot = 0;
         }

         let pShot = pApp.aShot[pApp.nShot];
         Launch (pApp, &pShot);
         pApp.nShot += 1;

         if pApp.nShot >= pApp.aShot.len ()
         {
            pApp.dLaunch = pApp.dInterval + 0.9;
         }
         else
         {
            pApp.dLaunch = pApp.aShot[pApp.nShot].dWait.max (0.2);
         }
      }
      else
      {
         pApp.dLaunch = 0.0;
      }
   }

   let mut aKeep = Vec::with_capacity (pApp.aShell.len ());

   while let Some (mut pShell) = pApp.aShell.pop ()
   {
      pShell.aPrev = pShell.aPos;
      pShell.dAge += dDt;

      if !pShell.bBurst
      {
         Integrate (&mut pShell.aPos, &mut pShell.aVel, 0.08, dDt);

         if pShell.aPos[2] >= pShell.dBurstZ || pShell.dAge >= pShell.dFuse || pShell.aVel[2] < 0.6
         {
            Burst (pHost, pApp, &mut pShell);
         }

         aKeep.push (pShell);
         continue;
      }

      let mut aLive = Vec::with_capacity (pShell.aSpark.len ());

      for mut pSpark in pShell.aSpark.drain (..)
      {
         pSpark.aPrev = pSpark.aPos;
         pSpark.dAge += dDt;
         Integrate (&mut pSpark.aPos, &mut pSpark.aVel, pSpark.dDrag.max (DRAG * 0.5), dDt);

         if pSpark.dAge < pSpark.dLife && pSpark.aPos[2] > GROUND_Z
         {
            aLive.push (pSpark);
         }
      }

      pShell.aSpark = aLive;

      if !pShell.aSpark.is_empty ()
      {
         Fade_Burst_Light (&mut pShell);
         aKeep.push (pShell);
      }
      else
      {
         Close_Burst_Light (pHost, &mut pShell);
      }
   }

   pApp.aShell = aKeep;
}

fn Fade (dAge: f64, dLife: f64) -> f32
{
   let dT = (dAge / dLife.max (0.001)).clamp (0.0, 1.0);
   ((1.0 - dT) * (1.0 - dT * 0.35)) as f32
}

fn Tint (rgb: [f32; 3], fFade: f32) -> [f32; 3]
{
   [rgb[0] * fFade, rgb[1] * fFade, rgb[2] * fFade]
}

fn Star_Size (dAge: f64, dLife: f64, fFade: f32) -> f64
{
   let dLife = dLife.max (0.001);
   let dT = (dAge / dLife).clamp (0.0, 1.0);
   let dPeak = 0.30;
   let dGrow = (dT / dPeak).min (1.0);
   let dGrow = dGrow * dGrow * (3.0 - 2.0 * dGrow);
   let dMax = 2.05;
   let dMin = 0.18;
   let dBody = dMin + (dMax - dMin) * dGrow;

   if dT <= dPeak
   {
      dBody
   }
   else
   {
      let fPeak = Fade (dPeak * dLife, dLife).max (0.08);
      dBody * (fFade / fPeak).clamp (0.08, 1.0) as f64
   }
}

fn Draw_Star (pLines: &mut LINES, pSpark: &SPARK, rgb: [f32; 3], fFade: f32)
{
   let nArm = pSpark.nArm.clamp (4, 8) as usize;
   let dArm = Star_Size (pSpark.dAge, pSpark.dLife, fFade);
   let rgbTip = Tint (rgb, 0.35);

   for nI in 0..nArm
   {
      let dA = pSpark.dTwist + nI as f64 * 6.283185307179586 / nArm as f64;
      let aTip = [
         pSpark.aPos[0],
         pSpark.aPos[1] + dA.cos () * dArm,
         pSpark.aPos[2] + dA.sin () * dArm,
      ];
      pLines.Seg (pSpark.aPos, aTip, rgb, rgbTip, fFade, fFade * 0.45);
   }
}

fn Draw_Show (pApp: &APP) -> Vec<u8>
{
   let mut pLines = LINES::New ();

   for pShell in &pApp.aShell
   {
      if !pShell.bBurst
      {
         let rgbHead = [1.0, 0.92, 0.62];
         let dTail = (pShell.aPos[2] - 8.0).max (0.4);
         pLines.Seg ([pShell.aPos[0], pShell.aPos[1], dTail], pShell.aPos, Tint (pShell.rgb, 0.25), rgbHead, 0.35, 1.0);
         continue;
      }

      for pSpark in &pShell.aSpark
      {
         let fFade = Fade (pSpark.dAge, pSpark.dLife);
         let rgbNow = Tint (pSpark.rgb, fFade);
         let rgbPrev = Tint (pSpark.rgb, (fFade * 0.35).max (0.04));
         let dSpeed = (pSpark.aVel[0] * pSpark.aVel[0] + pSpark.aVel[1] * pSpark.aVel[1] + pSpark.aVel[2] * pSpark.aVel[2]).sqrt ();
         let dTrail = (1.1 + dSpeed * 0.16).min (4.2);
         let dInv = if dSpeed > 0.05 { dTrail / dSpeed } else { 0.0 };
         let aTail = [
            pSpark.aPos[0] - pSpark.aVel[0] * dInv,
            pSpark.aPos[1] - pSpark.aVel[1] * dInv,
            pSpark.aPos[2] - pSpark.aVel[2] * dInv,
         ];

         pLines.Seg (aTail, pSpark.aPos, rgbPrev, rgbNow, fFade * 0.25, fFade);

         Draw_Star (&mut pLines, pSpark, rgbNow, fFade);
      }
   }

   pLines.Pack ()
}

fn Tick (pHost: &HOST)
{
   let pApp = App ();
   let nNow = pHost.Performance ().Now ();
   let mut dDt = if pApp.nNow == 0 { TICK_MS as f64 / 1000.0 } else { (nNow - pApp.nNow) as f64 / 10_000_000.0 };
   pApp.nNow = nNow;

   if dDt <= 0.0
   {
      dDt = TICK_MS as f64 / 1000.0;
   }

   if dDt > 0.05
   {
      dDt = 0.05;
   }

   Step (pHost, pApp, dDt);

   if let Some (pShow) = pApp.pShow.as_ref ()
   {
      let aByte = Draw_Show (pApp);

      if aByte.is_empty ()
      {
         pShow.Scale (0.0);
      }
      else
      {
         pShow.Scale (1.0);
         if !Attach (pShow, &aByte)
         {
            pHost.Console ().Error ("fireworks: burst mesh was not accepted");
         }
      }
   }
}

impl INSTANCE for FIREWORKS
{
   fn Open (pHost: &HOST)
   {
      let pApp = App ();

      pApp.nSparks   = Whole (pHost, "Show.nSparks", DEFAULT_SPARKS).clamp (16, 96);
      pApp.nMaxLive  = Whole (pHost, "Show.nMaxLive", DEFAULT_MAX_LIVE).clamp (1, 10);
      pApp.dInterval = Number (pHost, "Show.dInterval", DEFAULT_INTERVAL).clamp (0.35, 4.0);
      pApp.aShot     = Shot_List (pApp.dInterval);
      pApp.aShell.clear ();
      pApp.nShot     = 0;
      pApp.dLaunch   = 0.2;
      pApp.dClock    = 0.0;
      pApp.nNow      = 0;
      pApp.nSeed     = 0xC0FFEE;

      let mut pRootObject = SNEEZE_ABI_MAPOBJECT::Physical ();
      pRootObject.Name ("Fireworks").Bound (90.0, 90.0, 130.0);

      let pRoot = pHost.Fabric ().Node_Root (&pRootObject);

      if !pRoot.IsValid ()
      {
         pHost.Console ().Error ("fireworks: root create failed");
         return;
      }

      pApp.pRoot = Some (pRoot);

      pApp.pShow = Open_Mesh (pHost, &pRoot, "Show", &Placeholder_Glb (), [90.0, 90.0, 130.0]);

      if let Some (pShow) = pApp.pShow.as_ref ()
      {
         pShow.Scale (0.0);
      }
      else
      {
         pHost.Console ().Error ("fireworks: show mesh failed");
      }

      pApp.twTimer = pHost.Timer ().Interval (TICK_MS, eSNEEZE_ABI_TIMER_UNIT::kSNEEZE_ABI_TIMER_UNIT_MS, 0);

      if pApp.twTimer == 0
      {
         pHost.Console ().Error ("fireworks: timer was not armed");
      }

      pHost.Console ().Log (&format! (
         "fireworks: sequence ready, {} sparks, {} live shells, {:.2}s gap",
         pApp.nSparks, pApp.nMaxLive, pApp.dInterval
      ));
   }

   fn Timer (pHost: &HOST, twTimerIx: u64, _qwParam: u64)
   {
      if twTimerIx == App ().twTimer
      {
         Tick (pHost);
      }
   }

   fn Close (pHost: &HOST)
   {
      let pApp = App ();

      if pApp.twTimer != 0
      {
         pHost.Timer ().Clear (pApp.twTimer);
      }

      pApp.twTimer = 0;

      for pShell in &mut pApp.aShell
      {
         Close_Burst_Light (pHost, pShell);
      }

      pApp.pRoot = None;
      pApp.pShow = None;
      pApp.aShell.clear ();
      pApp.aShot.clear ();
   }
}

sneeze::instance! (FIREWORKS);
