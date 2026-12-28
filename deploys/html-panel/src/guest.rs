#![allow(non_snake_case, non_camel_case_types)]

use nanoserde::DeJson;
use sneeze::*;

use crate::html::{Convert, Message_Buttons_Rml, Message_Rml, TARGET};
use crate::url::{Is_Navigable, Resolve, Without_Fragment};

// The root frame produces no geometry of its own; it only parents the panel.
const CELESTIAL_STARSYSTEM: u8 = 9;

// PANEL_PROPERTIES (Sneeze src/context/scene/RmcObject.h) overlays the last 32
// bytes of the 528-byte map object: u16 nWidth, u16 nHeight, u8 bScale,
// u8 bBillboard, u8 bDensity, u8 bFilter. The SDK has no setter for it.
const MAPOBJECT_SIZE: usize = 528;
const PROPERTIES_OFFSET: usize = MAPOBJECT_SIZE - 32;
const _: () = assert! (core::mem::size_of::<SNEEZE_ABI_MAPOBJECT> () == MAPOBJECT_SIZE);

const SCALE: &[&str] = &["fov", "node"];
const BILLBOARD: &[&str] = &["world", "camera", "off"];
const FILTER: &[&str] = &["mipmap", "nearest", "linear"];

const TIMEOUT_MS: i32 = 30_000;
const HISTORY_MAX: usize = 50;

// Buttons the module puts on its own error card.
const ID_BACK: &str = "hp-back";
const ID_RELOAD: &str = "hp-reload";

struct PANEL_CONFIG
{
   aBound: [f64; 3],
   aPosition: [f64; 3],
   aRotation: [f64; 4],
   aScale: [f64; 3],
   nWidth: u16,
   nHeight: u16,
   bScale: u8,
   bBillboard: u8,
   bDensity: u8,
   bFilter: u8,
}

struct PAGE
{
   twFabricIx: u64,
   pPanel: NODE,
   twRequestIx: u64,
   sUrl: String,
   sHome: String,
   sCss: String,
   bShown: bool,
   aBack: Vec<String>,
   aForward: Vec<String>,
   aTarget: Vec<TARGET>,
}

struct HTML_PANEL;

static mut PAGES: Vec<PAGE> = Vec::new ();

