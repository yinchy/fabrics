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

// Build (from this directory):
//    cargo build --target wasm32-unknown-unknown --release --target-dir target
// Output: target/wasm32-unknown-unknown/release/scene_controls.wasm
// Copy that file next to scene-controls.json before opening the fabric.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

use std::sync::Mutex;

use sneeze::*;

const CAM_FRONT: (f64, f64, f64, f64, f64, f64, f64) = (6.0, -5.0, 2.0, 0.0, 0.3468288266601136, 0.8670720666502839, 0.35762521755655685);
const CAM_SIDE:  (f64, f64, f64, f64, f64, f64, f64) = (1.0,  8.0, 2.0, 0.0, 0.18152830382824028, -0.7261132153129611, 0.6631795182732315);
const CAM_TOP:   (f64, f64, f64, f64, f64, f64, f64) = (0.0,  0.0, 8.0, 0.0, 0.7071067811865475, 0.0, 0.7071067811865475);

struct APP
{
   pPanel: Option<NODE>,
   pRed:   Option<NODE>,
   pGreen: Option<NODE>,
   pBlue:  Option<NODE>,
   dYaw:   f64,
   dScale: f64,
}

static APP_STATE: Mutex<APP> = Mutex::new (APP
{
   pPanel: None,
   pRed:   None,
   pGreen: None,
   pBlue:  None,
   dYaw:   0.0,
   dScale: 1.0,
});

struct SCENE_CONTROLS;

fn Fmt3 (dX: f64, dY: f64, dZ: f64) -> String
{
   format! ("{:.2}  {:.2}  {:.2}", dX, dY, dZ)
}

fn Fmt4 (dX: f64, dY: f64, dZ: f64, dW: f64) -> String
{
   format! ("{:.2}  {:.2}  {:.2}  {:.2}", dX, dY, dZ, dW)
}

fn Node_Row (sName: &str, pNode: &NODE) -> String
{
   let sPosition = match pNode.Position_Get ()
   {
      Some ((dX, dY, dZ)) => Fmt3 (dX, dY, dZ),
      None                => String::from ("--"),
   };
   let sScale = match pNode.Scale_Get ()
   {
      Some (dScale) => format! ("{:.2}", dScale),
      None          => String::from ("--"),
   };
   let sRotation = match pNode.Rotation_Get ()
   {
      Some ((dX, dY, dZ, dW)) => Fmt4 (dX, dY, dZ, dW),
      None                    => String::from ("--"),
   };

   format! ("<div class='row'><span class='name'>{}</span><span class='cell'>{}</span><span class='cell'>{}</span><span class='cell'>{}</span></div>", sName, sPosition, sScale, sRotation)
}

fn Camera_Row (pHost: &HOST) -> String
{
   let pViewport = pHost.Viewport ();
   let sPosition = match pViewport.Position ()
   {
      Some ((dX, dY, dZ)) => Fmt3 (dX, dY, dZ),
      None                => String::from ("--"),
   };
   let sRotation = match pViewport.Rotation ()
   {
      Some ((dX, dY, dZ, dW)) => Fmt4 (dX, dY, dZ, dW),
      None                    => String::from ("--"),
   };

   format! ("<div class='row'><span class='name'>Camera</span><span class='cell'>{}</span><span class='cell'></span><span class='cell'>{}</span></div>", sPosition, sRotation)
}

fn Button (sId: &str, sLabel: &str) -> String
{
   format! ("<div id='{}' class='btn'>{}</div>", sId, sLabel)
}

