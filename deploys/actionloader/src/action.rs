//! RP1 action documents, turned into the Sneeze nodes this host can draw.
//!
//! A scene file lives under a folder such as `/res/action/`. Model and action
//! paths are relative to that folder's parent (`/res/`). `action://scene`
//! loads `resourceName` and parents that blueprint here. `action://pointlight`,
//! `action://showtext`, and a `rotator` or `motor` that carries `rotSpeed`
//! become a light, a panel, and a spin. Any other `action://` word is reported
//! and does not grow a node of its own.
//!
//! The action document is Y-up, the same frame as glTF. Sneeze converts every
//! glTF root by Rx(+90), which sends (x, y, z) to (x, -z, y). Each node's
//! translation, rotation, scale, and spin axis is conjugated by that same turn.
//!
//! A motor's `parent` count starts at the extra object Wonderland hangs under
//! the blueprint node. This tree has no extra object, so a count of 1 is this
//! node and a count of 2 is its parent.

#![allow(non_snake_case, non_camel_case_types)]
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use serde_json::Value;

const RX_HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;
const Q_RX: [f64; 4] = [RX_HALF, 0.0, 0.0, RX_HALF];
const Q_RX_INV: [f64; 4] = [-RX_HALF, 0.0, 0.0, RX_HALF];
// Maps the new panel frame (front +X, right +Y, up +Z) onto the old one
// (front +Z, right +X, up +Y): local X to Z, Y to X, Z to Y.
const Q_PANEL: [f64; 4] = [-0.5, -0.5, -0.5, 0.5];
const DEPTH_MAX: usize = 16;

#[derive(Clone, Debug)]
pub struct GLYPH
{
   pub sRml: String,
   pub nWidth: u32,
   pub nHeight: u32,
   pub dWidth: f64,
   pub dHeight: f64,
   pub sAlign: String,
}

#[derive(Clone, Debug)]
pub enum KIND
{
   Empty,
   Model (String),
   Light
   {
      dwColor: u32,
      fBrightness: f32,
   },
   Text (GLYPH),
}

#[derive(Clone, Debug)]
pub struct SPIN
{
   pub aAxis: [f64; 3],
   pub dDegPerSec: f64,
}

#[derive(Clone, Debug)]
pub struct ITEM
{
   pub sName: String,
   pub aPosition: [f64; 3],
   pub aRotation: [f64; 4],
   pub aScale: [f64; 3],
   pub aBound: [f64; 3],
   pub Kind: KIND,
   pub Spin: Option<SPIN>,
   Motor: Option<MOTOR>,
   pub aChild: Vec<ITEM>,
}

pub struct BUILD
{
   pub Root: ITEM,
   pub aWarning: Vec<String>,
}

#[derive(Clone, Debug)]
struct MOTOR
{
   nClimb: usize,
   dDegPerSec: f64,
   aAxis: [f64; 3],
   bSwitch: bool,
   sName: String,
   sFile: String,
}

pub fn Directory (sUrl: &str) -> String
{
   let sBare = sUrl.split (['?', '#']).next ().unwrap_or (sUrl);
   let sTrim = sBare.trim_end_matches ('/');

   match sTrim.rfind ('/')
   {
      Some (nCut) => format! ("{}/", &sTrim[..nCut]),
      None => format! ("{sTrim}/"),
   }
}

pub fn Res_Root (sActionUrl: &str) -> String
{
   let sDir = Directory (sActionUrl);

   Directory (sDir.trim_end_matches ('/'))
}

pub fn Join (sBase: &str, sRelative: &str) -> String
{
   let sRelative = Encode (&sRelative.trim ().replace ('\\', "/"));

   if sRelative.contains ("://")
   {
      return Collapse (&sRelative);
   }

   let sBase = sBase.trim ();
   let sPrefix = if sBase.ends_with ('/') { sBase.to_string () } else { format! ("{sBase}/") };
   let sRelative = sRelative.trim_start_matches ('/');

   Collapse (&format! ("{sPrefix}{sRelative}"))
}

pub fn File_Stem (sUrl: &str) -> String
{
   Stem (sUrl)
}

pub fn Pending (sScene: &str, sActionUrl: &str, aDoc: &[(&str, &str)]) -> Result<Vec<String>, String>
{
   let pRoot = Parse (sScene)?;
   let Some (pBlueprint) = Blueprint (&pRoot) else { return Err ("scene has no blueprint".to_string ()) };
   let mut aUrl = Vec::new ();
   let mut aStack = Vec::new ();

   Enter_Needs (pBlueprint, sActionUrl, aDoc, &mut aStack, &mut aUrl, &mut Vec::new ());
   aUrl.sort ();
   aUrl.dedup ();

   Ok (aUrl)
}

pub fn Assemble (sScene: &str, sActionUrl: &str, bYUp: bool, aDoc: &[(&str, &str)]) -> Result<BUILD, String>
{
   let pRoot = Parse (sScene)?;
   let Some (pBlueprint) = Blueprint (&pRoot) else { return Err ("scene has no blueprint".to_string ()) };
   let mut aWarning = Vec::new ();
   let mut aStack = Vec::new ();
   let mut Root = Enter_Keep (pBlueprint, sActionUrl, bYUp, aDoc, &mut aStack, &mut aWarning).unwrap_or_else (Item_Empty);

   Resolve (&mut Root, &mut aWarning);
   Prune (&mut Root);

   Ok (BUILD { Root, aWarning })
}

impl ITEM
{
   pub fn Model_Count (&self) -> usize
   {
      let nHere = if matches! (self.Kind, KIND::Model (_)) { 1 } else { 0 };

      self.aChild.iter ().fold (nHere, |nCount, pChild| nCount + pChild.Model_Count ())
   }

   pub fn Light_Count (&self) -> usize
   {
      let nHere = if matches! (self.Kind, KIND::Light { .. }) { 1 } else { 0 };

      self.aChild.iter ().fold (nHere, |nCount, pChild| nCount + pChild.Light_Count ())
   }

