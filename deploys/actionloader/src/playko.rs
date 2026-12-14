//! RP1 packs model textures beside the GLB, not inside it.
//!
//! `PLAYKO_EXTERNAL_WLE_MATERIAL` (see RP1Demo `Prefab.ts`) lists converted
//! materials whose `albedoTexture` and the other maps are filenames. Wonderland
//! loads `baseURL + filename`, where baseURL is the GLB's folder. The glTF
//! `images` and `textures` arrays are empty, so a loader that only reads
//! embedded images draws the mesh untextured. This packs those files into the
//! GLB as buffer-view images and points each primitive at a standard material.

#![allow(non_snake_case, non_camel_case_types)]
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::collections::HashMap;

use serde_json::{json, Value};

const EXT: &str = "PLAYKO_EXTERNAL_WLE_MATERIAL";

pub enum PREP
{
   Plain,
   External (Vec<String>),
}

pub fn Prep (aGlb: &[u8]) -> Result<PREP, String>
{
   let (aJson, _) = Split (aGlb)?;
   let pRoot: Value = serde_json::from_slice (&aJson).map_err (|err| format! ("glb json: {err}"))?;
   if Used (&pRoot).is_empty ()
   {
      return Ok (PREP::Plain);
   }

   Ok (PREP::External (Names (&pRoot)))
}

pub fn Embed (aGlb: &[u8], aImage: &[(&str, &[u8])]) -> Result<Vec<u8>, String>
{
   let (aJson, aBinChunk) = Split (aGlb)?;
   let mut pRoot: Value = serde_json::from_slice (&aJson).map_err (|err| format! ("glb json: {err}"))?;

   if Used (&pRoot).is_empty ()
   {
      return Ok (aGlb.to_vec ());
   }

   let aConv = Converted (&pRoot).ok_or_else (|| "scene materials are missing".to_string ())?.clone ();
   let mut aBin = Logical_Bin (&pRoot, &aBinChunk)?;
   let aHave: HashMap<&str, &[u8]> = aImage.iter ().filter (|(_, aByte)| !aByte.is_empty ()).map (|(sName, aByte)| (*sName, *aByte)).collect ();
   let mut mTex: HashMap<String, u64> = HashMap::new ();

   for sName in Names (&pRoot)
   {
      let Some (aByte) = aHave.get (sName.as_str ()).copied () else { continue };
      let nTex = Push_Image (&mut pRoot, &mut aBin, &sName, aByte)?;

      mTex.insert (sName, nTex);
   }

   Assign (&mut pRoot, &aConv, &mTex)?;
   Strip (&mut pRoot);

   let nBin = aBin.len ();
   let pBuffers = pRoot.as_object_mut ().unwrap ().entry ("buffers").or_insert_with (|| json! ([{}]));

   if let Some (pBuf) = pBuffers.get_mut (0).and_then (|pBuf| pBuf.as_object_mut ())
   {
      pBuf.insert ("byteLength".to_string (), json! (nBin));
   }

   Write (&pRoot, &aBin)
}

fn Names (pRoot: &Value) -> Vec<String>
{
   let Some (aConv) = Converted (pRoot) else { return Vec::new () };
   let mut aName = Vec::new ();

   for nMat in Used (pRoot)
   {
      let Some (pMat) = aConv.get (nMat) else { continue };

      for sKey in ["albedoTexture", "diffuseTexture", "normalTexture", "emissiveTexture", "roughnessMetallicTexture"]
      {
         if let Some (sFile) = pMat.get (sKey).and_then (|pValue| pValue.as_str ())
         {
            Remember (&mut aName, sFile);
         }
      }
   }

   aName
}

fn Remember (aName: &mut Vec<String>, sFile: &str)
{
   let sFile = sFile.trim ();

   if !sFile.is_empty () && !aName.iter ().any (|sHave| sHave == sFile)
   {
      aName.push (sFile.to_string ());
   }
}

fn Converted (pRoot: &Value) -> Option<&Vec<Value>>
{
   pRoot.get ("extensions")?.get (EXT)?.get ("convertedMaterials")?.as_array ()
}