fn Pages () -> &'static mut Vec<PAGE>
{
   unsafe { &mut *core::ptr::addr_of_mut! (PAGES) }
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

fn Text (pHost: &HOST, sPath: &str) -> Option<String>
{
   pHost.Data ().Get (sPath).map (|sValue| Json_Text (&sValue)).filter (|sText| !sText.is_empty ())
}

fn Number (pHost: &HOST, sPath: &str, dDefault: f64) -> f64
{
   Text (pHost, sPath).and_then (|sText| sText.trim ().parse::<f64> ().ok ()).filter (|d| d.is_finite ()).unwrap_or (dDefault)
}

fn Numbers<const N: usize> (pHost: &HOST, sPath: &str, aDefault: [f64; N]) -> [f64; N]
{
   let Some (sValue) = pHost.Data ().Get (sPath) else { return aDefault };
   let aValue: Vec<f64> = sValue.trim ().trim_start_matches ('[').trim_end_matches (']').split (',').filter_map (|s| s.trim ().parse::<f64> ().ok ()).collect ();

   if aValue.len () == N && aValue.iter ().all (|d| d.is_finite ())
   {
      let mut aOut = aDefault;

      aOut.copy_from_slice (&aValue);
      aOut
   }
   else
   {
      pHost.Console ().Warn (&format! ("html-panel: Data.{sPath} needs {N} numbers; using the default"));
      aDefault
   }
}

fn Choice (pHost: &HOST, sPath: &str, aName: &[&str]) -> u8
{
   let Some (sText) = Text (pHost, sPath) else { return 0 };
   let sText = sText.trim ().to_ascii_lowercase ();

   if let Some (nIz) = aName.iter ().position (|sName| *sName == sText)
   {
      return nIz as u8;
   }

   match sText.parse::<u8> ()
   {
      Ok (n) if (n as usize) < aName.len () => n,
      _ =>
      {
         pHost.Console ().Warn (&format! ("html-panel: Data.{sPath} \"{sText}\" is not one of {aName:?}; using \"{}\"", aName[0]));
         0
      }
   }
}

fn Panel_Config (pHost: &HOST) -> PANEL_CONFIG
{
   let mut aBound = Numbers (pHost, "Panel.dd3Bound", [0.0, 1.6, 0.9]);
   // Older fabrics stored width and height in x and y, with z unused.
   if aBound[2] <= 0.0 && aBound[0] > 0.0 && aBound[1] > 0.0
   {
      aBound = [0.0, aBound[0], aBound[1]];
   }
   let aBound = if aBound[1] > 0.0 && aBound[2] > 0.0
   {
      aBound
   }
   else
   {
      pHost.Console ().Warn ("html-panel: Data.Panel.dd3Bound y and z must be > 0; using 1.6 x 0.9");
      [0.0, 1.6, 0.9]
   };

   PANEL_CONFIG
   {
      aBound,
      aPosition: Numbers (pHost, "Panel.dp3Position", [0.0, 0.0, 0.0]),
      aRotation: Numbers (pHost, "Panel.dq4Rotation", [0.0, 0.0, 0.0, 1.0]),
      aScale: Numbers (pHost, "Panel.dd3Scale", [1.0, 1.0, 1.0]),
      nWidth: Number (pHost, "Panel.nWidth", 0.0).clamp (0.0, 4096.0) as u16,
      nHeight: Number (pHost, "Panel.nHeight", 0.0).clamp (0.0, 4096.0) as u16,
      bScale: Choice (pHost, "Panel.sScale", SCALE),
      bBillboard: Choice (pHost, "Panel.sBillboard", BILLBOARD),
      bDensity: Number (pHost, "Panel.bDensity", 1.0).clamp (0.0, 4.0) as u8,
      bFilter: Choice (pHost, "Panel.sFilter", FILTER),
   }
}

fn Panel_Object (pRoot: NODE, pConfig: &PANEL_CONFIG) -> SNEEZE_ABI_MAPOBJECT
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Panel ();
   let [dBx, dBy, dBz] = pConfig.aBound;
   let [dPx, dPy, dPz] = pConfig.aPosition;
   let [dQx, dQy, dQz, dQw] = pConfig.aRotation;
   let [dSx, dSy, dSz] = pConfig.aScale;

   pObject.Parent (pRoot.Class (), pRoot.ObjectIx ())
          .Name ("HTML Panel")
          .Position (dPx, dPy, dPz)
          .Rotation (dQx, dQy, dQz, dQw)
          .Scale_Axes (dSx, dSy, dSz)
          .Bound (dBx, dBy, dBz);

   let mut aByte: [u8; MAPOBJECT_SIZE] = unsafe { core::mem::transmute (pObject) };
   let aProperty = &mut aByte[PROPERTIES_OFFSET..];

   aProperty.fill (0);
   aProperty[0..2].copy_from_slice (&pConfig.nWidth.to_le_bytes ());
   aProperty[2..4].copy_from_slice (&pConfig.nHeight.to_le_bytes ());
   aProperty[4] = pConfig.bScale;
   aProperty[5] = pConfig.bBillboard;
   aProperty[6] = pConfig.bDensity;
   aProperty[7] = pConfig.bFilter;

   unsafe { core::mem::transmute (aByte) }
}

fn Issue (pHost: &HOST, sUrl: &str) -> u64
{
   let pRequest = pHost.Network ().Request_Open (eSNEEZE_ABI_REQUEST_VERB::kSNEEZE_ABI_REQUEST_VERB_GET, sUrl);

   if !pRequest.IsValid ()
   {
      return 0;
   }

   pRequest.Header_Set ("User-Agent", "fabrics-html-panel/0.1");
   pRequest.Header_Set ("Accept", "text/html, */*");
   pRequest.Timeout_Set (TIMEOUT_MS);

   if !pRequest.Send ()
   {
      pRequest.Close ();
      return 0;
   }

   pRequest.Index ()
}

fn Drop_Page (twFabricIx: u64)
{
   let pPages = Pages ();

   if let Some (nIz) = pPages.iter ().position (|pPage| pPage.twFabricIx == twFabricIx)
   {
      let pPage = pPages.remove (nIz);

      if pPage.twRequestIx != 0
      {
         REQUEST::New (pPage.twRequestIx).Close ();
      }
   }
}

