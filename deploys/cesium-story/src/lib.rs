// Opens a shared Cesium ion story: its camera, and the 3D Tiles its first slide
// shows. Everything is read from ion and the tile provider directly.
//
// Settings, in the fabric's JSON:
//    Data.Story.sUrl      the story's viewer link, or just its id
// ?story=<link or id> on the fabric's URL overrides it. ?Position= on it keeps
// that camera instead of the story's.
//
// The story needs a tileset the engine can stream from a plain link, which is
// Google Photorealistic 3D Tiles. Tilesets that ion hosts itself want an access
// token on every tile, which the engine does not pass on; they are named in the
// console and left out. So are imagery and terrain.
//
// The credits ion names for what is shown stay in front of the camera.
//
// Build (from this directory):
//    cargo build --target wasm32-unknown-unknown --release --target-dir target
// Output: target/wasm32-unknown-unknown/release/cesium_story.wasm
// Copy that file next to cesium-story.json.

#![allow (non_snake_case, non_camel_case_types, dead_code)]

use serde_json::Value;
use sneeze::abi::{kSNEEZE_ABI_METHOD_VIEWPORT_POSITION_GET, kSNEEZE_ABI_METHOD_VIEWPORT_POSITION_SET, kSNEEZE_ABI_METHOD_VIEWPORT_ROTATION_GET, kSNEEZE_ABI_METHOD_VIEWPORT_ROTATION_SET, kSNEEZE_ABI_TYPE_VIEWPORT};
use sneeze::*;

const ION: &str = "https://api.cesium.com";
const REFERENCE_MAX: usize = 127;
const ID_LEN: usize = 36;

// The credits line. Lengths are in screen pixels at the default zoom, where the
// eye's focal length is FOCAL pixels; it sits CREDIT_DROP below the middle.
const FOCAL: f64 = 2688.0 * 0.35;
const CREDIT_WIDTH: u32 = 420;
const CREDIT_HEIGHT: u32 = 24;
const CREDIT_DROP: f64 = 210.0;
const CREDIT_HZ: i32 = 60;
const EARTH_A: f64 = 6378137.0;
const EARTH_B: f64 = 6356752.314245;

#[derive (Clone, Copy, PartialEq)]
enum STEP
{
   Token,
   Story,
   Endpoint,
}

struct ASSET
{
   sId:   String,
   sName: String,
}

struct APP
{
   twRequest: u64,
   eStep:     STEP,
   sStory:    String,
   sToken:    String,
   aAsset:    Vec<ASSET>,      // tilesets still to open; the last one is next
   aSpare:    Vec<ASSET>,      // in the story, but the slide says nothing about them
   pRoot:     Option<NODE>,
   aTileset:  Vec<NODE>,
   asCredit:  Vec<String>,
   pCredit:   Option<NODE>,
   twTimer:   u64,
   aPose:     [f64; 7],        // the camera the credits were last placed for
}

static mut APP_STATE: APP = APP
{
   twRequest: 0,
   eStep:     STEP::Token,
   sStory:    String::new (),
   sToken:    String::new (),
   aAsset:    Vec::new (),
   aSpare:    Vec::new (),
   pRoot:     None,
   aTileset:  Vec::new (),
   asCredit:  Vec::new (),
   pCredit:   None,
   twTimer:   0,
   aPose:     [0.0; 7],
};

struct CESIUM_STORY;

#[link (wasm_import_module = "Sneeze")]
extern "C"
{
   fn Call (nOffset: i32, nSize: i32) -> i64;
}

fn App () -> &'static mut APP
{
   unsafe { &mut *core::ptr::addr_of_mut! (APP_STATE) }
}

fn Log (pHost: &HOST, sText: &str)
{
   pHost.Console ().Log (&format! ("cesium-story: {}", sText));
}

fn Fail (pHost: &HOST, sText: &str)
{
   pHost.Console ().Error (&format! ("cesium-story: {}", sText));
}

// --- Settings ---------------------------------------------------------------

fn Data_Text (pHost: &HOST, sPath: &str) -> Option<String>
{
   pHost.Data ().Get (sPath)
      .map (|s| s.trim ().trim_matches ('"').replace ("\\/", "/"))
      .filter (|s| !s.is_empty ())
}

fn Query_Value (sHref: &str, sKey: &str) -> Option<String>
{
   let nQuery = sHref.find ('?')?;

   sHref[nQuery + 1..].split ('&')
      .filter_map (|sPair| sPair.split_once ('='))
      .find (|(sName, sValue)| sName.eq_ignore_ascii_case (sKey) && !sValue.is_empty ())
      .map (|(_, sValue)| sValue.to_string ())
}

