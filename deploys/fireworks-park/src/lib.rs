// Attaches the fireworks show and the CDN map-tile fabric for a 2 km
// window around Central Park. The tile mesh is metres above sea level, so
// the show is lifted to the park ground.
//
// Settings, in the fabric's JSON:
//    Data.Fireworks.sUrl      child fireworks fabric URL
//    Data.Fireworks.dGroundM  ground height under the show, metres
//    Data.MapTile.sUrl        CDN map-tile fabric URL, including the query
//
// Build (from this directory):
//    cargo build --target wasm32-unknown-unknown --release --target-dir target
// Output: target/wasm32-unknown-unknown/release/fireworks_park.wasm
// Copy that file next to fireworks-park.json.
// Serve the parent deploys folder so ../fireworks/fireworks.json resolves.

#![allow (non_snake_case, non_camel_case_types, dead_code)]

use sneeze::*;

const ATTACHMENT: u8 = 255;

const DEFAULT_FIREWORKS: &str = "../fireworks/fireworks.json";
const DEFAULT_MAP: &str = "https://cdn.rp1.com/fabric/geo/map-tile.json?lat_lon=[40.785091,-73.968285]&len_wid=[2000,2000]";
const DEFAULT_GROUND: f64 = 35.0;

fn Text (pHost: &HOST, sPath: &str, sDefault: &str) -> String
{
   pHost.Data ().Get (sPath)
      .map (|s| s.trim ().trim_matches ('"').to_string ())
      .filter (|s| !s.is_empty ())
      .unwrap_or_else (|| sDefault.to_string ())
}

fn Number (pHost: &HOST, sPath: &str, dDefault: f64) -> f64
{
   pHost.Data ().Get (sPath)
      .map (|s| s.trim ().trim_matches ('"').parse::<f64> ().unwrap_or (dDefault))
      .unwrap_or (dDefault)
}

fn Open_Child (pHost: &HOST, pParent: &NODE, sName: &str, sUrl: &str, dZ: f64, aBound: [f64; 3]) -> bool
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Parent (pParent.Class (), pParent.ObjectIx ())
          .Name (sName)
          .Subtype (ATTACHMENT)
          .Reference (sUrl)
          .Position (0.0, 0.0, dZ)
          .Rotation (0.0, 0.0, 0.0, 1.0)
          .Bound (aBound[0], aBound[1], aBound[2]);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if !pNode.IsValid ()
   {
      pHost.Console ().Error (&format! ("fireworks-park: {} attachment failed", sName));
      return false;
   }

   true
}

struct FIREWORKS_PARK;

impl INSTANCE for FIREWORKS_PARK
{
   fn Open (pHost: &HOST)
   {
      let sFireworks = Text (pHost, "Fireworks.sUrl", DEFAULT_FIREWORKS);
      let sMap = Text (pHost, "MapTile.sUrl", DEFAULT_MAP);
      let dGround = Number (pHost, "Fireworks.dGroundM", DEFAULT_GROUND).clamp (0.0, 400.0);

      let mut pRootObject = SNEEZE_ABI_MAPOBJECT::Physical ();
      pRootObject.Name ("FireworksPark").Bound (1000.0, 1000.0, 280.0);

      let pRoot = pHost.Fabric ().Node_Root (&pRootObject);

      if !pRoot.IsValid ()
      {
         pHost.Console ().Error ("fireworks-park: root create failed");
         return;
      }

      // Map tile first so the park is the ground the show sits on.
      Open_Child (pHost, &pRoot, "CentralPark", &sMap, 0.0, [2000.0, 2000.0, 360.0]);
      Open_Child (pHost, &pRoot, "Fireworks", &sFireworks, dGround, [90.0, 90.0, dGround + 140.0]);

      pHost.Console ().Info (&format! (
         "fireworks-park: map {}  fireworks {} at {:.1} m",
         sMap, sFireworks, dGround
      ));
   }
}

sneeze::instance! (FIREWORKS_PARK);
