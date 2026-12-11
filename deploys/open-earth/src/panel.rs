// The page's controls as an RML panel: places, imagery, layers, terrain and
// detail, navigation, status and credits. A click reports the button's id.

use crate::settings::{DETAIL, EXAG, LAYERS, PLACES};

pub struct State<'a>
{
   pub label: &'a str,
   pub status: &'a str,
   pub layer: usize,
   pub buildings: bool,
   pub exag: usize,
   pub detail: usize,
   pub photo: &'a str,
   pub message: &'a str,
   pub credit: &'a str,
}

pub fn escape (s: &str) -> String
{
   s.replace ('&', "&amp;").replace ('<', "&lt;").replace ('>', "&gt;").replace ('\'', "&#39;").replace ('"', "&quot;")
}

fn button (id: &str, label: &str, on: bool) -> String
{
   format! ("<button id='{id}' class='{}'>{}</button>", if on { "on" } else { "" }, escape (label))
}

pub fn document (s: &State) -> String
{
   let places: String = PLACES.iter ().enumerate ()
      .map (|(i, p)| button (&format! ("place-{i}"), &format! ("{} {}", (i + 1) % 10, p.name), s.label == p.name))
      .collect ();
   let layers: String = LAYERS.iter ().enumerate ().map (|(i, l)| button (&format! ("layer-{i}"), l.name, i == s.layer)).collect ();
   let exag: String = EXAG.iter ().enumerate ().map (|(i, e)| button (&format! ("exag-{i}"), &format! ("{e}×"), i == s.exag)).collect ();
   let detail: String = DETAIL.iter ().enumerate ().map (|(i, d)| button (&format! ("detail-{i}"), d.0, i == s.detail)).collect ();
   let nav = [
      ("zoom-in", "+ Zoom in"), ("zoom-out", "− Zoom out"), ("turn-left", "⟲ Turn"), ("turn-right", "Turn ⟳"),
      ("pan-fwd", "▲ Forward"), ("pan-back", "▼ Back"), ("pan-left", "◀ Left"), ("pan-right", "Right ▶"), ("north", "N Reset north"),
   ].iter ().map (|(id, l)| button (id, l, false)).collect::<String> ();
   let message = if s.message.is_empty () { String::new () } else { format! ("<div class='msg'>{}</div>", escape (s.message)) };
   let photo = if s.photo.is_empty () { String::new () } else { format! ("<div class='sec'>Photorealistic 3D</div><div class='msg'>{}</div>", escape (s.photo)) };

   format! (
      "<rml><head><style>\
       body {{ display: block; width: 100%; height: 100%; margin: 0; font-family: Inter; color: #eef3f7; }}\
       #card {{ display: block; position: absolute; left: 2%; top: 2%; width: 96%; height: 96%; box-sizing: border-box; \
                padding: 16dp; background-color: rgba(14, 20, 28, 222); border-width: 2px; border-color: #2c3a46; border-radius: 20px; }}\
       .title {{ display: block; font-size: 26dp; font-weight: bold; color: #5fd3b5; }}\
       .place {{ display: block; font-size: 20dp; font-weight: bold; margin-top: 4dp; }}\
       .hud {{ display: block; font-size: 15dp; color: #9fb0bf; margin-top: 2dp; }}\
       .msg {{ display: block; font-size: 14dp; color: #ffcf8f; margin-top: 4dp; }}\
       .sec {{ display: block; font-size: 14dp; font-weight: bold; color: #9fb0bf; margin-top: 10dp; margin-bottom: 2dp; }}\
       button {{ display: inline-block; font-family: Inter; font-size: 15dp; color: #eef3f7; padding: 5dp 9dp; margin: 2dp; \
                 background-color: rgba(255, 255, 255, 26); border-width: 1px; border-color: #3a4a58; border-radius: 9px; }}\
       button:hover {{ background-color: rgba(255, 255, 255, 60); }}\
       button.on {{ background-color: #5fd3b5; color: #04251d; border-color: #5fd3b5; }}\
       .credit {{ display: block; position: absolute; left: 16dp; right: 16dp; bottom: 12dp; font-size: 11dp; color: #c8d3dc; }}\
       </style></head><body><div id='card'>\
       <div class='title'>Open Earth</div>\
       <div class='place'>{label}</div><div class='hud'>{status}</div>{message}\
       <div class='sec'>Places</div>{places}\
       <div class='sec'>Imagery</div>{layers}\
       <div class='sec'>Layers</div>{bld}\
       <div class='sec'>Terrain</div>{exag}\
       <div class='sec'>Detail</div>{detail}\
       <div class='sec'>Move</div>{nav}\
       {photo}\
       <div class='credit'>{credit}</div>\
       </div></body></rml>",
      label = escape (s.label),
      status = escape (s.status),
      bld = button ("buildings", "3D buildings (OSM)", s.buildings),
      credit = escape (s.credit),
   )
}

#[cfg(test)]
mod tests
{
   use super::*;

   #[test]
   fn marks_the_active_choices_and_escapes_text ()
   {
      let doc = document (&State
      {
         label: "Tom & Jerry's <house>",
         status: "loading 3",
         layer: 2,
         buildings: true,
         exag: 0,
         detail: 1,
         photo: "",
         message: "",
         credit: "© OSM",
      });

      assert! (doc.contains ("Tom &amp; Jerry&#39;s &lt;house&gt;"));
      assert! (doc.contains ("<button id='layer-2' class='on'>Sentinel-2</button>"));
      assert! (doc.contains ("<button id='buildings' class='on'>"));
      assert! (doc.contains ("<button id='detail-1' class='on'>Medium</button>"));
      assert! (!doc.contains ("Photorealistic"));
   }
}