   pub fn Text_Count (&self) -> usize
   {
      let nHere = if matches! (self.Kind, KIND::Text (_)) { 1 } else { 0 };

      self.aChild.iter ().fold (nHere, |nCount, pChild| nCount + pChild.Text_Count ())
   }

   pub fn Spin_Count (&self) -> usize
   {
      let nHere = if self.Spin.is_some () { 1 } else { 0 };

      self.aChild.iter ().fold (nHere, |nCount, pChild| nCount + pChild.Spin_Count ())
   }
}

fn Item_Empty () -> ITEM
{
   ITEM
   {
      sName: "Scene".to_string (),
      aPosition: [0.0, 0.0, 0.0],
      aRotation: [0.0, 0.0, 0.0, 1.0],
      aScale: [1.0, 1.0, 1.0],
      aBound: [0.0, 0.0, 0.0],
      Kind: KIND::Empty,
      Spin: None,
      Motor: None,
      aChild: Vec::new (),
   }
}

fn Parse (sScene: &str) -> Result<Value, String>
{
   serde_json::from_str (sScene).map_err (|err| format! ("scene json: {err}"))
}

fn Blueprint (pDoc: &Value) -> Option<&Value>
{
   pDoc.get ("body").and_then (|pBody| pBody.get ("blueprint")).or_else (|| pDoc.get ("blueprint"))
}

fn Payload<'a> (aDoc: &'a [(&str, &str)], sUrl: &str) -> Option<Value>
{
   let sBody = aDoc.iter ().find (|(sHave, _)| *sHave == sUrl)?.1;

   if sBody.trim ().is_empty ()
   {
      return None;
   }

   let pDoc = serde_json::from_str::<Value> (sBody).ok ()?;

   Some (pDoc.get ("body").cloned ().unwrap_or (pDoc))
}

fn Enter_Needs (pNode: &Value, sActionUrl: &str, aDoc: &[(&str, &str)], aStack: &mut Vec<String>, aUrl: &mut Vec<String>, aWarning: &mut Vec<String>)
{
   if aStack.iter ().any (|sHave| sHave == sActionUrl)
   {
      aWarning.push (format! ("scene repeats itself ({sActionUrl})"));
      return;
   }

   if aStack.len () >= DEPTH_MAX
   {
      aWarning.push (format! ("scene nesting stopped at {DEPTH_MAX} ({sActionUrl})"));
      return;
   }

   aStack.push (sActionUrl.to_string ());
   Needs (pNode, sActionUrl, aDoc, aStack, aUrl, aWarning);
   aStack.pop ();
}

fn Needs (pNode: &Value, sActionUrl: &str, aDoc: &[(&str, &str)], aStack: &mut Vec<String>, aUrl: &mut Vec<String>, aWarning: &mut Vec<String>)
{
   let sRes = Res_Root (sActionUrl);
   let bPhysical = Is_Physical (Text (pNode, "blueprintType"));

   if bPhysical
   {
      if let Some (sWord) = Action_Word (Text (pNode, "resourceReference"))
      {
         if Needs_Body (&sWord)
         {
            let sName = Text (pNode, "resourceName");

            if !sName.is_empty ()
            {
               let sUrl = Join (&sRes, sName);

               if sWord == "scene"
               {
                  if let Some (pBody) = Payload (aDoc, &sUrl)
                  {
                     if let Some (pChild) = pBody.get ("blueprint")
                     {
                        Enter_Needs (pChild, &sUrl, aDoc, aStack, aUrl, aWarning);
                     }
                  }
                  else if !aDoc.iter ().any (|(sHave, _)| *sHave == &sUrl) && !aUrl.iter ().any (|sHave| sHave == &sUrl)
                  {
                     aUrl.push (sUrl);
                  }
               }
               else if !aDoc.iter ().any (|(sHave, _)| *sHave == &sUrl) && !aUrl.iter ().any (|sHave| sHave == &sUrl)
               {
                  aUrl.push (sUrl);
               }
            }
         }
      }
      else if Classify (Text (pNode, "resourceReference")) == CLASS::Metadata
      {
         let sUrl = Join (&sRes, Text (pNode, "resourceReference"));

         if !aDoc.iter ().any (|(sHave, _)| *sHave == &sUrl) && !aUrl.iter ().any (|sHave| sHave == &sUrl)
         {
            aUrl.push (sUrl);
         }
      }
   }

   if let Some (aChild) = pNode.get ("children").and_then (|pChild| pChild.as_array ())
   {
      for pChild in aChild
      {
         Needs (pChild, sActionUrl, aDoc, aStack, aUrl, aWarning);
      }
   }
}

fn Enter_Keep (pNode: &Value, sActionUrl: &str, bYUp: bool, aDoc: &[(&str, &str)], aStack: &mut Vec<String>, aWarning: &mut Vec<String>) -> Option<ITEM>
{
   if aStack.iter ().any (|sHave| sHave == sActionUrl)
   {
      aWarning.push (format! ("scene repeats itself ({sActionUrl})"));
      return None;
   }

   if aStack.len () >= DEPTH_MAX
   {
      aWarning.push (format! ("scene nesting stopped at {DEPTH_MAX} ({sActionUrl})"));
      return None;
   }

   aStack.push (sActionUrl.to_string ());
   let pItem = Keep (pNode, sActionUrl, bYUp, aDoc, aStack, aWarning);

   aStack.pop ();
   pItem
}