fn Used (pRoot: &Value) -> Vec<usize>
{
   let mut aUsed = Vec::new ();
   let Some (aMesh) = pRoot.get ("meshes").and_then (|pValue| pValue.as_array ()) else { return aUsed };

   for pMesh in aMesh
   {
      for (_, nMat) in Replaced (pMesh)
      {
         if !aUsed.contains (&nMat)
         {
            aUsed.push (nMat);
         }
      }
   }

   aUsed
}

fn Replaced (pMesh: &Value) -> Vec<(usize, usize)>
{
   let Some (aPair) = pMesh.get ("extensions").and_then (|pValue| pValue.get (EXT)).and_then (|pValue| pValue.get ("replacedMaterials")).and_then (|pValue| pValue.as_array ()) else
   {
      return Vec::new ();
   };

   let mut aOut = Vec::new ();

   for pPair in aPair
   {
      let Some (aNum) = pPair.as_array () else { continue };

      if aNum.len () >= 2
      {
         if let (Some (nPrim), Some (nMat)) = (Index (&aNum[0]), Index (&aNum[1]))
         {
            aOut.push ((nPrim, nMat));
         }
      }
   }

   aOut
}

fn Index (pValue: &Value) -> Option<usize>
{
   pValue.as_u64 ().map (|n| n as usize).or_else (|| pValue.as_f64 ().map (|n| n as usize))
}

fn Logical_Bin (pRoot: &Value, aChunk: &[u8]) -> Result<Vec<u8>, String>
{
   let nLength = pRoot.get ("buffers").and_then (|pValue| pValue.get (0)).and_then (|pBuf| pBuf.get ("byteLength")).and_then (Index).unwrap_or (0);

   if pRoot.get ("buffers").and_then (|pValue| pValue.get (0)).and_then (|pBuf| pBuf.get ("uri")).is_some ()
   {
      return Err ("glb buffer is an external file".to_string ());
   }

   if aChunk.len () < nLength
   {
      return Err ("glb bin is shorter than its buffer".to_string ());
   }

   Ok (aChunk[..nLength].to_vec ())
}

fn Push_Image (pRoot: &mut Value, aBin: &mut Vec<u8>, sName: &str, aByte: &[u8]) -> Result<u64, String>
{
   while aBin.len () % 4 != 0
   {
      aBin.push (0);
   }

   let nOffset = aBin.len ();

   aBin.extend_from_slice (aByte);

   let nView = Push (pRoot, "bufferViews", json!
   ({
      "buffer": 0,
      "byteOffset": nOffset,
      "byteLength": aByte.len (),
   }));
   let nImage = Push (pRoot, "images", json!
   ({
      "mimeType": Mime (sName),
      "bufferView": nView,
   }));

   Ok (Push (pRoot, "textures", json! ({ "source": nImage })))
}

fn Push (pRoot: &mut Value, sKey: &str, pValue: Value) -> u64
{
   let aList = pRoot.as_object_mut ().unwrap ().entry (sKey).or_insert_with (|| json! ([]));
   let aList = aList.as_array_mut ().unwrap ();
   let nIndex = aList.len () as u64;

   aList.push (pValue);
   nIndex
}

fn Mime (sName: &str) -> &'static str
{
   let sLower = sName.rsplit ('.').next ().unwrap_or ("").to_ascii_lowercase ();

   match sLower.as_str ()
   {
      "png" => "image/png",
      "webp" => "image/webp",
      _ => "image/jpeg",
   }
}

fn Assign (pRoot: &mut Value, aConv: &[Value], mTex: &HashMap<String, u64>) -> Result<(), String>
{
   let mut aJob = Vec::new ();

   if let Some (aMesh) = pRoot.get ("meshes").and_then (|pValue| pValue.as_array ())
   {
      for (nMesh, pMesh) in aMesh.iter ().enumerate ()
      {
         for (nPrim, nMat) in Replaced (pMesh)
         {
            aJob.push ((nMesh, nPrim, nMat, Double_Sided (pRoot, pMesh, nPrim)));
         }
      }
   }

   for (nMesh, nPrim, nMat, bDouble) in aJob
   {
      let Some (pConv) = aConv.get (nMat) else { continue };
      let pMat = Material (pConv, mTex, bDouble);
      let nNew = Push (pRoot, "materials", pMat);

      let Some (pPrim) = pRoot.get_mut ("meshes").and_then (|pValue| pValue.get_mut (nMesh)).and_then (|pMesh| pMesh.get_mut ("primitives")).and_then (|pValue| pValue.get_mut (nPrim)) else
      {
         continue;
      };

      if let Some (pObj) = pPrim.as_object_mut ()
      {
         pObj.insert ("material".to_string (), json! (nNew));
      }
   }

   Ok (())
}

