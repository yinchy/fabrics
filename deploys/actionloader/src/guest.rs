#![allow(non_snake_case, non_camel_case_types)]

use sneeze::*;

use crate::action::{Assemble, Directory, File_Stem, Join, Pending, BUILD, GLYPH, ITEM, KIND};
use crate::playko::{Embed, Prep, PREP};

#[link(wasm_import_module = "Sneeze")]
extern "C"
{
   fn Call (nOffset: i32, nSize: i32) -> i64;
}

const TYPE_NODE: u16 = 8;
const METHOD_MODEL: u16 = 9;
const LIGHT_POINT: u8 = 1;
const PANEL_NODE: u32 = 1;
const PANEL_OFF: u32 = 2;
const PANEL_DENSITY: u32 = 2;

const DEFAULT_SCENE: &str = "https://cdn.rp1.com/res/action/scStartZone.json";

struct DOC
{
   sUrl: String,
   tw: u64,
   sBody: String,
   bDone: bool,
}

struct TEX
{
   sName: String,
   twRequestIx: u64,
   aBody: Vec<u8>,
   bDone: bool,
}

struct LOAD
{
   pNode: NODE,
   sUrl: String,
   twGlb: u64,
   bGlbDone: bool,
   bAttached: bool,
   aGlb: Vec<u8>,
   aTex: Vec<TEX>,
}

struct TURN
{
   pNode: NODE,
   aAxis: [f64; 3],
   dDegPerSec: f64,
}

struct JOB
{
   twFabricIx: u64,
   sSceneUrl: String,
   bYUp: bool,
   pRoot: NODE,
   twScene: u64,
   bSceneDone: bool,
   bBuilt: bool,
   sScene: String,
   aDoc: Vec<DOC>,
   aLoad: Vec<LOAD>,
   aTurn: Vec<TURN>,
   nOrigin: i64,
   twTimer: u64,
}

struct ACTIONLOADER;

static mut JOBS: Vec<JOB> = Vec::new ();

fn Jobs () -> &'static mut Vec<JOB>
{
   unsafe { &mut *core::ptr::addr_of_mut! (JOBS) }
}

fn Json_Text (sValue: &str) -> String
{
   let sValue = sValue.trim ();

   serde_json::from_str::<String> (sValue).unwrap_or_else (|_| sValue.trim_matches ('"').to_string ())
}

fn Scene_Url (pHost: &HOST) -> String
{
   let Some (sValue) = pHost.Data ().Get ("Scene.sUrl") else { return DEFAULT_SCENE.to_string () };
   let sText = Json_Text (&sValue);

   if sText.is_empty ()
   {
      return DEFAULT_SCENE.to_string ();
   }

   if sText.contains ("://")
   {
      sText
   }
   else
   {
      let sHref = pHost.Location ().Href ().to_string ();

      Join (&Directory (&sHref), &sText)
   }
}

fn Yup (pHost: &HOST) -> bool
{
   let Some (sValue) = pHost.Data ().Get ("Scene.bYUp") else { return true };
   let sText = Json_Text (&sValue);

   !sText.eq_ignore_ascii_case ("false") && sText != "0"
}

fn Issue (pHost: &HOST, sUrl: &str, nMilli: i32) -> u64
{
   let pRequest = pHost.Network ().Request_Open (eSNEEZE_ABI_REQUEST_VERB::kSNEEZE_ABI_REQUEST_VERB_GET, sUrl);

   if !pRequest.IsValid ()
   {
      return 0;
   }

   pRequest.Header_Set ("User-Agent", "fabrics-actionloader/0.1");
   pRequest.Header_Set ("Accept", "*/*");
   pRequest.Timeout_Set (nMilli);

   if !pRequest.Send ()
   {
      pRequest.Close ();
      return 0;
   }

   pRequest.Index ()
}

