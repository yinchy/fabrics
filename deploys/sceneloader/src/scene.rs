//! RP1 scene-action documents, turned into a Sneeze node tree.
//!
//! A scene file lives under a folder such as `/res/action/`. Model
//! `resourceReference` paths are not relative to that folder. They are
//! relative to its parent (`/res/`), so `glb/tiles/a.glb` is a sibling tree
//! of `action/`. A reference that ends in `metadata.json` names LOD files in
//! that metadata file's own folder; the placed model is LOD0.
//!
//! The action document is Y-up, the same frame as glTF. Sneeze converts every
//! glTF root by Rx(+90), which sends (x, y, z) to (x, -z, y). Each node's
//! translation, rotation, and scale is conjugated by that same turn so a
//! child stays in its parent's frame and the mesh conversion is not applied
//! twice.

#![allow(non_snake_case, non_camel_case_types)]
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use nanoserde::DeJson;

const RX_HALF: f64 = std::f64::consts::FRAC_1_SQRT_2;
const Q_RX: [f64; 4] = [RX_HALF, 0.0, 0.0, RX_HALF];
const Q_RX_INV: [f64; 4] = [-RX_HALF, 0.0, 0.0, RX_HALF];

#[derive(DeJson, Default)]
#[nserde(default)]
struct ACTION_DOC
{
   body: ACTION_BODY,
}

#[derive(DeJson, Default)]
#[nserde(default)]
struct ACTION_BODY
{
   blueprint: BLUEPRINT,
}

#[derive(DeJson, Default)]
#[nserde(default)]
struct BLUEPRINT
{
   #[nserde(rename = "blueprintType")]
   sBlueprintType: String,

   #[nserde(rename = "resourceReference")]
   sResourceReference: String,

   #[nserde(rename = "resourceName")]
   sResourceName: String,

   pos: Vec<f64>,
   rot: Vec<f64>,
   scale: Vec<f64>,

   #[nserde(rename = "objectBounds")]
   aObjectBounds: Vec<f64>,

   children: Vec<BLUEPRINT>,
}

#[derive(DeJson, Default)]
#[nserde(default)]
struct META_DOC
{
   lods: Vec<META_LOD>,
}

#[derive(DeJson, Default)]
#[nserde(default)]
struct META_LOD
{
   file: String,
}

enum KIND
{
   None,
   Glb,
   Metadata,
   Action,
}

pub struct MODEL
{
   pub sName: String,
   pub sGlb: String,
   pub aPosition: [f64; 3],
   pub aRotation: [f64; 4],
   pub aScale: [f64; 3],
   pub aBound: [f64; 3],
   pub aChild: Vec<MODEL>,
}

pub struct BUILD
{
   pub Root: MODEL,
   pub aWarning: Vec<String>,
}

impl MODEL
{
   pub fn Is_Bare (&self) -> bool
   {
      self.sGlb.is_empty ()
         && self.aPosition == [0.0, 0.0, 0.0]
         && self.aRotation == [0.0, 0.0, 0.0, 1.0]
         && self.aScale == [1.0, 1.0, 1.0]
         && self.aBound == [0.0, 0.0, 0.0]
   }