fn Is_Id (aByte: &[u8]) -> bool
{
   aByte.iter ().enumerate ().all (|(i, b)| if matches! (i, 8 | 13 | 18 | 23) { *b == b'-' } else { b.is_ascii_hexdigit () })
}

// The first story id anywhere in a link, or in a bare id.
fn Story_Id (sText: &str) -> Option<String>
{
   sText.as_bytes ().windows (ID_LEN)
      .find (|aByte| Is_Id (aByte))
      .map (|aByte| String::from_utf8_lossy (aByte).to_lowercase ())
}

// --- Requests ---------------------------------------------------------------

fn Fetch (pHost: &HOST, pApp: &mut APP, eStep: STEP, sPath: &str)
{
   let sUrl = format! ("{}{}", ION, sPath);
   let pRequest = pHost.Network ().Request_Open (eSNEEZE_ABI_REQUEST_VERB::kSNEEZE_ABI_REQUEST_VERB_GET, &sUrl);

   if !pRequest.IsValid ()
   {
      Fail (pHost, &format! ("{} was not opened", sUrl));
      return;
   }

   pRequest.Header_Set ("Accept", "application/json");
   pRequest.Timeout_Set (30_000);

   if eStep != STEP::Token
   {
      pRequest.Header_Set ("Authorization", &format! ("Bearer {}", pApp.sToken));
   }

   if pRequest.Send ()
   {
      pApp.twRequest = pRequest.Index ();
      pApp.eStep = eStep;
   }
   else
   {
      Fail (pHost, &format! ("{} was not sent", sUrl));
      pRequest.Close ();
   }
}

fn Story_Start (pHost: &HOST, pApp: &mut APP)
{
   let sSetting = Query_Value (pHost.Location ().Href (), "story").or_else (|| Data_Text (pHost, "Story.sUrl")).unwrap_or_default ();

   let Some (sId) = Story_Id (&sSetting) else
   {
      Fail (pHost, &format! ("Data.Story.sUrl has no story id in it: \"{}\"", sSetting));
      return;
   };

   Log (pHost, &format! ("opening story {}", sId));
   pApp.sStory = sId;

   let sPath = format! ("/stories/{}/sharedToken", pApp.sStory);

   Fetch (pHost, pApp, STEP::Token, &sPath);
}

fn Asset_Next (pHost: &HOST, pApp: &mut APP)
{
   if pApp.aAsset.is_empty () && pApp.aTileset.is_empty ()
   {
      pApp.aAsset.append (&mut pApp.aSpare);
   }

   if let Some (pAsset) = pApp.aAsset.last ()
   {
      let sPath = format! ("/v1/assets/{}/endpoint", pAsset.sId);

      Fetch (pHost, pApp, STEP::Endpoint, &sPath);
   }
   else if pApp.aTileset.is_empty ()
   {
      Fail (pHost, "nothing to show. Add Google Photorealistic 3D Tiles to the story in Cesium ion, and save it");
   }
}

// --- Answers ----------------------------------------------------------------

fn Axes (jValue: &Value) -> Option<[f64; 3]>
{
   Some ([jValue["x"].as_f64 ()?, jValue["y"].as_f64 ()?, jValue["z"].as_f64 ()?])
}

fn Unit<const N: usize> (aValue: [f64; N]) -> Option<[f64; N]>
{
   let dSize = aValue.iter ().map (|d| d * d).sum::<f64> ().sqrt ();

   (dSize > 1e-9).then (|| aValue.map (|d| d / dSize))
}

// The quaternion that turns +X, the viewport's forward, to a direction.
fn Turn_To (aLook: [f64; 3]) -> Option<[f64; 4]>
{
   let aLook = Unit (aLook)?;

   Some (Unit ([0.0, -aLook[2], aLook[1], 1.0 + aLook[0]]).unwrap_or ([0.0, 0.0, 1.0, 0.0]))
}

fn Viewport_Set (pHost: &HOST, wMethod: u16, aValue: &[f64]) -> bool
{
   let nPayload = (8 + aValue.len () * 8) as u32;
   let mut aPacket: Vec<u8> = Vec::with_capacity (8 + nPayload as usize);

   aPacket.extend_from_slice (&kSNEEZE_ABI_TYPE_VIEWPORT.to_le_bytes ());
   aPacket.extend_from_slice (&wMethod.to_le_bytes ());
   aPacket.extend_from_slice (&nPayload.to_le_bytes ());
   aPacket.extend_from_slice (&pHost.Index ().to_le_bytes ());
   for dValue in aValue
   {
      aPacket.extend_from_slice (&dValue.to_le_bytes ());
   }

   unsafe { Call (aPacket.as_ptr () as i32, aPacket.len () as i32) == 1 }
}