fn Double_Sided (pRoot: &Value, pMesh: &Value, nPrim: usize) -> bool
{
   let Some (nMat) = pMesh.get ("primitives").and_then (|pValue| pValue.get (nPrim)).and_then (|pPrim| pPrim.get ("material")).and_then (Index) else
   {
      return true;
   };

   pRoot.get ("materials").and_then (|pValue| pValue.get (nMat)).and_then (|pMat| pMat.get ("doubleSided")).and_then (|pValue| pValue.as_bool ()).unwrap_or (true)
}

fn Material (pConv: &Value, mTex: &HashMap<String, u64>, bDouble: bool) -> Value
{
   let bPbr = pConv.get ("pbr").and_then (|pValue| pValue.as_bool ()).unwrap_or (false);
   let bOpaque = pConv.get ("opaque").and_then (|pValue| pValue.as_bool ()).unwrap_or (true);
   let sAlbedo = Text (pConv, "albedoTexture").or_else (|| Text (pConv, "diffuseTexture"));
   let sNormal = Text (pConv, "normalTexture");
   let sEmit = Text (pConv, "emissiveTexture");
   let sOrm = Text (pConv, "roughnessMetallicTexture");
   let nMetal = if bPbr
   {
      if sOrm.is_some () { 1.0 } else { 0.5 }
   }
   else
   {
      Number (pConv, "metallicFactor").unwrap_or (0.0)
   };
   let nRough = Number (pConv, "roughnessFactor").unwrap_or (1.0);
   let mut pbr = serde_json::Map::new ();

   pbr.insert ("baseColorFactor".to_string (), json! (Color4 (pConv, "albedoFactor")));
   pbr.insert ("metallicFactor".to_string (), json! (nMetal));
   pbr.insert ("roughnessFactor".to_string (), json! (nRough));

   if let Some (nTex) = sAlbedo.as_deref ().and_then (|sName| mTex.get (sName))
   {
      pbr.insert ("baseColorTexture".to_string (), json! ({ "index": nTex }));
   }

   if let Some (nTex) = sOrm.as_deref ().and_then (|sName| mTex.get (sName))
   {
      pbr.insert ("metallicRoughnessTexture".to_string (), json! ({ "index": nTex }));
   }

   let mut pMat = serde_json::Map::new ();

   pMat.insert ("doubleSided".to_string (), json! (bDouble));
   pMat.insert ("pbrMetallicRoughness".to_string (), Value::Object (pbr));
   pMat.insert ("emissiveFactor".to_string (), json! (Color3 (pConv, "emissiveFactor", sEmit.is_some ())));

   if let Some (nTex) = sNormal.as_deref ().and_then (|sName| mTex.get (sName))
   {
      pMat.insert ("normalTexture".to_string (), json! ({ "index": nTex }));
   }

   if let Some (nTex) = sEmit.as_deref ().and_then (|sName| mTex.get (sName))
   {
      pMat.insert ("emissiveTexture".to_string (), json! ({ "index": nTex }));
   }

   if !bOpaque
   {
      if let Some (nCut) = Number (pConv, "alphaMaskThreshold")
      {
         pMat.insert ("alphaMode".to_string (), json! ("MASK"));
         pMat.insert ("alphaCutoff".to_string (), json! (nCut));
      }
      else
      {
         pMat.insert ("alphaMode".to_string (), json! ("BLEND"));
      }
   }

   Value::Object (pMat)
}

fn Text (pValue: &Value, sKey: &str) -> Option<String>
{
   let sText = pValue.get (sKey)?.as_str ()?.trim ();

   if sText.is_empty () { None } else { Some (sText.to_string ()) }
}

