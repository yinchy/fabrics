// Copyright 2026 Metaversal Corporation
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// Build the wasm executable (run from this crate's directory):
//    cargo build --target wasm32-unknown-unknown --release --target-dir target
// Output: target/wasm32-unknown-unknown/release/inject.wasm
// Always pass --target-dir target; otherwise a CARGO_TARGET_DIR set in the shell
// can redirect the output elsewhere.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

// ---------------------------------------------------------------------------
// Map-root injector
//
// RP1_Map_Earth.wasm connects the map service, which owns the planet tree.
// This module never becomes the fabric root. It waits until the map root
// named by Services.Map (wClass + twObjectIx) is live, then opens a
// subtype-255 child whose resource is Data.Inject.sReference.
// NODE::Initialize sees subtype 255 and spawns that fabric in the root frame.
//
// Earth is terrestrial class 72, object 1. Mars is terrestrial class 72,
// object 3. When twGateIx / aGateIx is set, the child is opened only once
// Sneeze's terrestrial proximity streamer has opened those local map tiles
// (and closed again when the primary gate tile unloads), which works whether
// the planet fabric is standalone or attached inside a solar-system fabric.
// When no gate tile is set, optional dRadius / dRadius_Close gate on the
// viewport camera distance in standalone planet frames.
//
// Fabric Data.Inject fields:
//    sReference     fabric URL to spawn (default 01-basic.json)
//    twObjectIx     optional parent index; 0 means Services.Map.twObjectIx
//    twGateIx       optional terrestrial tile index that must be live to open
//    aGateIx        optional list of tile indices; all open, first keeps open
//    Position       local metres under the map root
//    Scale          local scale axes
//    dRadius        optional camera distance in metres (when no gate tile)
//    dRadius_Close  camera distance in metres that closes it (default 1.25 x dRadius)
//    sReference_Cut optional second fabric (holding only a Cut) opened at the
//                   same position once sReference has been open nCut_Delay_ms,
//                   so the terrain is not clipped before the replacement
//                   geometry has streamed in. Closed together with sReference.
//    nCut_Delay_ms  delay before sReference_Cut opens (default 8000)
// ---------------------------------------------------------------------------

use nanoserde::DeJson;
use sneeze::*;

#[link(wasm_import_module = "Sneeze")]
extern "C"
{
   fn Call (nOffset: i32, nSize: i32) -> i64;
}

const TYPE_VIEWPORT: u16 = 5;
const METHOD_VIEWPORT_POSITION_GET: u16 = 1;
const TYPE_NODE: u16 = 8;
const METHOD_POSITION_GET: u16 = 10;
const METHOD_NAME_GET: u16 = 15;

const CLASS_TERRESTRIAL: u16 = 72;
const SUBTYPE_ATTACH: u8 = 255;
const TICK_MS: i32 = 250;
const TIMER_PARAM: u64 = 1;

const DEFAULT_REFERENCE: &str = "https://raw.githubusercontent.com/MetaversalCorp/start-fabric/refs/heads/main/01-basic.json";
const DEFAULT_RADIUS: f64 = 50000.0;
const DEFAULT_CLOSE_FACTOR: f64 = 1.25;
const DEFAULT_CUT_DELAY_MS: u32 = 8000;

#[derive(DeJson)]
struct INJECT_DATA
{
   sReference:    Option<String>,
   sReference_Cut: Option<String>,
   nCut_Delay_ms: Option<u32>,
   twObjectIx:    Option<u64>,
   twGateIx:      Option<u64>,
   aGateIx:       Option<Vec<u64>>,
   Position:      Option<Vec<f64>>,
   Scale:         Option<Vec<f64>>,
   dRadius:       Option<f64>,
   dRadius_Close: Option<f64>,
}

#[derive(DeJson)]
struct MAP_DATA
{
   wClass:     Option<u16>,
   twObjectIx: Option<u64>,
}