fn Document (pHost: &HOST, pApp: &APP) -> String
{
   let mut sRows = String::new ();

   if let Some (pNode) = &pApp.pRed   { sRows.push_str (&Node_Row ("Red",   pNode)); }
   if let Some (pNode) = &pApp.pGreen { sRows.push_str (&Node_Row ("Green", pNode)); }
   if let Some (pNode) = &pApp.pBlue  { sRows.push_str (&Node_Row ("Blue",  pNode)); }
   sRows.push_str (&Camera_Row (pHost));

   format! (
      "<rml><head><style>\
      body {{ width: 100%; height: 100%; font-family: Inter; color: #e9eef6; font-size: 13px; }}\
      #card {{ display: block; position: absolute; left: 3%; top: 3%; width: 94%; height: 94%; box-sizing: border-box; padding: 12px; background-color: rgba(16, 20, 28, 230); border-width: 1px; border-color: rgba(255,255,255,40); }}\
      .title {{ display: block; font-size: 18px; color: #ffd089; margin: 0 0 8px 0; }}\
      .head {{ display: block; margin: 0 0 4px 0; color: #8ea0b8; }}\
      .hname {{ display: inline-block; width: 12%; }}\
      .hcell {{ display: inline-block; width: 28%; }}\
      .row {{ display: block; margin: 0 0 3px 0; }}\
      .name {{ display: inline-block; width: 12%; color: #ffd089; }}\
      .cell {{ display: inline-block; width: 28%; }}\
      .btns {{ display: block; margin: 8px 0 0 0; }}\
      .btn {{ display: inline-block; margin: 3px 4px 0 0; padding: 4px 8px; border-width: 1px; border-color: rgba(255,255,255,50); background-color: rgba(255,255,255,16); }}\
      </style></head><body><div id='card'>\
      <span class='title'>Scene controls</span>\
      <div class='head'><span class='hname'>Name</span><span class='hcell'>Position</span><span class='hcell'>Scale</span><span class='hcell'>Rotation</span></div>\
      {}\
      <div class='btns'>\
      {}{}{}{}{}{}{}{}{}{}{}{}\
      </div></div></body></rml>",
      sRows,
      Button ("read", "Read"),
      Button ("red_px", "Red +X"),
      Button ("red_mx", "Red -X"),
      Button ("green_up", "Green scale +"),
      Button ("green_dn", "Green scale -"),
      Button ("blue_yaw", "Blue yaw"),
      Button ("cam_front", "Cam front"),
      Button ("cam_side", "Cam side"),
      Button ("cam_top", "Cam top"),
      Button ("cam_px", "Cam +X"),
      Button ("cam_mx", "Cam -X"),
      Button ("cam_read", "Cam read"),
   )
}

fn Refresh (pHost: &HOST, pApp: &APP)
{
   if let Some (pPanel) = &pApp.pPanel
   {
      pPanel.Panel_Set (&Document (pHost, pApp));
   }
}

fn Nudge (pNode: &NODE, dX: f64, dY: f64, dZ: f64)
{
   if let Some ((dPX, dPY, dPZ)) = pNode.Position_Get ()
   {
      pNode.Position_Set (dPX + dX, dPY + dY, dPZ + dZ);
   }
}

fn Apply (pHost: &HOST, pApp: &mut APP, sId: &str)
{
   match sId
   {
      "red_px" => { if let Some (pNode) = &pApp.pRed { Nudge (pNode,  0.4, 0.0, 0.0); } }
      "red_mx" => { if let Some (pNode) = &pApp.pRed { Nudge (pNode, -0.4, 0.0, 0.0); } }
      "green_up" =>
      {
         pApp.dScale *= 1.25;
         if let Some (pNode) = &pApp.pGreen
         {
            pNode.Scale_Set (pApp.dScale);
            pNode.Bound_Set (0.8 * pApp.dScale, 0.8 * pApp.dScale, 0.8 * pApp.dScale);
         }
      }
      "green_dn" =>
      {
         pApp.dScale *= 0.8;
         if let Some (pNode) = &pApp.pGreen
         {
            pNode.Scale_Set (pApp.dScale);
            pNode.Bound_Set (0.8 * pApp.dScale, 0.8 * pApp.dScale, 0.8 * pApp.dScale);
         }
      }
      "blue_yaw" =>
      {
         pApp.dYaw += 0.4;
         let dHalf = pApp.dYaw * 0.5;
         if let Some (pNode) = &pApp.pBlue
         {
            pNode.Rotation_Set (0.0, 0.0, dHalf.sin (), dHalf.cos ());
         }
      }
      "cam_front" =>
      {
         let (dX, dY, dZ, dQx, dQy, dQz, dQw) = CAM_FRONT;
         pHost.Viewport ().Position_Set (dX, dY, dZ);
         pHost.Viewport ().Rotation_Set (dQx, dQy, dQz, dQw);
      }
      "cam_side" =>
      {
         let (dX, dY, dZ, dQx, dQy, dQz, dQw) = CAM_SIDE;
         pHost.Viewport ().Position_Set (dX, dY, dZ);
         pHost.Viewport ().Rotation_Set (dQx, dQy, dQz, dQw);
      }
      "cam_top" =>
      {
         let (dX, dY, dZ, dQx, dQy, dQz, dQw) = CAM_TOP;
         pHost.Viewport ().Position_Set (dX, dY, dZ);
         pHost.Viewport ().Rotation_Set (dQx, dQy, dQz, dQw);
      }
      "cam_px" | "cam_mx" =>
      {
         let dStep = if sId == "cam_px" { 1.0 } else { -1.0 };
         if let Some ((dX, dY, dZ)) = pHost.Viewport ().Position ()
         {
            pHost.Viewport ().Position_Set (dX + dStep, dY, dZ);
         }
      }
      _ => {}
   }

   Refresh (pHost, pApp);
}