fn Number (pValue: &Value, sKey: &str) -> Option<f64>
{
   pValue.get (sKey).and_then (|pNum| pNum.as_f64 ())
}

fn Color4 (pConv: &Value, sKey: &str) -> [f64; 4]
{
   let mut aColor = [1.0, 1.0, 1.0, 1.0];

   if let Some (aValue) = pConv.get (sKey).and_then (|pValue| pValue.as_array ())
   {
      for (nIz, pValue) in aValue.iter ().take (4).enumerate ()
      {
         if let Some (n) = pValue.as_f64 ()
         {
            aColor[nIz] = n;
         }
      }
   }

   aColor
}

fn Color3 (pConv: &Value, sKey: &str, bTexture: bool) -> [f64; 3]
{
   let mut aColor = if bTexture { [1.0, 1.0, 1.0] } else { [0.0, 0.0, 0.0] };

   if let Some (aValue) = pConv.get (sKey).and_then (|pValue| pValue.as_array ())
   {
      if !aValue.is_empty ()
      {
         aColor = [0.0, 0.0, 0.0];

         for (nIz, pValue) in aValue.iter ().take (3).enumerate ()
         {
            if let Some (n) = pValue.as_f64 ()
            {
               aColor[nIz] = n;
            }
         }
      }
   }

   aColor
}

fn Strip (pRoot: &mut Value)
{
   for sKey in ["extensionsUsed", "extensionsRequired"]
   {
      if let Some (aList) = pRoot.get_mut (sKey).and_then (|pValue| pValue.as_array_mut ())
      {
         aList.retain (|pValue| pValue.as_str () != Some (EXT));
      }
   }

   Drop_Ext (pRoot);

   if let Some (aMesh) = pRoot.get_mut ("meshes").and_then (|pValue| pValue.as_array_mut ())
   {
      for pMesh in aMesh
      {
         Drop_Ext (pMesh);
      }
   }
}

fn Drop_Ext (pValue: &mut Value)
{
   let Some (pObj) = pValue.as_object_mut () else { return };
   let bEmpty =
   {
      let Some (pExt) = pObj.get_mut ("extensions").and_then (|pExt| pExt.as_object_mut ()) else { return };

      pExt.remove (EXT);
      pExt.is_empty ()
   };

   if bEmpty
   {
      pObj.remove ("extensions");
   }
}

fn Split (aGlb: &[u8]) -> Result<(&[u8], &[u8]), String>
{
   if aGlb.len () < 20 || &aGlb[0..4] != b"glTF"
   {
      return Err ("not a glb".to_string ());
   }

   let nJson = U32 (aGlb, 12) as usize;

   if aGlb.len () < 20 + nJson
   {
      return Err ("glb json chunk is truncated".to_string ());
   }

   let aJson = &aGlb[20..20 + nJson];
   let nBinAt = 20 + nJson;

   if aGlb.len () < nBinAt + 8
   {
      return Ok ((aJson, &[]));
   }

   let nBin = U32 (aGlb, nBinAt) as usize;
   let nByte = nBinAt + 8;

   if aGlb.len () < nByte + nBin
   {
      return Err ("glb bin chunk is truncated".to_string ());
   }

   Ok ((aJson, &aGlb[nByte..nByte + nBin]))
}

fn U32 (aByte: &[u8], nAt: usize) -> u32
{
   u32::from_le_bytes ([aByte[nAt], aByte[nAt + 1], aByte[nAt + 2], aByte[nAt + 3]])
}

fn Write (pRoot: &Value, aBin: &[u8]) -> Result<Vec<u8>, String>
{
   let mut aJson = serde_json::to_vec (pRoot).map_err (|err| format! ("glb json: {err}"))?;

   while aJson.len () % 4 != 0
   {
      aJson.push (b' ');
   }

   let mut aChunk = aBin.to_vec ();

   while aChunk.len () % 4 != 0
   {
      aChunk.push (0);
   }

   let nLength = 12 + 8 + aJson.len () + 8 + aChunk.len ();
   let mut aOut = Vec::with_capacity (nLength);

   aOut.extend_from_slice (b"glTF");
   aOut.extend_from_slice (&2u32.to_le_bytes ());
   aOut.extend_from_slice (&(nLength as u32).to_le_bytes ());
   aOut.extend_from_slice (&(aJson.len () as u32).to_le_bytes ());
   aOut.extend_from_slice (b"JSON");
   aOut.extend_from_slice (&aJson);
   aOut.extend_from_slice (&(aChunk.len () as u32).to_le_bytes ());
   aOut.extend_from_slice (b"BIN\0");
   aOut.extend_from_slice (&aChunk);

   Ok (aOut)
}