struct STATE
{
   twFabricIx:    u64,
   twTimerIx:     u64,
   wClass:        u16,
   sReference:    String,
   twObjectIx:    u64,
   aGateIx:       Vec<u64>,
   d3Position:    [f64; 3],
   d3Scale:       [f64; 3],
   dRadius:       f64,
   dRadius_Close: f64,
   qwParent:      u64,
   qwInjected:    u64,
   pInjected:     Option<NODE>,
   sReference_Cut: String,
   nCut_Delay:    u32,
   nCut_Tick:     u32,
   qwCut:         u64,
   pCut:          Option<NODE>,
   bLogged_Wait:  bool,
   bLogged_Far:   bool,
}

static mut STATE_STORE: Vec<STATE> = Vec::new ();

fn States () -> &'static mut Vec<STATE>
{
   unsafe { &mut *core::ptr::addr_of_mut! (STATE_STORE) }
}

fn Compose (wClass: u16, twObjectIx: u64) -> u64
{
   SNEEZE_OBJECTIX_COMPOSE (wClass, twObjectIx)
}

fn Packet_Send (aPacket: &mut [u8]) -> i64
{
   let nSize = (aPacket.len () - 8) as u32;

   aPacket[4..8].copy_from_slice (&nSize.to_le_bytes ());

   unsafe { Call (aPacket.as_ptr () as i32, aPacket.len () as i32) }
}

fn Node_Text (qwComposed: u64, wMethod: u16) -> String
{
   let mut sResult = String::new ();
   let mut aByte = vec![0u8; 256];
   let mut aPacket = Vec::with_capacity (32);

   aPacket.extend_from_slice (&TYPE_NODE.to_le_bytes ());
   aPacket.extend_from_slice (&wMethod.to_le_bytes ());
   aPacket.extend_from_slice (&0u32.to_le_bytes ());
   aPacket.extend_from_slice (&qwComposed.to_le_bytes ());
   aPacket.extend_from_slice (&(aByte.as_mut_ptr () as u32 as i32).to_le_bytes ());
   aPacket.extend_from_slice (&(aByte.len () as i32).to_le_bytes ());

   let mut nProbe = Packet_Send (&mut aPacket);

   if nProbe > 0
   {
      let mut nSizeNeeded = nProbe as usize;
      let mut bValid = true;

      if nSizeNeeded > aByte.len ()
      {
         aByte = vec![0u8; nSizeNeeded];
         aPacket.truncate (8);
         aPacket.extend_from_slice (&qwComposed.to_le_bytes ());
         aPacket.extend_from_slice (&(aByte.as_mut_ptr () as u32 as i32).to_le_bytes ());
         aPacket.extend_from_slice (&(aByte.len () as i32).to_le_bytes ());
         nProbe = Packet_Send (&mut aPacket);

         if nProbe > 0
         {
            nSizeNeeded = nProbe as usize;
         }
         else
         {
            bValid = false;
         }
      }

      if bValid
      {
         let nCount = if nSizeNeeded < aByte.len () { nSizeNeeded } else { aByte.len () };

         aByte.truncate (nCount);
         if let Ok (sText) = String::from_utf8 (aByte)
         {
            sResult = sText;
         }
      }
   }

   sResult
}

fn Node_Name (qwComposed: u64) -> String
{
   Node_Text (qwComposed, METHOD_NAME_GET)
}

fn Node_Live (qwComposed: u64) -> bool
{
   qwComposed != 0  &&  qwComposed != SNEEZE_OBJECTIX_ERROR  &&  !Node_Name (qwComposed).is_empty ()
}