fn Cube_Glb (fR: f32, fG: f32, fB: f32) -> Vec<u8>
{
   let sJson = format! (
      "{{\"asset\":{{\"version\":\"2.0\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0}}],\"meshes\":[{{\"primitives\":[{{\"attributes\":{{\"POSITION\":0,\"NORMAL\":1}},\"indices\":2,\"material\":0}}]}}],\"materials\":[{{\"pbrMetallicRoughness\":{{\"baseColorFactor\":[{:.3},{:.3},{:.3},1],\"metallicFactor\":0,\"roughnessFactor\":0.7}}}}],\"buffers\":[{{\"byteLength\":648}}],\"bufferViews\":[{{\"buffer\":0,\"byteOffset\":0,\"byteLength\":288,\"target\":34962}},{{\"buffer\":0,\"byteOffset\":288,\"byteLength\":72,\"target\":34963}},{{\"buffer\":0,\"byteOffset\":360,\"byteLength\":288,\"target\":34962}}],\"accessors\":[{{\"bufferView\":0,\"componentType\":5126,\"count\":24,\"type\":\"VEC3\",\"min\":[-0.4,-0.4,-0.4],\"max\":[0.4,0.4,0.4]}},{{\"bufferView\":2,\"componentType\":5126,\"count\":24,\"type\":\"VEC3\"}},{{\"bufferView\":1,\"componentType\":5123,\"count\":36,\"type\":\"SCALAR\"}}]}}",
      fR, fG, fB);

   let mut aJson = sJson.into_bytes ();

   while aJson.len () % 4 != 0
   {
      aJson.push (b' ');
   }

   let h = 0.4f32;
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

   for nFace in 0 .. 6
   {
      let nBase = (nFace * 4) as u16;

      for nCorner in 0 .. 4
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

fn Open_Cube (pHost: &HOST, pParent: &NODE, sName: &str, dX: f64, dY: f64, dZ: f64, fR: f32, fG: f32, fB: f32) -> Option<NODE>
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Parent (pParent.Class (), pParent.ObjectIx ())
          .Name (sName)
          .Position (dX, dY, dZ)
          .Bound (0.8, 0.8, 0.8);

   let pNode = pHost.Fabric ().Node_Open (&pObject);
   let mut pResult = None;

   if pNode.IsValid ()
   {
      let aMesh = Cube_Glb (fR, fG, fB);

      if !pNode.Model (&aMesh)
      {
         pHost.Console ().Error (&format! ("scene-controls: cube mesh failed for {}", sName));
      }

      pResult = Some (pNode);
   }

   pResult
}

impl INSTANCE for SCENE_CONTROLS
{
   fn Open (pHost: &HOST)
   {
      let mut pRootObject = SNEEZE_ABI_MAPOBJECT::Physical ();
      pRootObject.Name ("Scene");

      let pRoot = pHost.Fabric ().Node_Root (&pRootObject);

      if !pRoot.IsValid ()
      {
         pHost.Console ().Error ("scene-controls: root create failed");
         return;
      }

      let pRed   = Open_Cube (pHost, &pRoot, "Red",    1.2,  0.0, 0.4, 0.80, 0.20, 0.20);
      let pGreen = Open_Cube (pHost, &pRoot, "Green",  0.0,  1.2, 0.4, 0.20, 0.67, 0.33);
      let pBlue  = Open_Cube (pHost, &pRoot, "Blue",  -1.2,  0.0, 0.4, 0.20, 0.40, 0.80);

      let mut pPanelObject = SNEEZE_ABI_MAPOBJECT::Panel ();
      pPanelObject.Parent (pRoot.Class (), pRoot.ObjectIx ())
                  .Name ("Controls")
                  .Position (0.0, -1.8, 1.3)
                  .Bound (2.6, 1.6, 0.0);

      let pPanel = pHost.Fabric ().Node_Open (&pPanelObject);

      if let Ok (mut pApp) = APP_STATE.lock ()
      {
         pApp.pRed   = pRed;
         pApp.pGreen = pGreen;
         pApp.pBlue  = pBlue;
         pApp.pPanel = if pPanel.IsValid () { Some (pPanel) } else { None };
         pApp.dYaw   = 0.0;
         pApp.dScale = 1.0;
         Refresh (pHost, &pApp);
      }
   }

   fn Pointer (pHost: &HOST, sId: &str)
   {
      if let Ok (mut pApp) = APP_STATE.lock ()
      {
         Apply (pHost, &mut pApp, sId);
      }
   }

   fn Close (_pHost: &HOST)
   {
      if let Ok (mut pApp) = APP_STATE.lock ()
      {
         pApp.pPanel = None;
         pApp.pRed   = None;
         pApp.pGreen = None;
         pApp.pBlue  = None;
      }
   }
}

sneeze::instance! (SCENE_CONTROLS);