#[cfg(test)]
mod tests
{
   use super::*;

   fn Glb (sJson: &str, aBin: &[u8]) -> Vec<u8>
   {
      let mut aJson = sJson.as_bytes ().to_vec ();

      while aJson.len () % 4 != 0
      {
         aJson.push (b' ');
      }

      let mut aChunk = aBin.to_vec ();

      while aChunk.len () % 4 != 0
      {
         aChunk.push (0);
      }

      let nLength = 12 + 8 + aJson.len () + 8 + aChunk.len ();
      let mut aOut = Vec::new ();

      aOut.extend_from_slice (b"glTF");
      aOut.extend_from_slice (&2u32.to_le_bytes ());
      aOut.extend_from_slice (&(nLength as u32).to_le_bytes ());
      aOut.extend_from_slice (&(aJson.len () as u32).to_le_bytes ());
      aOut.extend_from_slice (b"JSON");
      aOut.extend_from_slice (&aJson);
      aOut.extend_from_slice (&(aChunk.len () as u32).to_le_bytes ());
      aOut.extend_from_slice (b"BIN\0");
      aOut.extend_from_slice (&aChunk);
      aOut
   }

   fn Sample () -> Vec<u8>
   {
      Glb (r#"{
         "asset": {"version": "2.0"},
         "buffers": [{"byteLength": 4}],
         "extensionsUsed": ["PLAYKO_EXTERNAL_WLE_MATERIAL", "KHR_texture_transform"],
         "materials": [{"doubleSided": true, "pbrMetallicRoughness": {}}],
         "meshes": [{
            "primitives": [
               {"attributes": {"POSITION": 0}, "material": 0},
               {"attributes": {"POSITION": 0}, "material": 0}
            ],
            "extensions": {"PLAYKO_EXTERNAL_WLE_MATERIAL": {"replacedMaterials": [[0, 0], [1, 1]]}}
         }],
         "extensions": {"PLAYKO_EXTERNAL_WLE_MATERIAL": {"convertedMaterials": [
            {"pbr": false, "opaque": true, "albedoTexture": "wall.jpg", "normalTexture": "wall_n.jpg",
             "albedoFactor": [0.5, 0.25, 0.125], "roughnessFactor": 0.5, "metallicFactor": 0},
            {"pbr": true, "opaque": false, "albedoTexture": "leaf.png", "roughnessMetallicTexture": "leaf_orm.jpg",
             "alphaMaskThreshold": 0.5, "albedoFactor": [0.25, 0.5, 0, 1], "metallicFactor": 0, "roughnessFactor": 1}
         ]}}
      }"#, b"MESH")
   }

   fn Read_Back (aGlb: &[u8]) -> Value
   {
      let (aJson, aBin) = Split (aGlb).unwrap ();
      let mut pRoot: Value = serde_json::from_slice (aJson).unwrap ();

      pRoot.as_object_mut ().unwrap ().insert ("_bin".to_string (), json! (aBin.len ()));
      let nMesh = pRoot["buffers"][0]["byteLength"].as_u64 ().unwrap () as usize;

      assert! (aBin.len () >= nMesh);
      assert_eq! (&aBin[..4], b"MESH");
      pRoot
   }