fn Node_Position (qwComposed: u64) -> Option<(f64, f64, f64)>
{
   let mut pResult = None;
   let mut aByte = [0u8; 24];
   let mut aPacket = Vec::with_capacity (32);

   aPacket.extend_from_slice (&TYPE_NODE.to_le_bytes ());
   aPacket.extend_from_slice (&METHOD_POSITION_GET.to_le_bytes ());
   aPacket.extend_from_slice (&0u32.to_le_bytes ());
   aPacket.extend_from_slice (&qwComposed.to_le_bytes ());
   aPacket.extend_from_slice (&(aByte.as_mut_ptr () as u32 as i32).to_le_bytes ());
   aPacket.extend_from_slice (&(aByte.len () as i32).to_le_bytes ());

   if Packet_Send (&mut aPacket) == 24
   {
      let mut aValue = [0f64; 3];

      for i in 0..3
      {
         let mut aWord = [0u8; 8];

         aWord.copy_from_slice (&aByte[i * 8..i * 8 + 8]);
         aValue[i] = f64::from_le_bytes (aWord);
      }

      pResult = Some ((aValue[0], aValue[1], aValue[2]));
   }

   pResult
}

fn Camera_Position (twFabricIx: u64) -> Option<(f64, f64, f64)>
{
   let mut pResult = None;
   let mut aByte = [0u8; 24];
   let mut aPacket = Vec::with_capacity (32);

   aPacket.extend_from_slice (&TYPE_VIEWPORT.to_le_bytes ());
   aPacket.extend_from_slice (&METHOD_VIEWPORT_POSITION_GET.to_le_bytes ());
   aPacket.extend_from_slice (&0u32.to_le_bytes ());
   aPacket.extend_from_slice (&twFabricIx.to_le_bytes ());
   aPacket.extend_from_slice (&(aByte.as_mut_ptr () as u32 as i32).to_le_bytes ());
   aPacket.extend_from_slice (&(aByte.len () as i32).to_le_bytes ());

   if Packet_Send (&mut aPacket) == 24
   {
      let mut aValue = [0f64; 3];

      for i in 0..3
      {
         let mut aWord = [0u8; 8];

         aWord.copy_from_slice (&aByte[i * 8..i * 8 + 8]);
         aValue[i] = f64::from_le_bytes (aWord);
      }

      pResult = Some ((aValue[0], aValue[1], aValue[2]));
   }

   pResult
}

fn Json_Text (sRaw: &str) -> String
{
   let sTrim = sRaw.trim ();

   if sTrim.starts_with ('"')
   {
      sTrim.trim_matches ('"').to_string ()
   }
   else
   {
      sTrim.to_string ()
   }
}

fn Axis3 (aValue: &Option<Vec<f64>>, dDefault: f64) -> [f64; 3]
{
   let mut d3 = [dDefault, dDefault, dDefault];

   if let Some (aItem) = aValue
   {
      if aItem.len () >= 3
      {
         d3[0] = aItem[0];
         d3[1] = aItem[1];
         d3[2] = aItem[2];
      }
   }

   d3
}

fn Parent_Find (pState: &STATE) -> u64
{
   let mut qwFound = 0;

   if pState.twObjectIx != 0
   {
      let qwComposed = Compose (pState.wClass, pState.twObjectIx);

      if Node_Live (qwComposed)
      {
         qwFound = qwComposed;
      }
   }

   qwFound
}

fn Attach_Open (pHost: &HOST, pState: &STATE, sName: &str, sReference: &str) -> Option<NODE>
{
   let mut pResult = None;
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Name (sName)
          .Parent (pState.wClass, SNEEZE_OBJECTIX_INDEX (pState.qwParent))
          .Subtype (SUBTYPE_ATTACH)
          .Reference (sReference)
          .Position (pState.d3Position[0], pState.d3Position[1], pState.d3Position[2])
          .Scale_Axes (pState.d3Scale[0], pState.d3Scale[1], pState.d3Scale[2])
          .Bound (1.0, 1.0, 1.0);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if pNode.IsValid ()
   {
      pHost.Console ().Log (&format! ("Inject WASM: opened {} under object {} ({})", sReference, SNEEZE_OBJECTIX_INDEX (pState.qwParent), pState.qwParent));
      pResult = Some (pNode);
   }

   pResult
}

