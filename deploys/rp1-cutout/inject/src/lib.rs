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
// object 3. The map root stays resident, so the attachment is not closed when
// a continent goes out of view. A repeating timer reopens the child if it is
// ever missing.
//
// Fabric Data.Inject fields:
//    sReference   fabric URL to spawn (default 01-basic.json)
//    twObjectIx   optional parent index; 0 means Services.Map.twObjectIx
//    Position     local metres under the map root
//    Scale        local scale axes
// ---------------------------------------------------------------------------

use nanoserde::DeJson;
use sneeze::*;

#[link(wasm_import_module = "Sneeze")]
extern "C"
{
   fn Call (nOffset: i32, nSize: i32) -> i64;
}

const TYPE_NODE: u16 = 8;
const METHOD_POSITION_GET: u16 = 10;
const METHOD_NAME_GET: u16 = 15;

const CLASS_TERRESTRIAL: u16 = 72;
const SUBTYPE_ATTACH: u8 = 255;
const TICK_MS: i32 = 250;
const TIMER_PARAM: u64 = 1;

const DEFAULT_REFERENCE: &str = "https://raw.githubusercontent.com/MetaversalCorp/start-fabric/refs/heads/main/01-basic.json";

#[derive(DeJson)]
struct INJECT_DATA
{
   sReference:  Option<String>,
   twObjectIx:  Option<u64>,
   Position:    Option<Vec<f64>>,
   Scale:       Option<Vec<f64>>,
}

#[derive(DeJson)]
struct MAP_DATA
{
   wClass:     Option<u16>,
   twObjectIx: Option<u64>,
}

struct STATE
{
   twFabricIx:   u64,
   twTimerIx:    u64,
   wClass:       u16,
   sReference:   String,
   twObjectIx:   u64,
   d3Position:   [f64; 3],
   d3Scale:      [f64; 3],
   qwParent:     u64,
   qwInjected:   u64,
   bLogged_Wait: bool,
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

fn Inject_Open (pHost: &HOST, pState: &mut STATE) -> bool
{
   let mut bOpened = false;
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Name ("Cutout")
          .Parent (pState.wClass, SNEEZE_OBJECTIX_INDEX (pState.qwParent))
          .Subtype (SUBTYPE_ATTACH)
          .Reference (&pState.sReference)
          .Position (pState.d3Position[0], pState.d3Position[1], pState.d3Position[2])
          .Scale_Axes (pState.d3Scale[0], pState.d3Scale[1], pState.d3Scale[2])
          .Bound (1.0, 1.0, 1.0);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if pNode.IsValid ()
   {
      pState.qwInjected = pNode.Composed ();
      bOpened = true;

      pHost.Console ().Log (&format! ("Inject WASM: opened {} under object {} ({})", pState.sReference, SNEEZE_OBJECTIX_INDEX (pState.qwParent), pState.qwParent));
   }

   bOpened
}

fn Tick (pHost: &HOST, pState: &mut STATE)
{
   if pState.qwInjected != 0  &&  Node_Live (pState.qwInjected)
   {
      return;
   }

   pState.qwInjected = 0;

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
      Inject_Open (pHost, pState);
   }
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
      let mut twObjectIx = 0u64;
      let mut d3Position = [0.0, 0.0, 0.0];
      let mut d3Scale = [1.0, 1.0, 1.0];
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

            if let Some (twValue) = pInject.twObjectIx
            {
               if twValue != 0
               {
                  twObjectIx = twValue;
               }
            }

            d3Position = Axis3 (&pInject.Position, 0.0);
            d3Scale = Axis3 (&pInject.Scale, 1.0);
         }
         else
         {
            pHost.Console ().Warn ("Inject WASM: Data.Inject did not parse; using defaults");
         }
      }

      if sReference.len () > 127
      {
         pHost.Console ().Error ("Inject WASM: sReference exceeds the 127-byte resource field");
      }

      let twTimerIx = pHost.Timer ().Interval (TICK_MS, eSNEEZE_ABI_TIMER_UNIT::kSNEEZE_ABI_TIMER_UNIT_MS, TIMER_PARAM);

      States ().push (STATE
      {
         twFabricIx:   pHost.Index (),
         twTimerIx,
         wClass,
         sReference,
         twObjectIx,
         d3Position,
         d3Scale,
         qwParent:     0,
         qwInjected:   0,
         bLogged_Wait: false,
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