fn Drop_Job (pHost: &HOST, pJob: &JOB)
{
   if pJob.twTimer != 0
   {
      pHost.Timer ().Clear (pJob.twTimer);
   }

   if pJob.twScene != 0 && !pJob.bSceneDone
   {
      REQUEST::New (pJob.twScene).Close ();
   }

   for pDoc in &pJob.aDoc
   {
      if pDoc.tw != 0 && !pDoc.bDone
      {
         REQUEST::New (pDoc.tw).Close ();
      }
   }

   for pLoad in &pJob.aLoad
   {
      if pLoad.twGlb != 0 && !pLoad.bGlbDone
      {
         REQUEST::New (pLoad.twGlb).Close ();
      }

      for pTex in &pLoad.aTex
      {
         if pTex.twRequestIx != 0 && !pTex.bDone
         {
            REQUEST::New (pTex.twRequestIx).Close ();
         }
      }
   }
}

fn Replace (pHost: &HOST, pJob: JOB)
{
   let twFabricIx = pJob.twFabricIx;
   let pOld =
   {
      let pJobs = Jobs ();

      pJobs.iter ().position (|pHave| pHave.twFabricIx == twFabricIx).map (|nIz| pJobs.remove (nIz))
   };

   if let Some (pOld) = pOld
   {
      Drop_Job (pHost, &pOld);
   }

   Jobs ().push (pJob);
}

fn Attach (pNode: NODE, aByte: &[u8]) -> bool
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

fn Open_Node (pHost: &HOST, pParent: NODE, pItem: &ITEM, pGlyph: Option<&GLYPH>) -> NODE
{
   let mut pObject = if pGlyph.is_some () { SNEEZE_ABI_MAPOBJECT::Panel () } else { SNEEZE_ABI_MAPOBJECT::Physical () };
   let sName = if pItem.sName.is_empty () { "Node" } else { pItem.sName.as_str () };

   // Authored text scale still means width on X and height on Y. The host now
   // multiplies panel width by scale Y and height by scale Z.
   let aScale = if pGlyph.is_some ()
   {
      [pItem.aScale[0], pItem.aScale[0], pItem.aScale[1]]
   }
   else
   {
      pItem.aScale
   };

   pObject.Name (sName)
          .Parent (pParent.Class (), pParent.ObjectIx ())
          .Position (pItem.aPosition[0], pItem.aPosition[1], pItem.aPosition[2])
          .Rotation (pItem.aRotation[0], pItem.aRotation[1], pItem.aRotation[2], pItem.aRotation[3])
          .Scale_Axes (aScale[0], aScale[1], aScale[2]);

   if let Some (pGlyph) = pGlyph
   {
      let nRaster = (pGlyph.nWidth & 0xffff) | ((pGlyph.nHeight & 0xffff) << 16);
      let nMode = PANEL_NODE | (PANEL_OFF << 8) | (PANEL_DENSITY << 16);

      pObject.Bound (0.0, 0.0, 0.0).Properties_Celestial (f32::from_bits (nRaster), f32::from_bits (nMode), 0, 0.0, 0.0);
   }
   else if pItem.aBound.iter ().any (|dValue| dValue.abs () > 1.0e-9)
   {
      pObject.Bound (pItem.aBound[0], pItem.aBound[1], pItem.aBound[2]);
   }

   pHost.Fabric ().Node_Open (&pObject)
}

fn Open_Light (pHost: &HOST, pParent: NODE, pItem: &ITEM, dwColor: u32, fBrightness: f32) -> NODE
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Light ();
   let sName = if pItem.sName.is_empty () { "Light" } else { pItem.sName.as_str () };

   pObject.Name (sName)
          .Parent (pParent.Class (), pParent.ObjectIx ())
          .Position (pItem.aPosition[0], pItem.aPosition[1], pItem.aPosition[2])
          .Rotation (pItem.aRotation[0], pItem.aRotation[1], pItem.aRotation[2], pItem.aRotation[3])
          .Scale_Axes (pItem.aScale[0], pItem.aScale[1], pItem.aScale[2])
          .Type (LIGHT_POINT)
          .Properties_Light (0.0, 0.0, dwColor, fBrightness);

   pHost.Fabric ().Node_Open (&pObject)
}