fn Inject_Open (pHost: &HOST, pState: &mut STATE) -> bool
{
   let mut bOpened = false;

   if let Some (pNode) = Attach_Open (pHost, pState, "Cutout", &pState.sReference)
   {
      pState.qwInjected = pNode.Composed ();
      pState.pInjected = Some (pNode);
      pState.nCut_Tick = 0;
      bOpened = true;
   }

   bOpened
}

fn Cut_Open (pHost: &HOST, pState: &mut STATE)
{
   if let Some (pNode) = Attach_Open (pHost, pState, "Cut", &pState.sReference_Cut)
   {
      pState.qwCut = pNode.Composed ();
      pState.pCut = Some (pNode);
   }
}

fn Cut_Close (pHost: &HOST, pState: &mut STATE)
{
   if let Some (pNode) = pState.pCut
   {
      pHost.Fabric ().Node_Close (pNode);
      pHost.Console ().Log (&format! ("Inject WASM: closed {}", pState.sReference_Cut));
   }

   pState.qwCut = 0;
   pState.pCut = None;
   pState.nCut_Tick = 0;
}

fn Inject_Close (pHost: &HOST, pState: &mut STATE)
{
   Cut_Close (pHost, pState);

   if let Some (pNode) = pState.pInjected
   {
      pHost.Fabric ().Node_Close (pNode);
      pHost.Console ().Log (&format! ("Inject WASM: closed {}", pState.sReference));
   }

   pState.qwInjected = 0;
   pState.pInjected = None;
}

fn Cut_Tick (pHost: &HOST, pState: &mut STATE)
{
   if pState.qwCut != 0  &&  !Node_Live (pState.qwCut)
   {
      pState.qwCut = 0;
      pState.pCut = None;
   }

   if pState.qwInjected == 0
   {
      if pState.qwCut != 0
      {
         Cut_Close (pHost, pState);
      }

      pState.nCut_Tick = 0;
   }
   else if !pState.sReference_Cut.is_empty ()  &&  pState.qwCut == 0  &&  pState.qwParent != 0
   {
      if pState.nCut_Tick >= pState.nCut_Delay
      {
         Cut_Open (pHost, pState);
      }
      else
      {
         pState.nCut_Tick += 1;
      }
   }
}

fn Camera_Distance (pHost: &HOST, pState: &STATE) -> Option<f64>
{
   let mut pResult = None;

   if let (Some ((dCamX, dCamY, dCamZ)), Some ((dX, dY, dZ))) = (Camera_Position (pHost.Index ()), Node_Position (pState.qwParent))
   {
      let dDX = dCamX - (dX + pState.d3Position[0]);
      let dDY = dCamY - (dY + pState.d3Position[1]);
      let dDZ = dCamZ - (dZ + pState.d3Position[2]);

      pResult = Some ((dDX * dDX + dDY * dDY + dDZ * dDZ).sqrt ());
   }

   pResult
}

fn Gate_Missing (pState: &STATE) -> Option<u64>
{
   let mut pMissing = None;

   for &twGateIx in &pState.aGateIx
   {
      if !Node_Live (Compose (pState.wClass, twGateIx))
      {
         pMissing = Some (twGateIx);
         break;
      }
   }

   pMissing
}