fn Keep (pNode: &Value, sActionUrl: &str, bYUp: bool, aDoc: &[(&str, &str)], aStack: &mut Vec<String>, aWarning: &mut Vec<String>) -> Option<ITEM>
{
   let sRes = Res_Root (sActionUrl);
   let bPhysical = Is_Physical (Text (pNode, "blueprintType"));
   let sName = Label (pNode);
   let Place = Place_Of (pNode, bYUp);
   let mut aChild = Vec::new ();
   let mut Kind = KIND::Empty;
   let mut Motor = None;

   if bPhysical
   {
      if let Some (sWord) = Action_Word (Text (pNode, "resourceReference"))
      {
         match Op (&sWord)
         {
            OP::Scene =>
            {
               let sData = Text (pNode, "resourceName");
               let sUrl = if sData.is_empty () { String::new () } else { Join (&sRes, sData) };

               if sUrl.is_empty ()
               {
                  aWarning.push (format! ("{sName}: scene has no data file"));
               }
               else if let Some (pBody) = Payload (aDoc, &sUrl)
               {
                  if let Some (pBlueprint) = pBody.get ("blueprint")
                  {
                     if let Some (pKept) = Enter_Keep (pBlueprint, &sUrl, bYUp, aDoc, aStack, aWarning)
                     {
                        aChild.push (pKept);
                     }
                  }
                  else
                  {
                     aWarning.push (format! ("{sName}: scene has no blueprint ({sUrl})"));
                  }
               }
               else
               {
                  aWarning.push (format! ("{sName}: scene was not loaded ({sUrl})"));
               }
            }

            OP::Light => Kind = Light_Of (pNode, &sRes, aDoc, aWarning, &sName),

            OP::Text => Kind = Text_Of (pNode, &sRes, aDoc, aWarning, &sName),

            OP::Motor => Motor = Motor_Of (pNode, &sRes, bYUp, aDoc, aWarning, &sName),

            OP::Skip =>
            {
               let sData = Text (pNode, "resourceName");
               let sWhere = if sData.is_empty () { format! ("action://{sWord}") } else { sData.to_string () };

               aWarning.push (format! ("{sName}: {sWord} is not supported ({sWhere})"));
            }
         }
      }
      else
      {
         let sGlb = Glb_Url (pNode, &sRes, aDoc, aWarning, &sName);

         if !sGlb.is_empty ()
         {
            Kind = KIND::Model (sGlb);
         }
      }
   }

   if let Some (aNode) = pNode.get ("children").and_then (|pChild| pChild.as_array ())
   {
      for pChild in aNode
      {
         if let Some (pKept) = Keep (pChild, sActionUrl, bYUp, aDoc, aStack, aWarning)
         {
            aChild.push (pKept);
         }
      }
   }

   let mut pItem = ITEM
   {
      sName,
      aPosition: Place.aPosition,
      aRotation: Place.aRotation,
      aScale: Place.aScale,
      aBound: Place.aBound,
      Kind,
      Spin: None,
      Motor,
      aChild,
   };

   if matches! (pItem.Kind, KIND::Text (_))
   {
      Lay_Text (&mut pItem, pNode, bYUp);
   }

   Some (pItem)
}

fn Resolve (pRoot: &mut ITEM, aWarning: &mut Vec<String>)
{
   let mut aHit = Vec::new ();

   Collect_Motor (pRoot, &mut Vec::new (), &mut aHit);

   for (aPath, pMotor) in aHit
   {
      if pMotor.bSwitch
      {
         aWarning.push (format! ("{}: motor switch is not supported ({})", pMotor.sName, pMotor.sFile));
      }

      if pMotor.dDegPerSec == 0.0
      {
         if !pMotor.bSwitch
         {
            aWarning.push (format! ("{}: motor has no rotSpeed ({})", pMotor.sName, pMotor.sFile));
         }

         continue;
      }

      let mut aTarget = aPath;
      let mut bOver = false;

      for _ in 0..pMotor.nClimb
      {
         if aTarget.pop ().is_none ()
         {
            bOver = true;
            break;
         }
      }

      if bOver
      {
         aWarning.push (format! ("{}: motor parent is above the scene ({})", pMotor.sName, pMotor.sFile));
         continue;
      }

      if let Some (pTarget) = At (pRoot, &aTarget)
      {
         pTarget.Spin = Some (SPIN { aAxis: pMotor.aAxis, dDegPerSec: pMotor.dDegPerSec });
      }
   }

   Clear_Motor (pRoot);
}

fn Collect_Motor (pNode: &ITEM, aPath: &mut Vec<usize>, aHit: &mut Vec<(Vec<usize>, MOTOR)>)
{
   if let Some (pMotor) = &pNode.Motor
   {
      aHit.push ((aPath.clone (), pMotor.clone ()));
   }

   for (nIz, pChild) in pNode.aChild.iter ().enumerate ()
   {
      aPath.push (nIz);
      Collect_Motor (pChild, aPath, aHit);
      aPath.pop ();
   }
}

fn At<'a> (pNode: &'a mut ITEM, aPath: &[usize]) -> Option<&'a mut ITEM>
{
   let mut pHere = pNode;

   for nIz in aPath
   {
      pHere = pHere.aChild.get_mut (*nIz)?;
   }

   Some (pHere)
}

fn Clear_Motor (pNode: &mut ITEM)
{
   pNode.Motor = None;

   for pChild in &mut pNode.aChild
   {
      Clear_Motor (pChild);
   }
}

fn Prune (pNode: &mut ITEM)
{
   for pChild in &mut pNode.aChild
   {
      Prune (pChild);
   }

   pNode.aChild.retain (|pChild| pChild.Spin.is_some () || !matches! (pChild.Kind, KIND::Empty) || !pChild.aChild.is_empty ());
}