fn Open_Item (pHost: &HOST, pParent: NODE, pItem: &ITEM, aLoad: &mut Vec<(NODE, String)>, aTurn: &mut Vec<TURN>)
{
   let pHere = match &pItem.Kind
   {
      KIND::Light { dwColor, fBrightness } =>
      {
         let pNode = Open_Light (pHost, pParent, pItem, *dwColor, *fBrightness);

         if !pNode.IsValid ()
         {
            pHost.Console ().Error (&format! ("actionloader: light was not created ({})", pItem.sName));
            return;
         }

         pHost.Console ().Info (&format! ("actionloader: light {}  {fBrightness}", pItem.sName));
         pNode
      }

      KIND::Text (pGlyph) =>
      {
         let pNode = Open_Node (pHost, pParent, pItem, Some (pGlyph));

         if !pNode.IsValid ()
         {
            pHost.Console ().Error (&format! ("actionloader: text was not created ({})", pItem.sName));
            return;
         }

         pNode.Panel (&pGlyph.sRml);

         let aBound = if pItem.aBound[1] > 1.0e-9 && pItem.aBound[2] > 1.0e-9
         {
            pItem.aBound
         }
         else
         {
            [0.0, 1.0, 1.0]
         };

         pNode.Bound (aBound[0], aBound[1], aBound[2]);
         pHost.Console ().Info (&format! ("actionloader: text {}", pItem.sName));
         pNode
      }

      KIND::Model (sGlb) =>
      {
         let pNode = Open_Node (pHost, pParent, pItem, None);

         if !pNode.IsValid ()
         {
            pHost.Console ().Error (&format! ("actionloader: node was not created ({})", pItem.sName));
            return;
         }

         pHost.Console ().Info (&format! ("actionloader: {}  {sGlb}", pItem.sName));
         aLoad.push ((pNode, sGlb.clone ()));
         pNode
      }

      KIND::Empty =>
      {
         let pNode = Open_Node (pHost, pParent, pItem, None);

         if !pNode.IsValid ()
         {
            pHost.Console ().Error (&format! ("actionloader: node was not created ({})", pItem.sName));
            return;
         }

         pNode
      }
   };

   if let Some (pSpin) = &pItem.Spin
   {
      aTurn.push (TURN { pNode: pHere, aAxis: pSpin.aAxis, dDegPerSec: pSpin.dDegPerSec });
   }

   for pChild in &pItem.aChild
   {
      Open_Item (pHost, pHere, pChild, aLoad, aTurn);
   }
}

fn Quat (aAxis: [f64; 3], dDeg: f64) -> [f64; 4]
{
   let dHalf = dDeg.to_radians () * 0.5;
   let dSin = dHalf.sin ();

   [aAxis[0] * dSin, aAxis[1] * dSin, aAxis[2] * dSin, dHalf.cos ()]
}

fn Aim (pTurn: &TURN, nOrigin: i64, nNow: i64)
{
   if !pTurn.pNode.IsValid ()
   {
      return;
   }

   let dSec = (nNow - nOrigin) as f64 / 10_000_000.0;
   let aRot = Quat (pTurn.aAxis, pTurn.dDegPerSec * dSec);

   pTurn.pNode.Rotation (aRot[0], aRot[1], aRot[2], aRot[3]);
}