   pub fn Model_Count (&self) -> usize
   {
      let nHere = if self.sGlb.is_empty () { 0 } else { 1 };

      self.aChild.iter ().fold (nHere, |nCount, pChild| nCount + pChild.Model_Count ())
   }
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

// Parent of the action file's folder. `.../res/action/scene.json` -> `.../res/`.
pub fn Res_Root (sActionUrl: &str) -> String
{
   let sDir = Directory (sActionUrl);

   Directory (sDir.trim_end_matches ('/'))
}

pub fn Join (sBase: &str, sRelative: &str) -> String
{
   let sRelative = sRelative.trim ().replace ('\\', "/");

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

pub fn Metadata_Urls (sScene: &str, sActionUrl: &str) -> Result<Vec<String>, String>
{
   let pDoc = Parse (sScene)?;
   let sResRoot = Res_Root (sActionUrl);
   let mut aUrl = Vec::new ();

   Collect (&pDoc.body.blueprint, &sResRoot, &mut aUrl);

   Ok (aUrl)
}

pub fn Assemble (sScene: &str, sActionUrl: &str, bYUp: bool, aMeta: &[(&str, &str)]) -> Result<BUILD, String>
{
   let pDoc = Parse (sScene)?;
   let sResRoot = Res_Root (sActionUrl);
   let mut aWarning = Vec::new ();

   match Keep (&pDoc.body.blueprint, &sResRoot, bYUp, aMeta, &mut aWarning)
   {
      Some (Root) => Ok (BUILD { Root, aWarning }),
      None => Err ("scene has no model nodes".to_string ()),
   }
}

fn Parse (sScene: &str) -> Result<ACTION_DOC, String>
{
   ACTION_DOC::deserialize_json (sScene).map_err (|err| format! ("scene json: {err:?}"))
}

fn Collect (pNode: &BLUEPRINT, sResRoot: &str, aUrl: &mut Vec<String>)
{
   if Is_Physical (&pNode.sBlueprintType)
   {
      if let KIND::Metadata = Classify (&pNode.sResourceReference)
      {
         let sUrl = Join (sResRoot, pNode.sResourceReference.trim ());

         if !aUrl.iter ().any (|sHave| sHave == &sUrl)
         {
            aUrl.push (sUrl);
         }
      }
   }

   for pChild in &pNode.children
   {
      Collect (pChild, sResRoot, aUrl);
   }
}

fn Keep (pNode: &BLUEPRINT, sResRoot: &str, bYUp: bool, aMeta: &[(&str, &str)], aWarning: &mut Vec<String>) -> Option<MODEL>
{
   let bPhysical = Is_Physical (&pNode.sBlueprintType);
   let mut aChild = Vec::new ();

   for pChild in &pNode.children
   {
      if let Some (pKept) = Keep (pChild, sResRoot, bYUp, aMeta, aWarning)
      {
         aChild.push (pKept);
      }
   }

   let sName = Label (pNode);
   let sGlb = if bPhysical { Glb_Url (pNode, sResRoot, aMeta, aWarning, &sName) } else { String::new () };
   let Place = Place_Of (pNode, bYUp);

   if sGlb.is_empty () && aChild.is_empty ()
   {
      return None;
   }

   Some (MODEL
   {
      sName,
      sGlb,
      aPosition: Place.aPosition,
      aRotation: Place.aRotation,
      aScale: Place.aScale,
      aBound: Place.aBound,
      aChild,
   })
}

struct PLACE
{
   aPosition: [f64; 3],
   aRotation: [f64; 4],
   aScale: [f64; 3],
   aBound: [f64; 3],
}

fn Place_Of (pNode: &BLUEPRINT, bYUp: bool) -> PLACE
{
   let aPosition = Take3 (&pNode.pos, [0.0, 0.0, 0.0]);
   let aRotation = if pNode.rot.len () >= 4
   {
      [pNode.rot[0], pNode.rot[1], pNode.rot[2], pNode.rot[3]]
   }
   else
   {
      [0.0, 0.0, 0.0, 1.0]
   };
   let aScale = if pNode.scale.len () >= 3
   {
      [pNode.scale[0], pNode.scale[1], pNode.scale[2]]
   }
   else
   {
      [1.0, 1.0, 1.0]
   };
   let aBound = Take3 (&pNode.aObjectBounds, [0.0, 0.0, 0.0]);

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

fn Glb_Url (pNode: &BLUEPRINT, sResRoot: &str, aMeta: &[(&str, &str)], aWarning: &mut Vec<String>, sName: &str) -> String
{
   let sRef = pNode.sResourceReference.trim ();

   match Classify (sRef)
   {
      KIND::Glb => Join (sResRoot, sRef),

      KIND::Metadata =>
      {
         let sMeta = Join (sResRoot, sRef);

         match aMeta.iter ().find (|(sUrl, _)| *sUrl == sMeta)
         {
            Some ((_, sBody)) if !sBody.trim ().is_empty () =>
            {
               match Lod0 (sBody)
               {
                  Some (sFile) => Join (&Directory (&sMeta), &sFile),
                  None =>
                  {
                     aWarning.push (format! ("{sName}: no LOD0 in {sMeta}"));
                     String::new ()
                  }
               }
            }

            _ =>
            {
               aWarning.push (format! ("{sName}: metadata was not loaded ({sMeta})"));
               String::new ()
            }
         }
      }

      KIND::Action | KIND::None => String::new (),
   }
}

fn Lod0 (sBody: &str) -> Option<String>
{
   let pDoc = META_DOC::deserialize_json (sBody).ok ()?;
   let mut sFirst = String::new ();

   for pLod in &pDoc.lods
   {
      let sFile = pLod.file.trim ();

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

fn Is_Physical (sType: &str) -> bool
{
   let sType = sType.trim ();

   sType.is_empty () || sType.eq_ignore_ascii_case ("physical")
}

fn Classify (sReference: &str) -> KIND
{
   let sTrim = sReference.trim ();

   if sTrim.is_empty ()
   {
      return KIND::None;
   }

   let sLower = sTrim.to_ascii_lowercase ();

   if sLower.starts_with ("action:")
   {
      return KIND::Action;
   }

   let sPath = sLower.split (['?', '#']).next ().unwrap_or (&sLower);

   if sPath.ends_with (".metadata.json")
   {
      KIND::Metadata
   }
   else if sPath.ends_with (".glb")
   {
      KIND::Glb
   }
   else
   {
      KIND::None
   }
}

fn Label (pNode: &BLUEPRINT) -> String
{
   let sName = pNode.sResourceName.trim ();
   let bPlain = !sName.is_empty () && !sName.contains ('/') && !sName.contains ('\\');

   if bPlain
   {
      sName.to_string ()
   }
   else if !pNode.sResourceReference.trim ().is_empty ()
   {
      Stem (&pNode.sResourceReference)
   }
   else if !sName.is_empty ()
   {
      Stem (sName)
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

fn Take3 (aValue: &[f64], aDefault: [f64; 3]) -> [f64; 3]
{
   if aValue.len () >= 3
   {
      [aValue[0], aValue[1], aValue[2]]
   }
   else
   {
      aDefault
   }
}

fn Conjugate (q: [f64; 4]) -> [f64; 4]
{
   if q == [0.0, 0.0, 0.0, 1.0]
   {
      return q;
   }

   Normalize (Mul (Q_RX, Mul (q, Q_RX_INV)))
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

fn Normalize (q: [f64; 4]) -> [f64; 4]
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

   const ACTION: &str = "https://cdn.rp1.com/res/action/scAtrium02h.json";

   fn Near (dA: f64, dB: f64) -> bool
   {
      (dA - dB).abs () < 1.0e-9
   }

   fn Near3 (a: [f64; 3], b: [f64; 3]) -> bool
   {
      Near (a[0], b[0]) && Near (a[1], b[1]) && Near (a[2], b[2])
   }

   fn Near4 (a: [f64; 4], b: [f64; 4]) -> bool
   {
      Near (a[0], b[0]) && Near (a[1], b[1]) && Near (a[2], b[2]) && Near (a[3], b[3])
   }

   #[test]
   fn res_root_is_the_parent_of_the_action_folder ()
   {
      assert_eq! (Res_Root (ACTION), "https://cdn.rp1.com/res/");
      assert_eq! (Res_Root ("https://cdn.rp1.com/res/action/scAtrium02h.json?v=2"), "https://cdn.rp1.com/res/");
      assert_eq! (
         Directory ("https://cdn.rp1.com/res/glb/tiles/atriumG.metadata.json"),
         "https://cdn.rp1.com/res/glb/tiles/"
      );
   }

   #[test]
   fn join_resolves_sibling_models_and_dot_segments ()
   {
      assert_eq! (
         Join ("https://cdn.rp1.com/res/", "glb/tiles/something.glb"),
         "https://cdn.rp1.com/res/glb/tiles/something.glb"
      );
      assert_eq! (
         Join ("https://cdn.rp1.com/res/glb/tiles/", "atriumG.LOD0.glb"),
         "https://cdn.rp1.com/res/glb/tiles/atriumG.LOD0.glb"
      );
      assert_eq! (
         Join ("https://cdn.rp1.com/res/glb/tiles/", "../other.glb"),
         "https://cdn.rp1.com/res/glb/other.glb"
      );
      assert_eq! (
         Join ("https://cdn.rp1.com/res/", "https://cdn.example/a.glb"),
         "https://cdn.example/a.glb"
      );
   }

   #[test]
   fn yaw_about_y_becomes_yaw_about_z ()
   {
      let q = Conjugate ([0.0, 0.30901693742377667, 0.0, 0.9510565347997088]);

      assert! (Near4 (q, [0.0, 0.0, 0.30901693742377667, 0.9510565347997088]));
      assert! (Near4 (Mul (Q_RX, Q_RX_INV), [0.0, 0.0, 0.0, 1.0]));
      assert_eq! (Conjugate ([0.0, 0.0, 0.0, 1.0]), [0.0, 0.0, 0.0, 1.0]);
   }

   #[test]
   fn direct_glb_is_placed_and_actions_are_skipped ()
   {
      let sScene = r#"{
         "body": { "blueprint": { "blueprintType": "physical", "children": [
            { "blueprintType": "physical", "resourceReference": "glb/tiles/chair.glb",
              "pos": [1, 2, 3], "scale": [1, 4, 5] },
            { "blueprintType": "physical", "resourceReference": "action://pointlight",
              "resourceName": "Lamp", "pos": [0, 9, 0] }
         ]}}
      }"#;

      assert! (Metadata_Urls (sScene, ACTION).unwrap ().is_empty ());

      let pUp = Assemble (sScene, ACTION, true, &[]).unwrap ();
      assert! (pUp.Root.Is_Bare ());
      assert_eq! (pUp.Root.aChild.len (), 1);
      assert_eq! (pUp.Root.aChild[0].sGlb, "https://cdn.rp1.com/res/glb/tiles/chair.glb");
      assert! (Near3 (pUp.Root.aChild[0].aPosition, [1.0, -3.0, 2.0]));
      assert! (Near3 (pUp.Root.aChild[0].aScale, [1.0, 5.0, 4.0]));

      let pRaw = Assemble (sScene, ACTION, false, &[]).unwrap ();
      assert! (Near3 (pRaw.Root.aChild[0].aPosition, [1.0, 2.0, 3.0]));
      assert! (Near3 (pRaw.Root.aChild[0].aScale, [1.0, 4.0, 5.0]));
   }

   #[test]
   fn metadata_uses_lod0_even_when_it_is_not_first ()
   {
      let sScene = r#"{
         "body": { "blueprint": { "children": [
            { "blueprintType": "physical", "resourceName": "Chair",
              "resourceReference": "glb/tiles/chair.metadata.json" }
         ]}}
      }"#;
      let sMeta = "https://cdn.rp1.com/res/glb/tiles/chair.metadata.json";
      let sBody = r#"{"lods":[{"file":"chair.LOD1.glb"},{"file":"chair.LOD0.glb"}]}"#;
      let aMeta = [(sMeta, sBody)];
      let pBuild = Assemble (sScene, ACTION, true, &aMeta).unwrap ();

      assert_eq! (Metadata_Urls (sScene, ACTION).unwrap (), vec![sMeta.to_string ()]);
      assert! (pBuild.aWarning.is_empty ());
      assert_eq! (pBuild.Root.aChild.len (), 1);
      assert_eq! (pBuild.Root.aChild[0].sName, "Chair");
      assert_eq! (pBuild.Root.aChild[0].sGlb, "https://cdn.rp1.com/res/glb/tiles/chair.LOD0.glb");
   }

   #[test]
   fn atrium_places_lod0_under_converted_parents ()
   {
      let sScene = include_str! ("../fixtures/scAtrium02h.json");
      let aUrl = Metadata_Urls (sScene, ACTION).unwrap ();
      let sAtrium = include_str! ("../fixtures/atriumG.metadata.json");
      let sBoard1 = include_str! ("../fixtures/billboard01c.metadata.json");
      let sBoard2 = include_str! ("../fixtures/billboard02a.metadata.json");
      let aMeta: Vec<(&str, &str)> = aUrl.iter ().map (|sUrl|
      {
         let sBody = if sUrl.contains ("atriumG") { sAtrium }
            else if sUrl.contains ("billboard01c") { sBoard1 }
            else { sBoard2 };

         (sUrl.as_str (), sBody)
      }).collect ();

      assert_eq! (aUrl, vec![
         "https://cdn.rp1.com/res/glb/tiles/atriumG.metadata.json",
         "https://cdn.rp1.com/res/glb/tiles/billboard01c.metadata.json",
         "https://cdn.rp1.com/res/glb/tiles/billboard02a.metadata.json",
      ]);

      let pBuild = Assemble (sScene, ACTION, true, &aMeta).unwrap ();

      assert! (pBuild.aWarning.is_empty ());
      assert! (pBuild.Root.Is_Bare ());
      assert_eq! (pBuild.Root.Model_Count (), 3);
      assert_eq! (pBuild.Root.aChild.len (), 2);

      let pAtrium = &pBuild.Root.aChild[0];
      assert_eq! (pAtrium.sName, "atriumG");
      assert_eq! (pAtrium.sGlb, "https://cdn.rp1.com/res/glb/tiles/atriumG.LOD0.glb");
      assert! (pAtrium.aChild.is_empty ());
      assert! (Near3 (pAtrium.aPosition, [0.0, 0.0, 0.0]));
      assert! (Near4 (pAtrium.aRotation, [0.0, 0.0, 0.0, 1.0]));
      assert! (Near3 (pAtrium.aScale, [1.0, 1.0, 1.0]));
      assert! (Near3 (pAtrium.aBound, [51.974998474121094, 89.75829315185547, 23.000539779663086]));

      let pRoot = &pBuild.Root.aChild[1];
      assert_eq! (pRoot.sName, "billboardRoot");
      assert! (pRoot.sGlb.is_empty ());
      assert! (Near3 (pRoot.aPosition, [2.0, -78.0, 0.0]));
      assert! (Near3 (pRoot.aScale, [3.0, 3.0, 3.0]));
      assert! (Near4 (pRoot.aRotation, [0.0, 0.0, 0.30901693742377667, 0.9510565347997088]));
      assert_eq! (pRoot.aChild.len (), 2);

      let pLeft = &pRoot.aChild[0];
      assert_eq! (pLeft.sName, "billboard01c");
      assert_eq! (pLeft.sGlb, "https://cdn.rp1.com/res/glb/tiles/billboard01c.LOD0.glb");
      assert! (Near3 (pLeft.aPosition, [-2.5, 0.0, 0.0]));
      assert! (Near4 (pLeft.aRotation, [0.0, 0.0, 0.3826834323650898, 0.9238795325112867]));

      let pRight = &pRoot.aChild[1];
      assert_eq! (pRight.sName, "billboard02a");
      assert_eq! (pRight.sGlb, "https://cdn.rp1.com/res/glb/tiles/billboard02a.LOD0.glb");
      assert! (Near3 (pRight.aPosition, [2.5, 0.0, 0.0]));
      assert! (Near4 (pRight.aRotation, [0.0, 0.0, -0.3826834323650898, 0.9238795325112867]));
   }
}