fn Light_Of (pNode: &Value, sRes: &str, aDoc: &[(&str, &str)], aWarning: &mut Vec<String>, sName: &str) -> KIND
{
   let sFile = Text (pNode, "resourceName");
   let sUrl = if sFile.is_empty () { String::new () } else { Join (sRes, sFile) };

   if sUrl.is_empty ()
   {
      aWarning.push (format! ("{sName}: pointlight has no data file"));
      return KIND::Empty;
   }

   let Some (pBody) = Payload (aDoc, &sUrl) else
   {
      aWarning.push (format! ("{sName}: pointlight data was not loaded ({sUrl})"));
      return KIND::Empty;
   };

   let Some (aColor) = pBody.get ("color").and_then (|pColor| pColor.as_array ()) else
   {
      aWarning.push (format! ("{sName}: pointlight has no color ({sFile})"));
      return KIND::Empty;
   };

   if aColor.len () < 3
   {
      aWarning.push (format! ("{sName}: pointlight has no color ({sFile})"));
      return KIND::Empty;
   }

   if pBody.get ("timeofday").and_then (|pFlag| pFlag.as_bool ()).unwrap_or (false)
   {
      aWarning.push (format! ("{sName}: timeofday is not supported; the light stays on ({sFile})"));
   }

   let dwColor = (Byte (Num (&aColor[0])) << 16) | (Byte (Num (&aColor[1])) << 8) | Byte (Num (&aColor[2]));
   let fBrightness = if aColor.len () >= 4 { Num (&aColor[3]) as f32 } else { 1.0 };

   KIND::Light { dwColor, fBrightness }
}

fn Text_Of (pNode: &Value, sRes: &str, aDoc: &[(&str, &str)], aWarning: &mut Vec<String>, sName: &str) -> KIND
{
   let sFile = Text (pNode, "resourceName");
   let sUrl = if sFile.is_empty () { String::new () } else { Join (sRes, sFile) };

   if sUrl.is_empty ()
   {
      aWarning.push (format! ("{sName}: showtext has no data file"));
      return KIND::Empty;
   }

   let Some (pBody) = Payload (aDoc, &sUrl) else
   {
      aWarning.push (format! ("{sName}: showtext data was not loaded ({sUrl})"));
      return KIND::Empty;
   };

   let Some (sText) = pBody.get ("text").and_then (|pText| pText.as_str ()) else
   {
      aWarning.push (format! ("{sName}: showtext has no text ({sFile})"));
      return KIND::Empty;
   };

   let sAlign = pBody.get ("align").and_then (|pAlign| pAlign.as_str ()).unwrap_or ("").to_string ();
   let (dWidth, dHeight, nWidth, nHeight) = Glyph_Size (sText);

   KIND::Text (GLYPH { sRml: Rml (sText, &sAlign, nHeight), nWidth, nHeight, dWidth, dHeight, sAlign })
}

fn Motor_Of (pNode: &Value, sRes: &str, bYUp: bool, aDoc: &[(&str, &str)], aWarning: &mut Vec<String>, sName: &str) -> Option<MOTOR>
{
   let sFile = Text (pNode, "resourceName");
   let sUrl = if sFile.is_empty () { String::new () } else { Join (sRes, sFile) };
   let sFile = if sFile.is_empty () { format! ("action://{}", Action_Word (Text (pNode, "resourceReference")).unwrap_or_else (|| "motor".to_string ())) } else { sFile.to_string () };

   if sUrl.is_empty ()
   {
      aWarning.push (format! ("{sName}: motor has no data file"));
      return None;
   }

   let Some (pBody) = Payload (aDoc, &sUrl) else
   {
      aWarning.push (format! ("{sName}: motor data was not loaded ({sUrl})"));
      return None;
   };

   let nParent = pBody.get ("parent").and_then (|pParent| pParent.as_f64 ()).unwrap_or (0.0);
   let nClimb = if nParent >= 1.0 { nParent as usize - 1 } else { 0 };
   let bSwitch = pBody.get ("switchID").and_then (|pId| pId.as_f64 ()).unwrap_or (0.0) != 0.0;

   Some (MOTOR
   {
      nClimb,
      dDegPerSec: pBody.get ("rotSpeed").and_then (|pSpeed| pSpeed.as_f64 ()).unwrap_or (0.0),
      aAxis: Axis_Of (&pBody, bYUp),
      bSwitch,
      sName: sName.to_string (),
      sFile,
   })
}

fn Glb_Url (pNode: &Value, sRes: &str, aDoc: &[(&str, &str)], aWarning: &mut Vec<String>, sName: &str) -> String
{
   let sRef = Text (pNode, "resourceReference");

   match Classify (sRef)
   {
      CLASS::Glb => Join (sRes, sRef),

      CLASS::Metadata =>
      {
         let sMeta = Join (sRes, sRef);

         match Payload (aDoc, &sMeta)
         {
            Some (pBody) =>
            {
               match Lod0 (&pBody)
               {
                  Some (sFile) => Join (&Directory (&sMeta), &sFile),
                  None =>
                  {
                     aWarning.push (format! ("{sName}: no LOD0 in {sMeta}"));
                     String::new ()
                  }
               }
            }

            None =>
            {
               aWarning.push (format! ("{sName}: metadata was not loaded ({sMeta})"));
               String::new ()
            }
         }
      }

      CLASS::Action | CLASS::None => String::new (),
   }
}

fn Lod0 (pBody: &Value) -> Option<String>
{
   let aLod = pBody.get ("lods")?.as_array ()?;
   let mut sFirst = String::new ();

   for pLod in aLod
   {
      let sFile = pLod.get ("file").and_then (|pFile| pFile.as_str ()).unwrap_or ("").trim ();

      if sFile.is_empty ()
      {
         continue;
      }

      if sFirst.is_empty ()
      {
         sFirst = sFile.to_string ();
      }

      if sFile.to_ascii_lowercase ().contains ("lod0")
      {
         return Some (sFile.to_string ());
      }
   }

   if sFirst.is_empty () { None } else { Some (sFirst) }
}

fn Needs_Body (sWord: &str) -> bool
{
   matches! (Op (sWord), OP::Scene | OP::Light | OP::Text | OP::Motor)
}

enum OP
{
   Scene,
   Light,
   Text,
   Motor,
   Skip,
}