fn Tick (pHost: &HOST, pState: &mut STATE)
{
   if pState.qwInjected != 0  &&  !Node_Live (pState.qwInjected)
   {
      pState.qwInjected = 0;
      pState.pInjected = None;
   }

   if pState.qwParent == 0  ||  !Node_Live (pState.qwParent)
   {
      pState.qwParent = Parent_Find (pState);

      if pState.qwParent != 0
      {
         let sName = Node_Name (pState.qwParent);

         if let Some ((dX, dY, dZ)) = Node_Position (pState.qwParent)
         {
            pHost.Console ().Log (&format! ("Inject WASM: found {} at object {} position [{}, {}, {}]", sName, SNEEZE_OBJECTIX_INDEX (pState.qwParent), dX, dY, dZ));
         }
         else
         {
            pHost.Console ().Log (&format! ("Inject WASM: found {} at object {}", sName, SNEEZE_OBJECTIX_INDEX (pState.qwParent)));
         }

         pState.bLogged_Wait = false;
      }
      else if !pState.bLogged_Wait
      {
         pHost.Console ().Log (&format! ("Inject WASM: waiting for map root class {} object {}", pState.wClass, pState.twObjectIx));
         pState.bLogged_Wait = true;
      }
   }

   if pState.qwParent != 0
   {
      if !pState.aGateIx.is_empty ()
      {
         if pState.qwInjected == 0
         {
            if let Some (twMissing) = Gate_Missing (pState)
            {
               if !pState.bLogged_Far
               {
                  pHost.Console ().Log (&format! ("Inject WASM: waiting for gate tile class {} object {} for {}", pState.wClass, twMissing, pState.sReference));
                  pState.bLogged_Far = true;
               }
            }
            else
            {
               pHost.Console ().Log (&format! ("Inject WASM: gate tile(s) live for {}", pState.sReference));
               Inject_Open (pHost, pState);
               pState.bLogged_Far = false;
            }
         }
         else if !Node_Live (Compose (pState.wClass, pState.aGateIx[0]))
         {
            pHost.Console ().Log (&format! ("Inject WASM: gate tile {} unloaded, closing {}", pState.aGateIx[0], pState.sReference));
            Inject_Close (pHost, pState);
         }
      }
      else if pState.dRadius > 0.0
      {
         if let Some (dDistance) = Camera_Distance (pHost, pState)
         {
            if pState.qwInjected == 0
            {
               if dDistance <= pState.dRadius
               {
                  pHost.Console ().Log (&format! ("Inject WASM: camera {:.0} m from {}, within {:.0} m", dDistance, pState.sReference, pState.dRadius));
                  Inject_Open (pHost, pState);
                  pState.bLogged_Far = false;
               }
               else if !pState.bLogged_Far
               {
                  pHost.Console ().Log (&format! ("Inject WASM: camera {:.0} m from {}, waiting for {:.0} m", dDistance, pState.sReference, pState.dRadius));
                  pState.bLogged_Far = true;
               }
            }
            else if dDistance > pState.dRadius_Close
            {
               pHost.Console ().Log (&format! ("Inject WASM: camera {:.0} m from {}, beyond {:.0} m", dDistance, pState.sReference, pState.dRadius_Close));
               Inject_Close (pHost, pState);
            }
         }
      }
      else if pState.qwInjected == 0
      {
         Inject_Open (pHost, pState);
      }
   }

   Cut_Tick (pHost, pState);
}

fn State_Find (twFabricIx: u64) -> Option<&'static mut STATE>
{
   let mut pResult = None;

   for pState in States ().iter_mut ()
   {
      if pState.twFabricIx == twFabricIx
      {
         pResult = Some (pState);
         break;
      }
   }

   pResult
}

struct INJECT;