fn Finish_Load (pHost: &HOST, pLoad: &mut LOAD)
{
   if pLoad.bAttached
   {
      return;
   }

   let aPair: Vec<(&str, &[u8])> = pLoad.aTex.iter ().filter (|pTex| !pTex.aBody.is_empty ()).map (|pTex| (pTex.sName.as_str (), pTex.aBody.as_slice ())).collect ();
   let aOut = match Embed (&pLoad.aGlb, &aPair)
   {
      Ok (aOut) => aOut,
      Err (sError) =>
      {
         pHost.Console ().Error (&format! ("actionloader: {sError} ({})", pLoad.sUrl));
         pLoad.aGlb.clone ()
      }
   };

   if Attach (pLoad.pNode, &aOut)
   {
      pHost.Console ().Info (&format! ("actionloader: {} textures on {}", aPair.len (), pLoad.sUrl));
   }
   else
   {
      pHost.Console ().Error (&format! ("actionloader: model was not accepted ({})", pLoad.sUrl));
   }

   pLoad.bAttached = true;
   pLoad.aGlb.clear ();
   pLoad.aTex.clear ();
}

fn On_Glb (pHost: &HOST, pLoad: &mut LOAD, aBody: Vec<u8>, nStatus: i32, sError: &str)
{
   pLoad.bGlbDone = true;
   pLoad.aGlb = aBody;

   if pLoad.aGlb.is_empty ()
   {
      pHost.Console ().Error (&format! ("actionloader: model was not loaded ({nStatus} {sError}) {}", pLoad.sUrl));
      pLoad.bAttached = true;
      return;
   }

   match Prep (&pLoad.aGlb)
   {
      Ok (PREP::Plain) => Finish_Load (pHost, pLoad),

      Ok (PREP::External (aName)) if aName.is_empty () => Finish_Load (pHost, pLoad),

      Ok (PREP::External (aName)) =>
      {
         let sDir = Directory (&pLoad.sUrl);

         for sName in aName
         {
            let sUrl = Join (&sDir, &sName);
            let twRequestIx = Issue (pHost, &sUrl, 60_000);

            if twRequestIx == 0
            {
               pHost.Console ().Error (&format! ("actionloader: texture request was refused ({sUrl})"));
            }

            pLoad.aTex.push (TEX
            {
               sName,
               twRequestIx,
               aBody: Vec::new (),
               bDone: twRequestIx == 0,
            });
         }

         if pLoad.aTex.iter ().all (|pTex| pTex.bDone)
         {
            Finish_Load (pHost, pLoad);
         }
      }

      Err (sError) =>
      {
         pHost.Console ().Error (&format! ("actionloader: {sError} ({})", pLoad.sUrl));
         Finish_Load (pHost, pLoad);
      }
   }
}

fn Enqueue (pHost: &HOST, pJob: &mut JOB, sUrl: String)
{
   if pJob.aDoc.len () >= 256
   {
      pHost.Console ().Warn (&format! ("actionloader: stopped fetching after 256 files ({sUrl})"));
      return;
   }

   let tw = Issue (pHost, &sUrl, 30_000);

   if tw == 0
   {
      pHost.Console ().Error (&format! ("actionloader: request was refused ({sUrl})"));
   }

   pJob.aDoc.push (DOC { sUrl, tw, sBody: String::new (), bDone: tw == 0 });
}