fn Camera_Place (pHost: &HOST, jCamera: &Value)
{
   if Query_Value (pHost.Location ().Href (), "Position").is_some ()
   {
      return;
   }

   let bPlaced = match (Axes (&jCamera["position"]), Axes (&jCamera["direction"]).and_then (Turn_To))
   {
      (Some (aPosition), Some (aRotation)) =>
         Viewport_Set (pHost, kSNEEZE_ABI_METHOD_VIEWPORT_POSITION_SET, &aPosition)
         && Viewport_Set (pHost, kSNEEZE_ABI_METHOD_VIEWPORT_ROTATION_SET, &aRotation),
      _ => false,
   };

   if !bPlaced
   {
      Fail (pHost, "the camera was not placed");
   }
}

fn Story_Read (pHost: &HOST, pApp: &mut APP, jStory: &Value)
{
   let jFirst = &jStory["slides"]["ids"][0];
   let sFirst = jFirst.as_str ().map (|s| s.to_string ()).unwrap_or_else (|| jFirst.to_string ());
   let jSlide = &jStory["slides"]["byId"][sFirst.as_str ()];

   // The camera goes first: the host frames the scene itself if tiles appear
   // before a pose is set.
   Camera_Place (pHost, &jSlide["view"]["camera"]);

   for (sId, jSetting) in jSlide["assetSettings"].as_object ().into_iter ().flatten ()
   {
      let jAsset = &jStory["assets"]["byId"][sId.as_str ()];
      let sName = jAsset["name"].as_str ().unwrap_or (sId).to_string ();

      if jSetting["show"].as_bool () == Some (false)
      {
         continue;
      }

      if jAsset["type"].as_str () == Some ("3DTILES")
      {
         pApp.aAsset.push (ASSET { sId: sId.clone (), sName });
      }
      else
      {
         Log (pHost, &format! ("not shown: {} (not 3D Tiles)", sName));
      }
   }

   // ion can leave a dataset that was just added out of the slide's settings.
   // It is used when nothing the slide does show can be streamed.
   for (sId, jAsset) in jStory["assets"]["byId"].as_object ().into_iter ().flatten ()
   {
      if jAsset["type"].as_str () == Some ("3DTILES") && jSlide["assetSettings"][sId.as_str ()].is_null ()
      {
         pApp.aSpare.push (ASSET { sId: sId.clone (), sName: jAsset["name"].as_str ().unwrap_or (sId).to_string () });
      }
   }

   Asset_Next (pHost, pApp);
}

fn Tileset_Open (pHost: &HOST, pApp: &mut APP, sName: &str, sUrl: &str)
{
   if sUrl.len () > REFERENCE_MAX
   {
      Fail (pHost, &format! ("not shown: {} (its link is {} bytes; a node holds {})", sName, sUrl.len (), REFERENCE_MAX));
      return;
   }

   let Some (pRoot) = pApp.pRoot.as_ref () else { return };
   let sLabel: String = sName.chars ().filter (|c| c.is_ascii ()).take (40).collect ();
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Parent (pRoot.Class (), pRoot.ObjectIx ())
          .Name (&sLabel)
          .Reference (sUrl)
          .Position (0.0, 0.0, 0.0)
          .Rotation (0.0, 0.0, 0.0, 1.0)
          .Scale_Axes (1.0, 1.0, 1.0)
          .Bound (7000000.0, 7000000.0, 7000000.0);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if pNode.IsValid ()
   {
      // The link holds the provider's key, so only its name is logged.
      Log (pHost, &format! ("streaming {}", sName));
      pApp.aTileset.push (pNode);
   }
   else
   {
      Fail (pHost, &format! ("not shown: {} (its node was not created)", sName));
   }
}

// --- Credits ----------------------------------------------------------------

// What a credit says: its text, or its image's alt text.
fn Credit_Text (sHtml: &str) -> String
{
   let mut sText = String::new ();
   let mut bTag = false;

   for c in sHtml.chars ()
   {
      match c
      {
         '<' => bTag = true,
         '>' => bTag = false,
         _ if !bTag => sText.push (c),
         _ => {}
      }
   }

   if sText.trim ().is_empty ()
   {
      sText = sHtml.split_once ("alt=\"").and_then (|(_, s)| s.split_once ('"')).map (|(s, _)| s.to_string ()).unwrap_or_default ();
   }

   sText.trim ().replace ('<', "").replace ('>', "")
}