impl INSTANCE for INJECT
{
   fn Open (pHost: &HOST)
   {
      let mut sReference = DEFAULT_REFERENCE.to_string ();
      let mut sReference_Cut = String::new ();
      let mut nCut_Delay_ms = DEFAULT_CUT_DELAY_MS;
      let mut twObjectIx = 0u64;
      let mut aGateIx: Vec<u64> = Vec::new ();
      let mut d3Position = [0.0, 0.0, 0.0];
      let mut d3Scale = [1.0, 1.0, 1.0];
      let mut dRadius = 0.0;
      let mut dRadius_Close = 0.0;
      let mut bRadius_Set = false;
      let mut wClass = CLASS_TERRESTRIAL;

      pHost.Console ().Log (&format! ("Inject WASM: Open (twFabricIx={})", pHost.Index ()));

      if let Some (sJson) = pHost.Services ().Get ("Map")
      {
         if let Ok (pMap) = MAP_DATA::deserialize_json (&sJson)
         {
            if let Some (wClass_Map) = pMap.wClass
            {
               if wClass_Map != 0
               {
                  wClass = wClass_Map;
               }
            }

            if let Some (twValue) = pMap.twObjectIx
            {
               twObjectIx = twValue;
            }
         }
      }

      if let Some (sJson) = pHost.Data ().Get ("Inject")
      {
         if let Ok (pInject) = INJECT_DATA::deserialize_json (&sJson)
         {
            if let Some (sValue) = pInject.sReference
            {
               if !sValue.is_empty ()
               {
                  sReference = Json_Text (&sValue);
               }
            }

            if let Some (sValue) = pInject.sReference_Cut
            {
               sReference_Cut = Json_Text (&sValue);
            }

            if let Some (nValue) = pInject.nCut_Delay_ms
            {
               nCut_Delay_ms = nValue;
            }

            if let Some (twValue) = pInject.twObjectIx
            {
               if twValue != 0
               {
                  twObjectIx = twValue;
               }
            }

            if let Some (twValue) = pInject.twGateIx
            {
               if twValue != 0
               {
                  aGateIx.push (twValue);
               }
            }

            if let Some (aList) = pInject.aGateIx
            {
               for twValue in aList
               {
                  if twValue != 0  &&  !aGateIx.contains (&twValue)
                  {
                     aGateIx.push (twValue);
                  }
               }
            }

            d3Position = Axis3 (&pInject.Position, 0.0);
            d3Scale = Axis3 (&pInject.Scale, 1.0);

            if let Some (dValue) = pInject.dRadius
            {
               bRadius_Set = true;
               if dValue > 0.0
               {
                  dRadius = dValue;
               }
            }

            if let Some (dValue) = pInject.dRadius_Close
            {
               dRadius_Close = dValue;
            }
         }
         else
         {
            pHost.Console ().Warn ("Inject WASM: Data.Inject did not parse; using defaults");
         }
      }

      if sReference.len () > 127  ||  sReference_Cut.len () > 127
      {
         pHost.Console ().Error ("Inject WASM: sReference exceeds the 127-byte resource field");
      }

      if aGateIx.is_empty ()  &&  !bRadius_Set
      {
         dRadius = DEFAULT_RADIUS;
      }

      if dRadius > 0.0  &&  dRadius_Close < dRadius
      {
         dRadius_Close = dRadius * DEFAULT_CLOSE_FACTOR;
      }

      let twTimerIx = pHost.Timer ().Interval (TICK_MS, eSNEEZE_ABI_TIMER_UNIT::kSNEEZE_ABI_TIMER_UNIT_MS, TIMER_PARAM);

      States ().push (STATE
      {
         twFabricIx:   pHost.Index (),
         twTimerIx,
         wClass,
         sReference,
         twObjectIx,
         aGateIx,
         d3Position,
         d3Scale,
         dRadius,
         dRadius_Close,
         qwParent:     0,
         qwInjected:   0,
         pInjected:    None,
         sReference_Cut,
         nCut_Delay:   nCut_Delay_ms / TICK_MS as u32,
         nCut_Tick:    0,
         qwCut:        0,
         pCut:         None,
         bLogged_Wait: false,
         bLogged_Far:  false,
      });

      if let Some (pState) = State_Find (pHost.Index ())
      {
         Tick (pHost, pState);
      }
   }

   fn Close (pHost: &HOST)
   {
      if let Some (pState) = State_Find (pHost.Index ())
      {
         if pState.twTimerIx != 0
         {
            pHost.Timer ().Clear (pState.twTimerIx);
         }
      }

      States ().retain (|pState| pState.twFabricIx != pHost.Index ());
      pHost.Console ().Log ("Inject WASM: Close");
   }

   fn Timer (pHost: &HOST, twTimerIx: u64, qwParam: u64)
   {
      let _ = qwParam;

      if let Some (pState) = State_Find (pHost.Index ())
      {
         if pState.twTimerIx == twTimerIx
         {
            Tick (pHost, pState);
         }
      }
   }
}

sneeze::instance! (INJECT);