fn Finish (pHost: &HOST, pJob: &mut JOB)
{
   if pJob.bBuilt
   {
      return;
   }

   pJob.bBuilt = true;

   let aOwned: Vec<(String, String)> = pJob.aDoc.iter ().map (|pDoc| (pDoc.sUrl.clone (), pDoc.sBody.clone ())).collect ();
   let aPair: Vec<(&str, &str)> = aOwned.iter ().map (|(sUrl, sBody)| (sUrl.as_str (), sBody.as_str ())).collect ();
   let pBuild: BUILD = match Assemble (&pJob.sScene, &pJob.sSceneUrl, pJob.bYUp, &aPair)
   {
      Ok (pBuild) => pBuild,
      Err (sError) =>
      {
         pHost.Console ().Error (&format! ("actionloader: {sError}"));
         return;
      }
   };

   for sWarning in &pBuild.aWarning
   {
      pHost.Console ().Warn (&format! ("actionloader: {sWarning}"));
   }

   pHost.Console ().Info (&format! (
      "actionloader: {} models, {} lights, {} texts, {} spins from {}",
      pBuild.Root.Model_Count (),
      pBuild.Root.Light_Count (),
      pBuild.Root.Text_Count (),
      pBuild.Root.Spin_Count (),
      pJob.sSceneUrl
   ));

   let mut aLoad = Vec::new ();
   let mut aTurn = Vec::new ();

   Open_Item (pHost, pJob.pRoot, &pBuild.Root, &mut aLoad, &mut aTurn);

   if !aTurn.is_empty ()
   {
      let nOrigin = pHost.Performance ().Now ();

      for pTurn in &aTurn
      {
         Aim (pTurn, nOrigin, nOrigin);
      }

      let twTimer = pHost.Timer ().Interval (30, eSNEEZE_ABI_TIMER_UNIT::kSNEEZE_ABI_TIMER_UNIT_HZ, 1);

      if twTimer == 0
      {
         pHost.Console ().Error ("actionloader: spin timer was not armed");
      }

      pJob.nOrigin = nOrigin;
      pJob.twTimer = twTimer;
      pJob.aTurn = aTurn;
   }

   for (pNode, sUrl) in aLoad
   {
      let twGlb = Issue (pHost, &sUrl, 60_000);

      if twGlb == 0
      {
         pHost.Console ().Error (&format! ("actionloader: model request was refused ({sUrl})"));
      }

      pJob.aLoad.push (LOAD
      {
         pNode,
         sUrl,
         twGlb,
         bGlbDone: twGlb == 0,
         bAttached: twGlb == 0,
         aGlb: Vec::new (),
         aTex: Vec::new (),
      });
   }
}

fn Pump (pHost: &HOST, pJob: &mut JOB)
{
   if !pJob.bSceneDone || pJob.bBuilt
   {
      return;
   }

   let aOwned: Vec<(String, String)> = pJob.aDoc.iter ().map (|pDoc| (pDoc.sUrl.clone (), pDoc.sBody.clone ())).collect ();
   let aPair: Vec<(&str, &str)> = aOwned.iter ().map (|(sUrl, sBody)| (sUrl.as_str (), sBody.as_str ())).collect ();

   let aNeed = match Pending (&pJob.sScene, &pJob.sSceneUrl, &aPair)
   {
      Ok (aNeed) => aNeed,
      Err (sError) =>
      {
         pJob.bBuilt = true;
         pHost.Console ().Error (&format! ("actionloader: {sError}"));
         return;
      }
   };

   let mut bWait = false;

   for sUrl in aNeed
   {
      if pJob.aDoc.iter ().any (|pDoc| pDoc.sUrl == sUrl)
      {
         continue;
      }

      Enqueue (pHost, pJob, sUrl);
      bWait = true;
   }

   if pJob.aDoc.iter ().any (|pDoc| !pDoc.bDone)
   {
      bWait = true;
   }

   if !bWait
   {
      Finish (pHost, pJob);
   }
}

impl INSTANCE for ACTIONLOADER
{
   fn Open (pHost: &HOST)
   {
      let sSceneUrl = Scene_Url (pHost);
      let bYUp = Yup (pHost);
      let sRoot = File_Stem (&sSceneUrl);
      let sRoot = if sRoot.is_empty () { "Scene".to_string () } else { sRoot };
      let mut pRootObj = SNEEZE_ABI_MAPOBJECT::Root ();

      pRootObj.Name (&sRoot);

      let pRoot = pHost.Fabric ().Node_Root (&pRootObj);

      if !pRoot.IsValid ()
      {
         pHost.Console ().Error ("actionloader: root node was not created");
         return;
      }

      let twScene = Issue (pHost, &sSceneUrl, 30_000);

      if twScene == 0
      {
         pHost.Console ().Error (&format! ("actionloader: scene request was refused ({sSceneUrl})"));
         return;
      }

      pHost.Console ().Info (&format! ("actionloader: loading {sSceneUrl}"));

      Replace (pHost, JOB
      {
         twFabricIx: pHost.Index (),
         sSceneUrl,
         bYUp,
         pRoot,
         twScene,
         bSceneDone: false,
         bBuilt: false,
         sScene: String::new (),
         aDoc: Vec::new (),
         aLoad: Vec::new (),
         aTurn: Vec::new (),
         nOrigin: 0,
         twTimer: 0,
      });
   }

