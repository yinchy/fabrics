#![allow(non_snake_case, non_camel_case_types)]

use nanoserde::DeJson;
use sneeze::*;

use crate::playko::{Embed, Prep, PREP};
use crate::scene::{Assemble, Directory, File_Stem, Join, Metadata_Urls, BUILD, MODEL};

#[link(wasm_import_module = "Sneeze")]
extern "C"
{
   fn Call (nOffset: i32, nSize: i32) -> i64;
}

const TYPE_NODE: u16 = 8;
const METHOD_MODEL: u16 = 9;

const DEFAULT_SCENE: &str = "https://cdn.rp1.com/res/action/scAtrium02h.json";

struct META
{
   twRequestIx: u64,
   sUrl: String,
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
   aMeta: Vec<META>,
   aLoad: Vec<LOAD>,
}

struct SCENELOADER;

static mut JOBS: Vec<JOB> = Vec::new ();

fn Jobs () -> &'static mut Vec<JOB>
{
   unsafe { &mut *core::ptr::addr_of_mut! (JOBS) }
}

fn Json_Text (sValue: &str) -> String
{
   let sValue = sValue.trim ();

   if let Ok (sText) = String::deserialize_json (sValue)
   {
      sText
   }
   else
   {
      sValue.trim_matches ('"').to_string ()
   }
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

   pRequest.Header_Set ("User-Agent", "fabrics-sceneloader/0.1");
   pRequest.Header_Set ("Accept", "*/*");
   pRequest.Timeout_Set (nMilli);

   if !pRequest.Send ()
   {
      pRequest.Close ();
      return 0;
   }

   pRequest.Index ()
}

fn Drop_Job (pJob: &JOB)
{
   if pJob.twScene != 0 && !pJob.bSceneDone
   {
      REQUEST::New (pJob.twScene).Close ();
   }

   for pMeta in &pJob.aMeta
   {
      if pMeta.twRequestIx != 0 && !pMeta.bDone
      {
         REQUEST::New (pMeta.twRequestIx).Close ();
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

fn Replace (pJob: JOB)
{
   let twFabricIx = pJob.twFabricIx;
   let pOld =
   {
      let pJobs = Jobs ();

      pJobs.iter ().position (|pHave| pHave.twFabricIx == twFabricIx).map (|nIz| pJobs.remove (nIz))
   };

   if let Some (pOld) = pOld
   {
      Drop_Job (&pOld);
   }

   Jobs ().push (pJob);
}

fn Open_Node (pHost: &HOST, pParent: NODE, pModel: &MODEL) -> NODE
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Name (&pModel.sName)
          .Parent (pParent.Class (), pParent.ObjectIx ())
          .Position (pModel.aPosition[0], pModel.aPosition[1], pModel.aPosition[2])
          .Rotation (pModel.aRotation[0], pModel.aRotation[1], pModel.aRotation[2], pModel.aRotation[3])
          .Scale_Axes (pModel.aScale[0], pModel.aScale[1], pModel.aScale[2]);

   if pModel.aBound.iter ().any (|dValue| dValue.abs () > 1.0e-9)
   {
      pObject.Bound (pModel.aBound[0], pModel.aBound[1], pModel.aBound[2]);
   }

   pHost.Fabric ().Node_Open (&pObject)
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

fn Open_Model (pHost: &HOST, pParent: NODE, pModel: &MODEL, bLift: bool, aLoad: &mut Vec<(NODE, String)>)
{
   let pHere = if bLift && pModel.Is_Bare ()
   {
      pParent
   }
   else
   {
      let pNode = Open_Node (pHost, pParent, pModel);

      if !pNode.IsValid ()
      {
         pHost.Console ().Error (&format! ("sceneloader: node was not created ({})", pModel.sName));
         return;
      }

      if !pModel.sGlb.is_empty ()
      {
         pHost.Console ().Info (&format! ("sceneloader: {}  {}", pModel.sName, pModel.sGlb));
         aLoad.push ((pNode, pModel.sGlb.clone ()));
      }

      pNode
   };

   for pChild in &pModel.aChild
   {
      Open_Model (pHost, pHere, pChild, false, aLoad);
   }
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
         pHost.Console ().Error (&format! ("sceneloader: {sError} ({})", pLoad.sUrl));
         pLoad.aGlb.clone ()
      }
   };

   if Attach (pLoad.pNode, &aOut)
   {
      pHost.Console ().Info (&format! ("sceneloader: {} textures on {}", aPair.len (), pLoad.sUrl));
   }
   else
   {
      pHost.Console ().Error (&format! ("sceneloader: model was not accepted ({})", pLoad.sUrl));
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
      pHost.Console ().Error (&format! ("sceneloader: model was not loaded ({nStatus} {sError}) {}", pLoad.sUrl));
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
               pHost.Console ().Error (&format! ("sceneloader: texture request was refused ({sUrl})"));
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
         pHost.Console ().Error (&format! ("sceneloader: {sError} ({})", pLoad.sUrl));
         Finish_Load (pHost, pLoad);
      }
   }
}