fn Credit_Add (pHost: &HOST, pApp: &mut APP, jEnd: &Value)
{
   for jCredit in jEnd["attributions"].as_array ().into_iter ().flatten ()
   {
      let sText = Credit_Text (jCredit["html"].as_str ().unwrap_or (""));

      if !sText.is_empty () && !pApp.asCredit.contains (&sText)
      {
         pApp.asCredit.push (sText);
      }
   }

   if pApp.asCredit.is_empty ()
   {
      return;
   }

   if pApp.pCredit.is_none ()
   {
      let Some (pRoot) = pApp.pRoot.as_ref () else { return };
      let mut pObject = SNEEZE_ABI_MAPOBJECT::Panel ();

      // sneeze 0.2.0 names no panel properties, so they are written over the
      // first fields of the same region: u16 width, u16 height, then u8
      // reserved, billboard (1 = face the camera), density, filter (2 = linear).
      pObject.Parent (pRoot.Class (), pRoot.ObjectIx ())
             .Name ("Credits")
             .Bound (0.0, CREDIT_WIDTH as f64 / FOCAL, CREDIT_HEIGHT as f64 / FOCAL)
             .Properties_Celestial (f32::from_bits (CREDIT_WIDTH | CREDIT_HEIGHT << 16), f32::from_bits (1 << 8 | 2 << 16 | 2 << 24), 0, 0.0, 0.0);

      let pNode = pHost.Fabric ().Node_Open (&pObject);

      if !pNode.IsValid ()
      {
         Fail (pHost, "the credits were not created");
         return;
      }

      pApp.pCredit = Some (pNode);
      pApp.twTimer = pHost.Timer ().Interval (CREDIT_HZ, eSNEEZE_ABI_TIMER_UNIT::kSNEEZE_ABI_TIMER_UNIT_HZ, 0);
   }

   if let Some (pCredit) = pApp.pCredit.as_ref ()
   {
      pCredit.Panel (&format! (
         "<rml><head><style>\
         body {{ width: 100%; height: 100%; font-family: Inter; font-size: 13dp; color: #ffffff; }}\
         div {{ display: block; width: 100%; height: 24dp; line-height: 24dp; text-align: center; background-color: rgba(0, 0, 0, 150); }}\
         </style></head><body><div>{}</div></body></rml>",
         pApp.asCredit.join ("  |  ").replace ('&', "&amp;")));
   }

   Credit_Place (pHost, pApp);
}

fn Viewport_Get<const N: usize> (pHost: &HOST, wMethod: u16) -> Option<[f64; N]>
{
   let mut aValue = [0.0f64; N];
   let nSize = (N * 8) as i32;
   let mut aPacket: Vec<u8> = Vec::with_capacity (24);

   aPacket.extend_from_slice (&kSNEEZE_ABI_TYPE_VIEWPORT.to_le_bytes ());
   aPacket.extend_from_slice (&wMethod.to_le_bytes ());
   aPacket.extend_from_slice (&16u32.to_le_bytes ());
   aPacket.extend_from_slice (&pHost.Index ().to_le_bytes ());
   aPacket.extend_from_slice (&(aValue.as_mut_ptr () as i32).to_le_bytes ());
   aPacket.extend_from_slice (&nSize.to_le_bytes ());

   let nResult = unsafe { Call (aPacket.as_ptr () as i32, aPacket.len () as i32) };
   let aValue = unsafe { core::ptr::read_volatile (&aValue) };

   (nResult == nSize as i64 && aValue.iter ().all (|d| d.is_finite ())).then_some (aValue)
}