   fn Close (pHost: &HOST)
   {
      let twFabricIx = pHost.Index ();
      let pOld =
      {
         let pJobs = Jobs ();

         pJobs.iter ().position (|pJob| pJob.twFabricIx == twFabricIx).map (|nIz| pJobs.remove (nIz))
      };

      if let Some (pOld) = pOld
      {
         Drop_Job (pHost, &pOld);
      }
   }

   fn Timer (pHost: &HOST, twTimerIx: u64, _qwParam: u64)
   {
      let Some (pJob) = Jobs ().iter ().find (|pJob| pJob.twFabricIx == pHost.Index () && pJob.twTimer == twTimerIx) else { return };
      let nNow = pHost.Performance ().Now ();
      let nOrigin = pJob.nOrigin;

      for pTurn in &pJob.aTurn
      {
         Aim (pTurn, nOrigin, nNow);
      }
   }

   fn Request (pHost: &HOST, pRequest: REQUEST, bSuccess: bool)
   {
      let twRequestIx = pRequest.Index ();
      let nStatus = pRequest.Status ();
      let sError = pRequest.Error ();
      let aBody = if bSuccess && nStatus == 200 { pRequest.Body () } else { Vec::new () };

      pRequest.Close ();

      let Some (pJob) = Jobs ().iter_mut ().find (|pJob| pJob.twFabricIx == pHost.Index ()) else { return };

      if twRequestIx == pJob.twScene
      {
         pJob.bSceneDone = true;

         let sText = String::from_utf8 (aBody).unwrap_or_default ();

         if sText.is_empty ()
         {
            pJob.bBuilt = true;
            pHost.Console ().Error (&format! ("actionloader: scene was not loaded ({nStatus} {sError}) {}", pJob.sSceneUrl));
            return;
         }

         pJob.sScene = sText;
         Pump (pHost, pJob);
      }
      else if pJob.aDoc.iter ().any (|pDoc| pDoc.tw == twRequestIx && !pDoc.bDone)
      {
         if let Some (pDoc) = pJob.aDoc.iter_mut ().find (|pDoc| pDoc.tw == twRequestIx && !pDoc.bDone)
         {
            let sText = String::from_utf8 (aBody).unwrap_or_default ();

            if sText.is_empty ()
            {
               pHost.Console ().Error (&format! ("actionloader: file was not loaded ({nStatus} {sError}) {}", pDoc.sUrl));
            }

            pDoc.sBody = sText;
            pDoc.bDone = true;
         }

         Pump (pHost, pJob);
      }
      else if let Some (pLoad) = pJob.aLoad.iter_mut ().find (|pLoad| pLoad.twGlb == twRequestIx && !pLoad.bGlbDone)
      {
         On_Glb (pHost, pLoad, aBody, nStatus, &sError);
      }
      else if let Some (pLoad) = pJob.aLoad.iter_mut ().find (|pLoad| pLoad.aTex.iter ().any (|pTex| pTex.twRequestIx == twRequestIx && !pTex.bDone))
      {
         if let Some (pTex) = pLoad.aTex.iter_mut ().find (|pTex| pTex.twRequestIx == twRequestIx && !pTex.bDone)
         {
            if aBody.is_empty ()
            {
               pHost.Console ().Error (&format! ("actionloader: texture was not loaded ({nStatus} {sError}) {}", pTex.sName));
            }

            pTex.aBody = aBody;
            pTex.bDone = true;
         }

         if pLoad.aTex.iter ().all (|pTex| pTex.bDone)
         {
            Finish_Load (pHost, pLoad);
         }
      }
   }
}

sneeze::instance! (ACTIONLOADER);