fn Finish (pHost: &HOST, pJob: &mut JOB)
{
   if pJob.bBuilt
   {
      return;
   }

   pJob.bBuilt = true;

   let aMeta: Vec<(String, String)> = pJob.aMeta.iter ().map (|pMeta| (pMeta.sUrl.clone (), pMeta.sBody.clone ())).collect ();
   let aPair: Vec<(&str, &str)> = aMeta.iter ().map (|(sUrl, sBody)| (sUrl.as_str (), sBody.as_str ())).collect ();

   let pBuild: BUILD = match Assemble (&pJob.sScene, &pJob.sSceneUrl, pJob.bYUp, &aPair)
   {
      Ok (pBuild) => pBuild,
      Err (sError) =>
      {
         pHost.Console ().Error (&format! ("sceneloader: {sError}"));
         return;
      }
   };

   for sWarning in &pBuild.aWarning
   {
      pHost.Console ().Warn (&format! ("sceneloader: {sWarning}"));
   }

   pHost.Console ().Info (&format! ("sceneloader: {} models from {}", pBuild.Root.Model_Count (), pJob.sSceneUrl));

   let mut aLoad = Vec::new ();

   Open_Model (pHost, pJob.pRoot, &pBuild.Root, true, &mut aLoad);

   for (pNode, sUrl) in aLoad
   {
      let twGlb = Issue (pHost, &sUrl, 60_000);

      if twGlb == 0
      {
         pHost.Console ().Error (&format! ("sceneloader: model request was refused ({sUrl})"));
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

impl INSTANCE for SCENELOADER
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
         pHost.Console ().Error ("sceneloader: root node was not created");
         return;
      }

      let twScene = Issue (pHost, &sSceneUrl, 30_000);

      if twScene == 0
      {
         pHost.Console ().Error (&format! ("sceneloader: scene request was refused ({sSceneUrl})"));
         return;
      }

      pHost.Console ().Info (&format! ("sceneloader: loading {sSceneUrl}"));

      Replace (JOB
      {
         twFabricIx: pHost.Index (),
         sSceneUrl,
         bYUp,
         pRoot,
         twScene,
         bSceneDone: false,
         bBuilt: false,
         sScene: String::new (),
         aMeta: Vec::new (),
         aLoad: Vec::new (),
      });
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
            pHost.Console ().Error (&format! ("sceneloader: scene was not loaded ({nStatus} {sError}) {}", pJob.sSceneUrl));
            return;
         }

         pJob.sScene = sText;

         match Metadata_Urls (&pJob.sScene, &pJob.sSceneUrl)
         {
            Err (sError) => pHost.Console ().Error (&format! ("sceneloader: {sError}")),

            Ok (aUrl) if aUrl.is_empty () => Finish (pHost, pJob),

            Ok (aUrl) =>
            {
               for sUrl in aUrl
               {
                  let twMeta = Issue (pHost, &sUrl, 30_000);

                  if twMeta == 0
                  {
                     pHost.Console ().Error (&format! ("sceneloader: metadata request was refused ({sUrl})"));
                  }

                  pJob.aMeta.push (META
                  {
                     twRequestIx: twMeta,
                     sUrl,
                     sBody: String::new (),
                     bDone: twMeta == 0,
                  });
               }

               if pJob.aMeta.iter ().all (|pMeta| pMeta.bDone)
               {
                  Finish (pHost, pJob);
               }
            }
         }
      }
      else if pJob.aMeta.iter ().any (|pMeta| pMeta.twRequestIx == twRequestIx && !pMeta.bDone)
      {
         if let Some (pMeta) = pJob.aMeta.iter_mut ().find (|pMeta| pMeta.twRequestIx == twRequestIx && !pMeta.bDone)
         {
            let sText = String::from_utf8 (aBody).unwrap_or_default ();

            if sText.is_empty ()
            {
               pHost.Console ().Error (&format! ("sceneloader: metadata was not loaded ({nStatus} {sError}) {}", pMeta.sUrl));
            }

            pMeta.sBody = sText;
            pMeta.bDone = true;
         }

         if pJob.aMeta.iter ().all (|pMeta| pMeta.bDone)
         {
            Finish (pHost, pJob);
         }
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
               pHost.Console ().Error (&format! ("sceneloader: texture was not loaded ({nStatus} {sError}) {}", pTex.sName));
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
         Drop_Job (&pOld);
      }
   }
}

sneeze::instance! (SCENELOADER);