fn Error_Card (pPage: &mut PAGE, sTitle: &str, sDetail: &str)
{
   let mut aButton: Vec<(&str, &str)> = Vec::new ();

   if !pPage.aBack.is_empty ()
   {
      aButton.push ((ID_BACK, "Back"));
   }

   aButton.push ((ID_RELOAD, "Reload"));
   pPage.aTarget.clear ();
   pPage.pPanel.Panel_Set (&Message_Buttons_Rml (sTitle, sDetail, &aButton));
}

// Fetches sUrl and shows it when it arrives. History is the caller's business.
fn Load (pHost: &HOST, pPage: &mut PAGE, sUrl: &str)
{
   if pPage.twRequestIx != 0
   {
      REQUEST::New (pPage.twRequestIx).Close ();
      pPage.twRequestIx = 0;
   }

   pPage.sUrl = Without_Fragment (sUrl).to_string ();
   pPage.bShown = false;
   pPage.aTarget.clear ();
   pPage.pPanel.Panel_Set (&Message_Rml ("Loading", &pPage.sUrl));

   let twRequestIx = Issue (pHost, &pPage.sUrl);

   if twRequestIx == 0
   {
      pHost.Console ().Error (&format! ("html-panel: request was refused ({})", pPage.sUrl));

      let sDetail = format! ("The request was refused.\n{}", pPage.sUrl);

      Error_Card (pPage, "Page not loaded", &sDetail);
      return;
   }

   pHost.Console ().Info (&format! ("html-panel: loading {}", pPage.sUrl));
   pPage.twRequestIx = twRequestIx;
}

fn Navigate (pHost: &HOST, pPage: &mut PAGE, sUrl: &str)
{
   if pPage.bShown
   {
      pPage.aBack.push (pPage.sUrl.clone ());

      if pPage.aBack.len () > HISTORY_MAX
      {
         pPage.aBack.remove (0);
      }
   }

   pPage.aForward.clear ();
   Load (pHost, pPage, sUrl);
}

fn Go_Back (pHost: &HOST, pPage: &mut PAGE)
{
   let Some (sPrev) = pPage.aBack.pop () else { return };

   if pPage.bShown
   {
      pPage.aForward.push (pPage.sUrl.clone ());
   }

   Load (pHost, pPage, &sPrev);
}

fn Go_Forward (pHost: &HOST, pPage: &mut PAGE)
{
   let Some (sNext) = pPage.aForward.pop () else { return };

   if pPage.bShown
   {
      pPage.aBack.push (pPage.sUrl.clone ());
   }

   Load (pHost, pPage, &sNext);
}

// What a click on sId does: (action or reference, what a reference is relative to).
// Data.Actions.<id> wins over the page's own data-action / href, so a fabric can
// rewire any id in a page it does not control.
fn Action_For (pHost: &HOST, pPage: &PAGE, sId: &str) -> Option<(String, String)>
{
   match sId
   {
      ID_BACK => return Some (("back".to_string (), String::new ())),
      ID_RELOAD => return Some (("reload".to_string (), String::new ())),
      _ => {}
   }

   if !sId.contains ('.')
   {
      if let Some (sAction) = Text (pHost, &format! ("Actions.{sId}"))
      {
         return Some ((sAction.trim ().to_string (), pHost.Location ().Href ().to_string ()));
      }
   }

   let pTarget = pPage.aTarget.iter ().find (|pTarget| pTarget.sId == sId)?;

   // Both come from the fetched page, so a path in either is relative to that page.
   if !pTarget.sAction.is_empty ()
   {
      Some ((pTarget.sAction.clone (), pPage.sUrl.clone ()))
   }
   else
   {
      Some ((pTarget.sHref.clone (), pPage.sUrl.clone ()))
   }
}

fn Run (pHost: &HOST, pPage: &mut PAGE, sAction: &str, sBase: &str)
{
   let sAction = sAction.trim ();

   match sAction
   {
      "back" => Go_Back (pHost, pPage),
      "forward" => Go_Forward (pHost, pPage),
      "reload" =>
      {
         let sUrl = pPage.sUrl.clone ();

         Load (pHost, pPage, &sUrl);
      }
      "home" =>
      {
         let sHome = pPage.sHome.clone ();

         Navigate (pHost, pPage, &sHome);
      }
      _ =>
      {
         if let Some (sText) = sAction.strip_prefix ("log:")
         {
            pHost.Console ().Info (&format! ("html-panel: {}", sText.trim ()));
         }
         else if Is_Navigable (sAction)
         {
            let sUrl = Resolve (sBase, sAction);

            Navigate (pHost, pPage, &sUrl);
         }
         else
         {
            pHost.Console ().Warn (&format! ("html-panel: \"{sAction}\" is not a page or an action"));
         }
      }
   }
}