   #[test]
   fn external_textures_become_buffer_view_images ()
   {
      let aGlb = Sample ();

      match Prep (&aGlb).unwrap ()
      {
         PREP::External (aName) => assert_eq! (aName, vec!["wall.jpg", "wall_n.jpg", "leaf.png", "leaf_orm.jpg"]),
         PREP::Plain => panic! ("expected external textures"),
      }

      let aOut = Embed (&aGlb, &[
         ("wall.jpg", b"JPEG-WALL"),
         ("wall_n.jpg", b"JPEG-NRM"),
         ("leaf.png", b"PNG-LEAF"),
         ("leaf_orm.jpg", b"JPEG-ORM"),
      ]).unwrap ();
      let pRoot = Read_Back (&aOut);
      let pPrim = &pRoot["meshes"][0]["primitives"];

      assert! (pRoot.get ("extensions").is_none ());
      assert! (pRoot["meshes"][0].get ("extensions").is_none ());
      assert_eq! (pRoot["extensionsUsed"], json! (["KHR_texture_transform"]));
      assert_eq! (pPrim[0]["material"], 1);
      assert_eq! (pPrim[1]["material"], 2);

      let pWall = &pRoot["materials"][1];
      assert_eq! (pWall["pbrMetallicRoughness"]["baseColorTexture"]["index"], 0);
      assert_eq! (pWall["normalTexture"]["index"], 1);
      assert_eq! (pWall["pbrMetallicRoughness"]["metallicFactor"], 0.0);
      assert_eq! (pWall["pbrMetallicRoughness"]["roughnessFactor"], 0.5);
      assert_eq! (pWall["pbrMetallicRoughness"]["baseColorFactor"], json! ([0.5, 0.25, 0.125, 1.0]));
      assert_eq! (pWall["doubleSided"], true);
      assert! (pWall.get ("alphaMode").is_none ());

      let pLeaf = &pRoot["materials"][2];
      assert_eq! (pLeaf["pbrMetallicRoughness"]["baseColorTexture"]["index"], 2);
      assert_eq! (pLeaf["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"], 3);
      assert_eq! (pLeaf["pbrMetallicRoughness"]["metallicFactor"], 1.0);
      assert_eq! (pLeaf["alphaMode"], "MASK");
      assert_eq! (pLeaf["alphaCutoff"], 0.5);
      assert_eq! (pRoot["images"][2]["mimeType"], "image/png");
      assert_eq! (pRoot["images"][0]["mimeType"], "image/jpeg");

      let (aJson, aBin) = Split (&aOut).unwrap ();
      let nView = pRoot["bufferViews"][0]["byteOffset"].as_u64 ().unwrap () as usize;
      let nLen = pRoot["bufferViews"][0]["byteLength"].as_u64 ().unwrap () as usize;

      assert_eq! (&aBin[nView..nView + nLen], b"JPEG-WALL");
      let _ = aJson;
   }

   #[test]
   fn billboard_glb_packs_the_albedo_named_beside_it ()
   {
      let aGlb = include_bytes! ("../../sceneloader/fixtures/billboard01c.LOD0.glb");
      let sFile = "12d9967decaf9b496d461351f67b973232ecf71733f712aae211537c46d3785d.jpg";

      match Prep (aGlb).unwrap ()
      {
         PREP::External (aName) => assert_eq! (aName, vec![sFile.to_string ()]),
         PREP::Plain => panic! ("billboard materials are external"),
      }

      let aOut = Embed (aGlb, &[(sFile, b"JPEGDATA")]).unwrap ();
      let (aJson, aBin) = Split (&aOut).unwrap ();
      let pRoot: Value = serde_json::from_slice (aJson).unwrap ();
      let nMat = pRoot["meshes"][0]["primitives"][0]["material"].as_u64 ().unwrap () as usize;
      let pMat = &pRoot["materials"][nMat];

      assert! (nMat >= 1);
      assert_eq! (pMat["pbrMetallicRoughness"]["baseColorTexture"]["index"], 0);
      assert_eq! (pMat["pbrMetallicRoughness"]["metallicFactor"], 0.0);
      assert_eq! (pMat["pbrMetallicRoughness"]["roughnessFactor"], 0.5);
      assert! (pRoot.get ("extensions").is_none ());
      assert! (aBin.windows (8).any (|aByte| aByte == b"JPEGDATA"));
   }

   #[test]
   fn a_plain_glb_is_left_alone ()
   {
      let aGlb = Glb (r#"{"asset":{"version":"2.0"},"buffers":[{"byteLength":4}]}"#, b"MESH");

      assert! (matches! (Prep (&aGlb).unwrap (), PREP::Plain));

      let aOut = Embed (&aGlb, &[]).unwrap ();

      assert_eq! (aOut, aGlb);
   }
}