// Keeps the credits in front of the camera. They stand further off the higher
// the camera is, where it also moves faster, so they hold still on the screen.
fn Credit_Place (pHost: &HOST, pApp: &mut APP)
{
   let Some (pCredit) = pApp.pCredit.as_ref () else { return };
   let Some (aEye) = Viewport_Get::<3> (pHost, kSNEEZE_ABI_METHOD_VIEWPORT_POSITION_GET) else { return };
   let Some ([dX, dY, dZ, dW]) = Viewport_Get::<4> (pHost, kSNEEZE_ABI_METHOD_VIEWPORT_ROTATION_GET) else { return };
   let aPose = [aEye[0], aEye[1], aEye[2], dX, dY, dZ, dW];

   if aPose == pApp.aPose
   {
      return;
   }

   let Some (aRadial) = Unit (aEye) else { return };
   let aLook = [1.0 - 2.0 * (dY * dY + dZ * dZ), 2.0 * (dX * dY + dW * dZ), 2.0 * (dX * dZ - dW * dY)];
   let dLevel: f64 = (0 .. 3).map (|i| aRadial[i] * aLook[i]).sum ();
   let Some (aUp) = Unit ([0, 1, 2].map (|i| aRadial[i] - aLook[i] * dLevel)) else { return };

   let dGround = 1.0 / ((aRadial[0].powi (2) + aRadial[1].powi (2)) / EARTH_A.powi (2) + aRadial[2].powi (2) / EARTH_B.powi (2)).sqrt ();
   let dHeight = aEye.iter ().map (|d| d * d).sum::<f64> ().sqrt () - dGround;
   let dAway = (dHeight * 0.1).clamp (2.0, 100_000.0);
   let aPlace = [0, 1, 2].map (|i| aEye[i] + dAway * (aLook[i] - aUp[i] * CREDIT_DROP / FOCAL));

   pCredit.Scale (dAway);
   pCredit.Position (aPlace[0], aPlace[1], aPlace[2]);
   pApp.aPose = aPose;
}

fn Endpoint_Read (pHost: &HOST, pApp: &mut APP, jEnd: &Value)
{
   if let Some (pAsset) = pApp.aAsset.pop ()
   {
      match jEnd["options"]["url"].as_str ()
      {
         Some (sUrl) =>
         {
            Tileset_Open (pHost, pApp, &pAsset.sName, sUrl);
            Credit_Add (pHost, pApp, jEnd);
         }

         None => Log (pHost, &format! ("not shown: {} (every tile needs an ion token)", pAsset.sName)),
      }
   }

   Asset_Next (pHost, pApp);
}

impl INSTANCE for CESIUM_STORY
{
   fn Open (pHost: &HOST)
   {
      let mut pRootObject = SNEEZE_ABI_MAPOBJECT::Physical ();
      pRootObject.Name ("Cesium story");

      let pRoot = pHost.Fabric ().Node_Root (&pRootObject);

      if !pRoot.IsValid ()
      {
         Fail (pHost, "root create failed");
         return;
      }

      let pApp = App ();

      pApp.pRoot = Some (pRoot);
      pApp.twRequest = 0;
      pApp.aAsset.clear ();
      pApp.aSpare.clear ();
      pApp.aTileset.clear ();
      Story_Start (pHost, pApp);
   }

   fn Request (pHost: &HOST, pRequest: REQUEST, bSuccess: bool)
   {
      let pApp = App ();

      if pRequest.Index () != pApp.twRequest
      {
         pRequest.Close ();
         return;
      }

      pApp.twRequest = 0;

      let nStatus = if bSuccess { pRequest.Status () } else { 0 };
      let jBody = if nStatus == 200 { serde_json::from_str::<Value> (&pRequest.Text ()).ok () } else { None };
      let sError = if bSuccess { format! ("HTTP {}", nStatus) } else { pRequest.Error () };

      pRequest.Close ();

      match (pApp.eStep, jBody)
      {
         (STEP::Token, Some (jBody)) =>
         {
            pApp.sToken = jBody["token"]["token"].as_str ().unwrap_or ("").to_string ();

            let sPath = format! ("/stories/{}", pApp.sStory);

            Fetch (pHost, pApp, STEP::Story, &sPath);
         }

         (STEP::Story, Some (jBody)) => Story_Read (pHost, pApp, &jBody),
         (STEP::Endpoint, Some (jBody)) => Endpoint_Read (pHost, pApp, &jBody),

         (STEP::Endpoint, None) =>
         {
            if let Some (pAsset) = pApp.aAsset.pop ()
            {
               Fail (pHost, &format! ("not shown: {} (ion answered {})", pAsset.sName, sError));
            }

            Asset_Next (pHost, pApp);
         }

         (_, None) => Fail (pHost, &format! ("story {} could not be read ({}). Is it shared?", pApp.sStory, sError)),
      }
   }

   fn Timer (pHost: &HOST, twTimerIx: u64, _qwParam: u64)
   {
      let pApp = App ();

      if twTimerIx == pApp.twTimer
      {
         Credit_Place (pHost, pApp);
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
      pApp.pCredit = None;
      pApp.asCredit.clear ();
      pApp.aPose = [0.0; 7];
      pApp.twRequest = 0;
      pApp.sToken.clear ();
      pApp.aAsset.clear ();
      pApp.aSpare.clear ();
      pApp.aTileset.clear ();
      pApp.pRoot = None;
   }
}

sneeze::instance! (CESIUM_STORY);