impl INSTANCE for HTML_PANEL
{
   fn Open (pHost: &HOST)
   {
      let pConsole = pHost.Console ();
      let mut pRootObject = SNEEZE_ABI_MAPOBJECT::Celestial ();

      pRootObject.Type (CELESTIAL_STARSYSTEM).Name ("HTML Panel");

      let pRoot = pHost.Fabric ().Node_Root (&pRootObject);

      if !pRoot.IsValid ()
      {
         pConsole.Error ("html-panel: root node was not created");
         return;
      }

      let pConfig = Panel_Config (pHost);
      let pPanel = pHost.Fabric ().Node_Open (&Panel_Object (pRoot, &pConfig));

      if !pPanel.IsValid ()
      {
         pConsole.Error ("html-panel: panel node was not created");
         return;
      }

      let Some (sRef) = Text (pHost, "Page.sUrl") else
      {
         pConsole.Warn ("html-panel: no page at Data.Page.sUrl");
         pPanel.Panel_Set (&Message_Rml ("No page", "Set Data.Page.sUrl in the fabric."));
         return;
      };

      Drop_Page (pHost.Index ());

      let sHome = Without_Fragment (&Resolve (pHost.Location ().Href (), &sRef)).to_string ();

      pConsole.Info (&format! ("html-panel: panel {} x {} px, bound {} x {}", pConfig.nWidth, pConfig.nHeight, pConfig.aBound[1], pConfig.aBound[2]));

      Pages ().push (PAGE
      {
         twFabricIx: pHost.Index (),
         pPanel,
         twRequestIx: 0,
         sUrl: String::new (),
         sHome: sHome.clone (),
         sCss: Text (pHost, "Page.sCss").unwrap_or_default (),
         bShown: false,
         aBack: Vec::new (),
         aForward: Vec::new (),
         aTarget: Vec::new (),
      });

      let pPage = Pages ().last_mut ().unwrap ();

      Load (pHost, pPage, &sHome);
   }

   fn Request (pHost: &HOST, pRequest: REQUEST, bSuccess: bool)
   {
      let twRequestIx = pRequest.Index ();
      let nStatus = pRequest.Status ();
      let sError = pRequest.Error ();
      let aBody = if bSuccess && (200..300).contains (&nStatus) { pRequest.Body () } else { Vec::new () };

      pRequest.Close ();

      let Some (pPage) = Pages ().iter_mut ().find (|pPage| pPage.twFabricIx == pHost.Index () && pPage.twRequestIx == twRequestIx) else { return };

      pPage.twRequestIx = 0;

      if aBody.is_empty ()
      {
         pHost.Console ().Error (&format! ("html-panel: page was not loaded ({nStatus} {sError}) {}", pPage.sUrl));

         let sDetail = format! ("{nStatus} {sError}\n{}", pPage.sUrl);

         Error_Card (pPage, "Page not loaded", &sDetail);
         return;
      }

      let sHtml = String::from_utf8_lossy (&aBody);
      let pDone = Convert (&sHtml, &pPage.sCss);

      pHost.Console ().Info (&format! ("html-panel: {} bytes of HTML -> {} bytes of RML, {} clickable", aBody.len (), pDone.sRml.len (), pDone.aTarget.len ()));

      pPage.aTarget = pDone.aTarget;
      pPage.bShown = true;
      pPage.pPanel.Panel_Set (&pDone.sRml);
   }

   // A click on a panel element that has an id (or sits inside one).
   fn Pointer (pHost: &HOST, sId: &str)
   {
      let Some (pPage) = Pages ().iter_mut ().find (|pPage| pPage.twFabricIx == pHost.Index ()) else { return };

      match Action_For (pHost, pPage, sId)
      {
         Some ((sAction, sBase)) => Run (pHost, pPage, &sAction, &sBase),
         None => pHost.Console ().Log (&format! ("html-panel: click on #{sId} has no action")),
      }
   }

   fn Close (pHost: &HOST)
   {
      Drop_Page (pHost.Index ());
   }
}

sneeze::instance! (HTML_PANEL);