fn Op (sWord: &str) -> OP
{
   match sWord
   {
      "scene" => OP::Scene,
      "pointlight" => OP::Light,
      "showtext" => OP::Text,
      "rotator" | "motor" => OP::Motor,
      _ => OP::Skip,
   }
}

fn Action_Word (sReference: &str) -> Option<String>
{
   let sLower = sReference.trim ().to_ascii_lowercase ();

   if !sLower.starts_with ("action://")
   {
      return None;
   }

   let sRest = &sLower["action://".len ()..];
   let sFile = sRest.rsplit (['/', '\\']).next ().unwrap_or (sRest);
   let sFile = sFile.split (['?', '#']).next ().unwrap_or (sFile);
   let sStem = sFile.strip_suffix (".json").unwrap_or (sFile);

   if sStem.is_empty () { None } else { Some (sStem.to_string ()) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CLASS
{
   None,
   Glb,
   Metadata,
   Action,
}

fn Classify (sReference: &str) -> CLASS
{
   let sTrim = sReference.trim ();

   if sTrim.is_empty ()
   {
      return CLASS::None;
   }

   let sLower = sTrim.to_ascii_lowercase ();

   if sLower.starts_with ("action://")
   {
      return CLASS::Action;
   }

   let sPath = sLower.split (['?', '#']).next ().unwrap_or (&sLower);

   if sPath.ends_with (".metadata.json")
   {
      CLASS::Metadata
   }
   else if sPath.ends_with (".glb")
   {
      CLASS::Glb
   }
   else
   {
      CLASS::None
   }
}

fn Is_Physical (sType: &str) -> bool
{
   let sType = sType.trim ();

   sType.is_empty () || sType.eq_ignore_ascii_case ("physical")
}

fn Label (pNode: &Value) -> String
{
   let sName = Text (pNode, "resourceName");

   if !sName.is_empty ()
   {
      Stem (sName)
   }
   else if !Text (pNode, "resourceReference").is_empty ()
   {
      Stem (Text (pNode, "resourceReference"))
   }
   else
   {
      "Node".to_string ()
   }
}

fn Stem (sReference: &str) -> String
{
   let sFile = sReference.rsplit (['/', '\\']).next ().unwrap_or (sReference).trim ();
   let sFile = sFile.split (['?', '#']).next ().unwrap_or (sFile);
   let sLower = sFile.to_ascii_lowercase ();
   let nCut = if sLower.ends_with (".metadata.json")
   {
      ".metadata.json".len ()
   }
   else if sLower.ends_with (".glb")
   {
      ".glb".len ()
   }
   else if sLower.ends_with (".json")
   {
      ".json".len ()
   }
   else
   {
      0
   };
   let sStem = &sFile[..sFile.len () - nCut];

   if sStem.is_empty () { "Model".to_string () } else { sStem.to_string () }
}

fn Text<'a> (pNode: &'a Value, sKey: &str) -> &'a str
{
   pNode.get (sKey).and_then (|pValue| pValue.as_str ()).unwrap_or ("").trim ()
}

fn Num (pValue: &Value) -> f64
{
   pValue.as_f64 ().unwrap_or (0.0)
}

fn Byte (dValue: f64) -> u32
{
   (dValue.clamp (0.0, 1.0) * 255.0).round () as u32
}

struct PLACE
{
   aPosition: [f64; 3],
   aRotation: [f64; 4],
   aScale: [f64; 3],
   aBound: [f64; 3],
}

fn Place_Of (pNode: &Value, bYUp: bool) -> PLACE
{
   let aPosition = Take3 (pNode.get ("pos"), [0.0, 0.0, 0.0]);
   let aRotation = match pNode.get ("rot").and_then (|pRot| pRot.as_array ())
   {
      Some (aRot) if aRot.len () >= 4 => [Num (&aRot[0]), Num (&aRot[1]), Num (&aRot[2]), Num (&aRot[3])],
      _ => [0.0, 0.0, 0.0, 1.0],
   };
   let aScale = Take3 (pNode.get ("scale"), [1.0, 1.0, 1.0]);
   let aBound = Take3 (pNode.get ("objectBounds"), [0.0, 0.0, 0.0]);

   if !bYUp
   {
      return PLACE { aPosition, aRotation, aScale, aBound };
   }

   PLACE
   {
      aPosition: [aPosition[0], -aPosition[2], aPosition[1]],
      aRotation: Conjugate (aRotation),
      aScale: [aScale[0], aScale[2], aScale[1]],
      aBound: [aBound[0], aBound[2], aBound[1]],
   }
}

fn Take3 (pValue: Option<&Value>, aDefault: [f64; 3]) -> [f64; 3]
{
   match pValue.and_then (|pValue| pValue.as_array ())
   {
      Some (aValue) if aValue.len () >= 3 => [Num (&aValue[0]), Num (&aValue[1]), Num (&aValue[2])],
      _ => aDefault,
   }
}

fn Axis_Of (pBody: &Value, bYUp: bool) -> [f64; 3]
{
   let aAxis = Take3 (pBody.get ("axis"), [0.0, 1.0, 0.0]);
   let aAxis = if bYUp { [aAxis[0], -aAxis[2], aAxis[1]] } else { aAxis };

   Normalize3 (aAxis)
}

fn Normalize3 (aAxis: [f64; 3]) -> [f64; 3]
{
   let dLength = (aAxis[0] * aAxis[0] + aAxis[1] * aAxis[1] + aAxis[2] * aAxis[2]).sqrt ();

   if dLength < 1.0e-12
   {
      [0.0, 0.0, 1.0]
   }
   else
   {
      [aAxis[0] / dLength, aAxis[1] / dLength, aAxis[2] / dLength]
   }
}

fn Conjugate (q: [f64; 4]) -> [f64; 4]
{
   if q == [0.0, 0.0, 0.0, 1.0]
   {
      return q;
   }

   Normalize4 (Mul (Q_RX, Mul (q, Q_RX_INV)))
}

fn Mul (a: [f64; 4], b: [f64; 4]) -> [f64; 4]
{
   [
      a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
      a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
      a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
      a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
   ]
}

fn Normalize4 (q: [f64; 4]) -> [f64; 4]
{
   let dLength = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt ();

   if dLength < 1.0e-12
   {
      [0.0, 0.0, 0.0, 1.0]
   }
   else
   {
      [q[0] / dLength, q[1] / dLength, q[2] / dLength, q[3] / dLength]
   }
}

// One line of Wonderland text, in the text node's local metres, before its
// scale. The sign meshes are about a metre tall; the authored scales (about
// 0.4 on a kiosk, about 4 on a finger post) then bring the glyphs up to the
// lettering on those meshes.
const LINE_H: f64 = 0.10;
const CHAR_EM: f64 = 0.62;

fn Glyph_Size (sText: &str) -> (f64, f64, u32, u32)
{
   let aLine: Vec<&str> = sText.split ('\n').collect ();
   let nLines = aLine.len ().max (1);
   let nCols = aLine.iter ().map (|sLine| sLine.chars ().count ()).max ().unwrap_or (1).max (1);
   let dH = nLines as f64 * LINE_H;
   let dW = nCols as f64 * LINE_H * CHAR_EM;
   let nHeight = ((64 * nLines) as u32).clamp (64, 1024);
   let nWidth = ((nHeight as f64) * (dW / dH)).round ().clamp (64.0, 2048.0) as u32;

   (dW, dH, nWidth, nHeight)
}

fn Lay_Text (pItem: &mut ITEM, pNode: &Value, bYUp: bool)
{
   let KIND::Text (pGlyph) = &pItem.Kind else { return };
   let dW = pGlyph.dWidth;
   let dH = pGlyph.dHeight;
   let sAlign = pGlyph.sAlign.clone ();
   let qAuth = match pNode.get ("rot").and_then (|pRot| pRot.as_array ())
   {
      Some (aRot) if aRot.len () >= 4 => [Num (&aRot[0]), Num (&aRot[1]), Num (&aRot[2]), Num (&aRot[3])],
      _ => [0.0, 0.0, 0.0, 1.0],
   };

   // Words were authored in the Y-up XY plane. The old panel used that same
   // frame (width X, height Y, front +Z), and Sneeze did not spin it by
   // Rx(+90) the way it spins a glTF, so the old node rotation was Rx * q.
   // The panel now faces +X, with width along Y and height along Z, and it
   // stands on its origin. Q_PANEL turns the new frame onto the old one, and
   // the origin is dropped by half the height so the centre stays put.
   let qOld = if bYUp { Normalize4 (Mul (Q_RX, qAuth)) } else { qAuth };
   let qPanel = Normalize4 (Mul (qOld, Q_PANEL));
   let aScale = Take3 (pNode.get ("scale"), [1.0, 1.0, 1.0]);
   let sUpper = sAlign.to_ascii_uppercase ();
   let dX = if sUpper.contains ("LEFT") { dW * 0.5 } else if sUpper.contains ("RIGHT") { -dW * 0.5 } else { 0.0 };
   let dY = if sUpper.contains ("TOP") { -dH * 0.5 } else if sUpper.contains ("BOTTOM") { dH * 0.5 } else { 0.0 };
   let aNudge = Rotate_Vec (qPanel, [0.0, dX, dY - dH * 0.5]);

   pItem.aRotation = qPanel;
   pItem.aScale = aScale;
   pItem.aBound = [0.0, dW, dH];
   pItem.aPosition[0] += aNudge[0];
   pItem.aPosition[1] += aNudge[1];
   pItem.aPosition[2] += aNudge[2];
}

fn Rotate_Vec (q: [f64; 4], v: [f64; 3]) -> [f64; 3]
{
   let qv = [v[0], v[1], v[2], 0.0];
   let qi = [-q[0], -q[1], -q[2], q[3]];
   let r = Mul (Mul (q, qv), qi);

   [r[0], r[1], r[2]]
}

fn Rml (sText: &str, sAlign: &str, nHeight: u32) -> String
{
   let sUpper = sAlign.to_ascii_uppercase ();
   let sHoriz = if sUpper.contains ("RIGHT") { "right" } else if sUpper.contains ("LEFT") { "left" } else { "center" };
   let nLines = sText.split ('\n').count ().max (1) as u32;
   let nLine = (nHeight / nLines).max (1);
   let nFont = ((nLine as f64) * 1.44).round ().max (1.0) as u32;
   let dShare = 100.0 / nLines as f64;
   let mut sLines = String::new ();

   for sLine in sText.split ('\n')
   {
      sLines.push_str (&format! ("<div class='line'>{}</div>", Xml (sLine)));
   }

   format! (
      "<rml><head><style>\
       body {{ display: block; width: 100%; height: 100%; margin: 0; padding: 0; \
                background-color: rgba(0,0,0,0); font-family: Inter; color: #ffffff; }}\
       .line {{ display: block; width: 100%; height: {share}%; margin: 0; padding: 0; overflow: visible; \
                text-align: {horiz}; font-size: {font}px; line-height: {line}px; }}\
       </style></head><body>{lines}</body></rml>",
      share = dShare,
      horiz = sHoriz,
      font = nFont,
      line = nLine,
      lines = sLines
   )
}

fn Xml (sText: &str) -> String
{
   sText.replace ('&', "&amp;").replace ('<', "&lt;").replace ('>', "&gt;")
}

fn Encode (sText: &str) -> String
{
   let mut sOut = String::new ();

   for cChar in sText.chars ()
   {
      if cChar == ' '
      {
         sOut.push_str ("%20");
      }
      else
      {
         sOut.push (cChar);
      }
   }

   sOut
}

fn Collapse (sUrl: &str) -> String
{
   let Some (nScheme) = sUrl.find ("://") else { return sUrl.to_string () };
   let nRest = nScheme + 3;
   let sScheme = &sUrl[..nRest];
   let sRest = &sUrl[nRest..];
   let nPath = sRest.find ('/').unwrap_or (sRest.len ());
   let sHost = &sRest[..nPath];
   let sPathAndMore = if nPath < sRest.len () { &sRest[nPath..] } else { "" };
   let sPathOnly = sPathAndMore.split (['?', '#']).next ().unwrap_or ("");
   let sTail = &sPathAndMore[sPathOnly.len ()..];
   let mut aSeg = Vec::new ();

   for sSeg in sPathOnly.split ('/')
   {
      if sSeg.is_empty () || sSeg == "."
      {
         continue;
      }

      if sSeg == ".."
      {
         aSeg.pop ();
      }
      else
      {
         aSeg.push (sSeg);
      }
   }

   let mut sOut = format! ("{sScheme}{sHost}");

   for sSeg in aSeg
   {
      sOut.push ('/');
      sOut.push_str (sSeg);
   }

   sOut.push_str (sTail);
   sOut
}

#[cfg(test)]
mod tests
{
   use super::*;

   const ACTION: &str = "https://cdn.rp1.com/res/action/scStartZone.json";

   fn Near (dA: f64, dB: f64) -> bool
   {
      (dA - dB).abs () < 1.0e-6
   }

   #[test]
   fn join_encodes_spaces_and_keeps_the_res_root ()
   {
      assert_eq! (Res_Root (ACTION), "https://cdn.rp1.com/res/");
      assert_eq! (
         Join ("https://cdn.rp1.com/res/", "glb/tiles/Beta Lot NW.metadata.json"),
         "https://cdn.rp1.com/res/glb/tiles/Beta%20Lot%20NW.metadata.json"
      );
   }

   #[test]
   fn start_zone_fragment_places_models_lights_text_and_warns ()
   {
      let sScene = r#"{
         "body": { "blueprint": { "resourceName": "Landing", "children": [
            { "resourceReference": "glb/tiles/stage.glb", "pos": [1, 2, 3], "scale": [1, 4, 5] },
            { "resourceName": "action/signlight.json", "resourceReference": "action://pointlight", "pos": [0, 10, 0] },
            { "resourceName": "action/liNightLightBig.json", "resourceReference": "action://pointlight" },
            { "resourceName": "action/txtIntro.json", "resourceReference": "action://showtext" },
            { "resourceName": "action/collTestData.json", "resourceReference": "action://collider" },
            { "resourceName": "pivot", "children": [
               { "resourceName": "action/roLighthouse.json", "resourceReference": "action://rotator" },
               { "resourceReference": "glb/tiles/lamp.glb" }
            ]},
            { "resourceName": "motorTarget", "children": [
               { "resourceName": "action/motorswitch1.json", "resourceReference": "action://motor", "children": [
                  { "resourceReference": "glb/tiles/rapier.glb" }
               ]}
            ]}
         ]}}
      }"#;
      let sLight = "https://cdn.rp1.com/res/action/signlight.json";
      let sNight = "https://cdn.rp1.com/res/action/liNightLightBig.json";
      let sText = "https://cdn.rp1.com/res/action/txtIntro.json";
      let sSpin = "https://cdn.rp1.com/res/action/roLighthouse.json";
      let sSwitch = "https://cdn.rp1.com/res/action/motorswitch1.json";
      let aDoc = [
         (sLight, r#"{"body":{"color":[0.2,0.8,1,30]}}"#),
         (sNight, r#"{"body":{"color":[1,0.9,0.8,400],"timeofday":true}}"#),
         (sText, r#"{"body":{"text":"Welcome <RP1>","align":"CENTER,MIDDLE"}}"#),
         (sSpin, r#"{"body":{"parent":2,"rotSpeed":12,"axis":[0,1,0]}}"#),
         (sSwitch, r#"{"body":{"parent":1,"switchID":4,"switchBase":0,"switchRange":20}}"#),
      ];

      let aNeed = Pending (sScene, ACTION, &[]).unwrap ();

      assert! (aNeed.iter ().any (|sUrl| sUrl == sLight));
      assert! (aNeed.iter ().any (|sUrl| sUrl == sSpin));
      assert! (!aNeed.iter ().any (|sUrl| sUrl.contains ("collTest")));

      let pBuild = Assemble (sScene, ACTION, true, &aDoc).unwrap ();
      let sWarn = pBuild.aWarning.join ("\n");

      assert! (sWarn.contains ("collider is not supported"));
      assert! (sWarn.contains ("timeofday is not supported"));
      assert! (sWarn.contains ("motor switch is not supported"));
      assert_eq! (pBuild.Root.Model_Count (), 3);
      assert_eq! (pBuild.Root.Light_Count (), 2);
      assert_eq! (pBuild.Root.Text_Count (), 1);
      assert_eq! (pBuild.Root.Spin_Count (), 1);

      let pStage = pBuild.Root.aChild.iter ().find (|pChild| matches! (pChild.Kind, KIND::Model (_))).unwrap ();
      assert! (Near (pStage.aPosition[0], 1.0) && Near (pStage.aPosition[1], -3.0) && Near (pStage.aPosition[2], 2.0));
      assert! (Near (pStage.aScale[0], 1.0) && Near (pStage.aScale[1], 5.0) && Near (pStage.aScale[2], 4.0));

      let pSign = pBuild.Root.aChild.iter ().find (|pChild| pChild.sName == "signlight").unwrap ();
      match pSign.Kind
      {
         KIND::Light { dwColor, fBrightness } =>
         {
            assert_eq! (dwColor, 0x33CCFF);
            assert! (Near (fBrightness as f64, 30.0));
         }
         _ => panic! ("sign light"),
      }
      assert! (Near (pSign.aPosition[2], 10.0));

      let pIntro = pBuild.Root.aChild.iter ().find (|pChild| pChild.sName == "txtIntro").unwrap ();
      match &pIntro.Kind
      {
         KIND::Text (pGlyph) =>
         {
            assert! (pGlyph.sRml.contains ("Welcome &lt;RP1&gt;"));
            assert! (pGlyph.sRml.contains ("text-align: center"));
            assert! (pGlyph.sRml.contains ("rgba(0,0,0,0)"));
            assert! (pGlyph.sRml.contains ("font-size: 92px"));
            assert! (pGlyph.sRml.contains ("line-height: 64px"));
         }
         _ => panic! ("intro"),
      }
      assert! (Near (pIntro.aRotation[0], 0.0) && Near (pIntro.aRotation[1], 0.0));
      assert! (Near (pIntro.aRotation[2], -RX_HALF) && Near (pIntro.aRotation[3], RX_HALF));
      assert! (pIntro.aBound[0] == 0.0 && pIntro.aBound[1] < 2.0 && pIntro.aBound[2] < 1.0);
      assert! (Near (pIntro.aScale[0], 1.0) && Near (pIntro.aScale[1], 1.0) && Near (pIntro.aScale[2], 1.0));

      let pPivot = pBuild.Root.aChild.iter ().find (|pChild| pChild.sName == "pivot").unwrap ();
      let pSpin = pPivot.Spin.as_ref ().unwrap ();
      assert! (Near (pSpin.dDegPerSec, 12.0));
      assert! (Near (pSpin.aAxis[0], 0.0) && Near (pSpin.aAxis[1], 0.0) && Near (pSpin.aAxis[2], 1.0));
      assert! (pPivot.aChild.iter ().all (|pChild| pChild.Spin.is_none ()));

      let pMotor = pBuild.Root.aChild.iter ().find (|pChild| pChild.sName == "motorTarget").unwrap ();
      assert! (pMotor.Spin.is_none ());
      assert_eq! (pMotor.Model_Count (), 1);
   }

   #[test]
   fn nested_scene_is_parented_under_its_action_node ()
   {
      let sScene = r#"{
         "body": { "blueprint": { "children": [
            { "resourceName": "action/scLamppost.json", "resourceReference": "action://scene", "pos": [5, 0, 20] }
         ]}}
      }"#;
      let sNest = "https://cdn.rp1.com/res/action/scLamppost.json";
      let sMeta = "https://cdn.rp1.com/res/glb/tiles/lamppost.metadata.json";
      let sLight = "https://cdn.rp1.com/res/action/liStreetlight.json";
      let sNested = r#"{
         "body": { "blueprint": { "children": [
            { "resourceReference": "glb/tiles/lamppost.metadata.json" },
            { "resourceName": "action/liStreetlight.json", "resourceReference": "action://pointlight", "pos": [0, 7, 0] }
         ]}}
      }"#;
      let sMetaBody = r#"{"lods":[{"file":"lamppost.LOD1.glb"},{"file":"lamppost.LOD0.glb"}]}"#;
      let sLightBody = r#"{"body":{"color":[1,1,0.8,100],"timeofday":true}}"#;

      assert_eq! (Pending (sScene, ACTION, &[]).unwrap (), vec![sNest.to_string ()]);

      let aHave = [(sNest, sNested)];
      let mut aNext = Pending (sScene, ACTION, &aHave).unwrap ();

      aNext.sort ();
      assert_eq! (aNext, vec![sLight.to_string (), sMeta.to_string ()]);

      let aDoc = [(sNest, sNested), (sMeta, sMetaBody), (sLight, sLightBody)];
      let pBuild = Assemble (sScene, ACTION, true, &aDoc).unwrap ();
      let pPost = pBuild.Root.aChild.iter ().find (|pChild| pChild.sName == "scLamppost").unwrap ();

      assert! (Near (pPost.aPosition[0], 5.0) && Near (pPost.aPosition[1], -20.0) && Near (pPost.aPosition[2], 0.0));
      assert_eq! (pPost.Model_Count (), 1);
      assert_eq! (pPost.Light_Count (), 1);
      assert! (pBuild.aWarning.iter ().any (|sWarn| sWarn.contains ("timeofday")));

      let pModel = pPost.aChild.iter ().flat_map (|pChild| pChild.aChild.iter ()).find (|pChild| matches! (pChild.Kind, KIND::Model (_))).unwrap ();
      match &pModel.Kind
      {
         KIND::Model (sGlb) => assert_eq! (sGlb, "https://cdn.rp1.com/res/glb/tiles/lamppost.LOD0.glb"),
         _ => unreachable! (),
      }
   }

   #[test]
   fn atrium_asks_for_models_lights_and_the_rotator_only ()
   {
      let sScene = include_str! ("../../sceneloader/fixtures/scAtrium02h.json");
      let aUrl = Pending (sScene, "https://cdn.rp1.com/res/action/scAtrium02h.json", &[]).unwrap ();

      assert! (aUrl.iter ().any (|sUrl| sUrl.ends_with ("atriumG.metadata.json")));
      assert! (aUrl.iter ().any (|sUrl| sUrl.ends_with ("billboard01c.metadata.json")));
      assert! (aUrl.iter ().any (|sUrl| sUrl.ends_with ("billboard02a.metadata.json")));
      assert! (aUrl.iter ().any (|sUrl| sUrl.ends_with ("meetroomlight.json")));
      assert! (aUrl.iter ().any (|sUrl| sUrl.ends_with ("meetroomlightRED.json")));
      assert! (aUrl.iter ().any (|sUrl| sUrl.ends_with ("meetroomlightBLUE.json")));
      assert! (aUrl.iter ().any (|sUrl| sUrl.ends_with ("signlight.json")));
      assert! (aUrl.iter ().any (|sUrl| sUrl.ends_with ("roLighthouse.json")));
      assert! (!aUrl.iter ().any (|sUrl| sUrl.contains ("inAtrium") || sUrl.contains ("cldWelcome")));
      assert_eq! (aUrl.len (), 8);
   }
}
