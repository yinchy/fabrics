// The page's data sources, places and options, and how a fabric picks its
// starting values: Data in the fabric JSON first, then the fabric URL.

use crate::geo::DEG;
use crate::query;

pub struct Layer
{
   pub id: &'static str,
   pub name: &'static str,
   pub max: u32,
   pub vector: bool,
   pub credit: &'static str,
}

pub const LAYERS: [Layer; 4] = [
   Layer { id: "esri", name: "Esri satellite", max: 18, vector: false,
      credit: "Imagery © Esri, Maxar, Earthstar Geographics, GIS User Community (personal use)" },
   Layer { id: "usgs", name: "USGS aerial", max: 16, vector: false,
      credit: "Imagery: USGS The National Map / USDA NAIP (public domain, US only)" },
   Layer { id: "s2", name: "Sentinel-2", max: 14, vector: false,
      credit: "Sentinel-2 cloudless – s2maps.eu by EOX IT Services GmbH (contains modified Copernicus Sentinel data 2016 & 2017), CC BY 4.0" },
   Layer { id: "map", name: "Map", max: 17, vector: true,
      credit: "Map data © OpenStreetMap contributors, tiles OpenFreeMap © OpenMapTiles" },
];

pub const CREDIT_REST: &str = "Terrain: Terrain Tiles on AWS (Mapzen Terrarium) · Buildings © OpenStreetMap contributors, OpenFreeMap © OpenMapTiles · Search: Photon by komoot";

pub fn imagery_url (layer: usize, z: u32, x: u32, y: u32) -> String
{
   match LAYERS[layer].id
   {
      "usgs" => format! ("https://basemap.nationalmap.gov/arcgis/rest/services/USGSImageryOnly/MapServer/tile/{z}/{y}/{x}"),
      "s2" => format! ("https://tiles.maps.eox.at/wmts/1.0.0/s2cloudless_3857/default/g/{z}/{y}/{x}.jpg"),
      _ => format! ("https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}"),
   }
}

pub fn vector_url (z: u32, x: u32, y: u32) -> String
{
   format! ("https://tiles.openfreemap.org/planet/latest/{z}/{x}/{y}.pbf")
}

pub fn dem_url (z: u32, x: u32, y: u32) -> String
{
   format! ("https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png")
}

pub fn photon_url (q: &str) -> String
{
   let enc: String = q.bytes ().map (|b| match b
   {
      b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string (),
      _ => format! ("%{b:02X}"),
   }).collect ();

   format! ("https://photon.komoot.io/api/?limit=1&q={enc}")
}

// Google Photorealistic 3D Tiles through Cesium ion: asset 2275207.
pub fn ion_url (token: &str) -> String
{
   format! ("https://api.cesium.com/v1/assets/2275207/endpoint?access_token={token}")
}

pub fn google_url (key: &str) -> String
{
   format! ("https://tile.googleapis.com/v1/3dtiles/root.json?key={key}")
}

// Marks a tileset URL so the host shades its tiles. The host strips the
// parameter before the request, and copies it onto each child tile.
pub fn with_lit (url: String, lit: bool) -> String
{
   if !lit || url.contains ("sneeze_lit=")
   {
      url
   }
   else
   {
      format! ("{url}{}sneeze_lit=1", if url.contains ('?') { '&' } else { '?' })
   }
}

pub struct Place
{
   pub name: &'static str,
   pub lat: f64,
   pub lon: f64,
   pub range: f64,
   pub heading: f64,
   pub tilt: f64,
}

pub const PLACES: [Place; 10] = [
   Place { name: "Globe", lat: 25.0, lon: 5.0, range: 2.2e7, heading: 0.0, tilt: 0.0 },
   Place { name: "London", lat: 51.5007, lon: -0.1246, range: 2600.0, heading: 35.0, tilt: 62.0 },
   Place { name: "Manhattan", lat: 40.7061, lon: -74.0110, range: 3200.0, heading: 25.0, tilt: 66.0 },
   Place { name: "San Francisco", lat: 37.7955, lon: -122.3937, range: 6000.0, heading: 250.0, tilt: 62.0 },
   Place { name: "Grand Canyon", lat: 36.0986, lon: -112.11, range: 16000.0, heading: 10.0, tilt: 66.0 },
   Place { name: "Matterhorn", lat: 45.9763, lon: 7.6586, range: 9000.0, heading: 225.0, tilt: 72.0 },
   Place { name: "Rio", lat: -22.9519, lon: -43.2105, range: 9000.0, heading: 120.0, tilt: 66.0 },
   Place { name: "Hong Kong", lat: 22.283, lon: 114.1588, range: 6500.0, heading: 180.0, tilt: 64.0 },
   Place { name: "Mount Fuji", lat: 35.3606, lon: 138.7274, range: 26000.0, heading: 300.0, tilt: 66.0 },
   Place { name: "Dubai", lat: 25.1972, lon: 55.2744, range: 2800.0, heading: 300.0, tilt: 64.0 },
];

pub const EXAG: [f64; 4] = [1.0, 1.5, 2.0, 3.0];
pub const DETAIL: [(&str, f64); 3] = [("Low", 420.0), ("Medium", 290.0), ("High", 200.0)];
pub const MIN_RANGE: f64 = 40.0;
pub const MAX_RANGE: f64 = 3.0e7;

#[derive(Clone, Debug, PartialEq)]
pub struct View
{
   // Radians.
   pub lat: f64,
   pub lon: f64,
   // Eye distance from the focus, metres.
   pub range: f64,
   // Degrees clockwise from north that the camera looks toward.
   pub heading: f64,
   pub label: String,
}

impl View
{
   pub fn of (p: &Place) -> Self
   {
      Self { lat: p.lat * DEG, lon: p.lon * DEG, range: p.range, heading: p.heading, label: p.name.to_string () }
   }

   pub fn at (lat: f64, lon: f64, range: f64, heading: f64) -> Self
   {
      let mut v = Self { lat: lat * DEG, lon: lon * DEG, range, heading, label: String::new () };
      v.clamp ();
      v.label = format! ("{:.4}°{} {:.4}°{}", lat.abs (), if lat >= 0.0 { 'N' } else { 'S' }, lon.abs (), if lon >= 0.0 { 'E' } else { 'W' });
      v
   }

   pub fn clamp (&mut self)
   {
      self.range = self.range.clamp (MIN_RANGE, MAX_RANGE);
      self.lat = self.lat.clamp (-84.0 * DEG, 84.0 * DEG);
      self.lon = (self.lon + std::f64::consts::PI).rem_euclid (2.0 * std::f64::consts::PI) - std::f64::consts::PI;
      self.heading = self.heading.rem_euclid (360.0);
   }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Photo
{
   Google,
   Ion,
}

pub struct Start
{
   pub view: View,
   pub layer: usize,
   pub exag: usize,
   pub detail: usize,
   pub buildings: bool,
   pub search: Option<String>,
   pub photo: Option<(Photo, String)>,
   pub max_tiles: usize,
   pub max_buildings: usize,
   // Where the host camera starts, in fabric metres; it frames the view.
   pub camera: [f64; 3],
   // True only when the fabric URL itself carried a place. A nested fabric
   // has none, and must not move the host camera.
   pub place_url: bool,
   // Tiles.bLit. False leaves imagery and photoreal tiles unlit.
   pub lit: bool,
}

pub const DEFAULT_CAMERA: [f64; 3] = [-883.0, 0.0, 469.0];

// A Data value as plain text: JSON strings unquoted, anything else as written.
pub fn text (raw: &str) -> String
{
   let raw = raw.trim ();
   serde_json::from_str::<String> (raw).unwrap_or_else (|_| raw.trim_matches ('"').to_string ())
}

fn flag (s: &str) -> Option<bool>
{
   match s.trim ().to_ascii_lowercase ().as_str ()
   {
      "1" | "true" | "on" | "yes" => Some (true),
      "0" | "false" | "off" | "no" => Some (false),
      _ => None,
   }
}

pub fn place_named (s: &str) -> Option<usize>
{
   let s = s.trim ();

   if let Ok (n) = s.parse::<usize> ()
   {
      return (1..=PLACES.len ()).contains (&n).then (|| n - 1);
   }

   PLACES.iter ().position (|p| p.name.eq_ignore_ascii_case (s) || p.name.replace (' ', "").eq_ignore_ascii_case (s))
}

fn layer_named (s: &str) -> Option<usize>
{
   LAYERS.iter ().position (|l| l.id.eq_ignore_ascii_case (s.trim ()))
}

fn detail_named (s: &str) -> Option<usize>
{
   DETAIL.iter ().position (|d| d.0.eq_ignore_ascii_case (s.trim ()))
}

fn exag_of (v: f64) -> usize
{
   EXAG.iter ().enumerate ()
      .min_by (|a, b| (a.1 - v).abs ().partial_cmp (&(b.1 - v).abs ()).unwrap_or (std::cmp::Ordering::Equal))
      .map_or (0, |(i, _)| i)
}

// [lat, lon, range?, heading?] in degrees and metres.
fn view_of (nums: &[f64], base: &View) -> Option<View>
{
   if nums.len () < 2 || nums[0].abs () > 85.0 || nums[1].abs () > 180.0
   {
      return None;
   }

   let range = nums.get (2).copied ().filter (|r| *r > 0.0).unwrap_or (base.range);
   let heading = nums.get (3).copied ().unwrap_or (base.heading);

   Some (View::at (nums[0], nums[1], range, heading))
}

pub fn start (get: impl Fn (&str) -> Option<String>, href: &str) -> Start
{
   let data = |path: &str| get (path).map (|s| text (&s)).filter (|s| !s.is_empty ());
   let url = |key: &str| query::param (href, key).filter (|s| !s.is_empty ());
   let num = |s: Option<String>| s.and_then (|s| s.trim ().parse::<f64> ().ok ()).filter (|v| v.is_finite ());

   let mut view = View::of (&PLACES[1]);

   if let Some (i) = data ("View.sPlace").and_then (|s| place_named (&s)) { view = View::of (&PLACES[i]); }

   if let (Some (lat), Some (lon)) = (num (data ("View.dLat")), num (data ("View.dLon")))
   {
      let nums = [lat, lon, num (data ("View.dRangeM")).unwrap_or (view.range), num (data ("View.dHeading")).unwrap_or (view.heading)];
      if let Some (v) = view_of (&nums, &view) { view = v; }
   }

   let mut place_url = false;

   if let Some (i) = url ("place").and_then (|s| place_named (&s))
   {
      view = View::of (&PLACES[i]);
      place_url = true;
   }
   if let Some (v) = url ("lat_lon").and_then (|s| view_of (&query::numbers (&s), &view)) { view = v; }
   if let Some (v) = url ("view").or_else (|| query::hash (href)).and_then (|s| view_of (&query::numbers (&s), &view)) { view = v; }
   if let Some (r) = num (url ("range")) { view.range = r; }
   if let Some (h) = num (url ("heading")) { view.heading = h; }
   view.clamp ();

   let layer = url ("layer").or_else (|| data ("Imagery.sLayer")).and_then (|s| layer_named (&s)).unwrap_or (0);
   let exag = num (url ("exag").or_else (|| data ("Terrain.dExaggeration"))).map_or (0, exag_of);
   let detail = url ("detail").or_else (|| data ("Detail.sLevel")).and_then (|s| detail_named (&s)).unwrap_or (1);
   let buildings = url ("buildings").or_else (|| data ("Buildings.bShow")).and_then (|s| flag (&s)).unwrap_or (true);
   let search = url ("q").or_else (|| data ("Search.sQuery"));

   let photo = if let Some (k) = url ("google_key") { Some ((Photo::Google, k)) }
      else if let Some (k) = url ("ion_token") { Some ((Photo::Ion, k)) }
      else
      {
         match (data ("Photoreal.sMode").map (|s| s.to_ascii_lowercase ()), data ("Photoreal.sKey"))
         {
            (Some (m), Some (k)) if m == "google" => Some ((Photo::Google, k)),
            (Some (m), Some (k)) if m == "ion" => Some ((Photo::Ion, k)),
            _ => None,
         }
      };

   let lit = data ("Tiles.bLit").and_then (|s| flag (&s)).unwrap_or (false);
   let max_tiles = num (data ("Detail.nMaxTiles")).map_or (260, |v| v.clamp (16.0, 600.0) as usize);
   let max_buildings = num (data ("Buildings.nMax")).map_or (18, |v| v.clamp (0.0, 48.0) as usize);
   let mut camera = DEFAULT_CAMERA;

   if let Some (s) = get ("Camera.Position")
   {
      let n = query::numbers (&s);
      if n.len () == 3 && (n[0] != 0.0 || n[1] != 0.0 || n[2] != 0.0) { camera = [n[0], n[1], n[2]]; }
   }

   Start { view, layer, exag, detail, buildings, search, photo, max_tiles, max_buildings, camera, place_url, lit }
}

// The page's search result framing: the first Photon feature's position, with
// a range from its extent or its type.
pub fn search_view (json: &str) -> Option<View>
{
   let j: serde_json::Value = serde_json::from_str (json).ok ()?;
   let f = j.get ("features")?.get (0)?;
   let c = f.get ("geometry")?.get ("coordinates")?;
   let (lon, lat) = (c.get (0)?.as_f64 ()?, c.get (1)?.as_f64 ()?);
   let p = f.get ("properties")?;
   let kind = p.get ("type").and_then (|t| t.as_str ()).unwrap_or ("");
   let typical = match kind
   {
      "country" => Some (2e6), "state" => Some (6e5), "county" => Some (1.2e5), "city" => Some (2.5e4),
      "district" | "locality" => Some (7000.0), "street" => Some (1500.0), "house" => Some (600.0), _ => None,
   };
   let mut span = typical.unwrap_or (3000.0);

   if let Some (e) = p.get ("extent").and_then (|e| e.as_array ()).filter (|e| e.len () == 4)
   {
      let e: Vec<f64> = e.iter ().filter_map (|v| v.as_f64 ()).collect ();

      if e.len () == 4
      {
         let (w, n, ea, s) = (e[0], e[1], e[2], e[3]);
         let x = ((n - s).abs () * 111e3).max ((ea - w).abs () * 111e3 * (lat * DEG).cos ()).max (800.0);
         // France's extent spans its overseas territories, for one.
         span = if x < 4e6 { x } else { x.min (typical.unwrap_or (2e6)) };
      }
   }

   let mut v = View::at (lat, lon, (span * 1.8).clamp (1200.0, 2.2e7), 0.0);
   let names: Vec<&str> = ["name", "city", "state", "country"].iter ().filter_map (|k| p.get (*k).and_then (|v| v.as_str ())).collect ();
   let mut label: Vec<&str> = Vec::new ();

   for n in names
   {
      if !label.contains (&n) { label.push (n); }
   }

   if !label.is_empty ()
   {
      v.label = label.join (", ");
   }

   Some (v)
}

// The tileset URL from a Cesium ion endpoint answer.
pub fn ion_tileset (json: &str) -> Option<String>
{
   let j: serde_json::Value = serde_json::from_str (json).ok ()?;

   if let Some (u) = j.get ("options").and_then (|o| o.get ("url")).and_then (|u| u.as_str ())
   {
      return Some (u.to_string ());
   }

   let url = j.get ("url")?.as_str ()?;

   match j.get ("accessToken").and_then (|t| t.as_str ())
   {
      Some (t) => Some (format! ("{url}{}access_token={t}", if url.contains ('?') { '&' } else { '?' })),
      None => Some (url.to_string ()),
   }
}

#[cfg(test)]
mod tests
{
   use super::*;

   const BASE: &str = "https://cdn.rp1.com/fabric/open-earth.json";

   fn none (_: &str) -> Option<String> { None }

   #[test]
   fn defaults_to_london ()
   {
      let s = start (none, BASE);

      assert_eq! (s.view.label, "London");
      assert_eq! ((s.layer, s.exag, s.detail, s.buildings), (0, 0, 1, true));
      assert_eq! (s.camera, DEFAULT_CAMERA);
      assert! (!s.place_url);
      assert! (!s.lit);
      assert_eq! (with_lit (google_url ("K"), false), google_url ("K"));
      assert_eq! (with_lit (google_url ("K"), true), format! ("{}&sneeze_lit=1", google_url ("K")));
   }

   #[test]
   fn data_then_url ()
   {
      let get = |p: &str| match p
      {
         "View.sPlace" => Some ("\"Matterhorn\"".to_string ()),
         "Imagery.sLayer" => Some ("\"s2\"".to_string ()),
         "Terrain.dExaggeration" => Some ("2".to_string ()),
         "Camera.Position" => Some ("[-10, 0, 5]".to_string ()),
         "Tiles.bLit" => Some ("true".to_string ()),
         _ => None,
      };

      let s = start (get, BASE);
      assert_eq! (s.view.label, "Matterhorn");
      assert_eq! ((s.layer, s.exag), (2, 2));
      assert_eq! (s.camera, [-10.0, 0.0, 5.0]);
      assert! (!s.place_url);
      assert! (s.lit);

      let s = start (get, &format! ("{BASE}?place=dubai&layer=map&buildings=0&q=Big%20Ben"));
      assert_eq! (s.view.label, "Dubai");
      assert! (s.place_url);
      assert_eq! (s.layer, 3);
      assert! (!s.buildings);
      assert_eq! (s.search.as_deref (), Some ("Big Ben"));

      let s = start (get, &format! ("{BASE}#40.7,-74.0,1500,90,60"));
      assert! ((s.view.lat / DEG - 40.7).abs () < 1e-9 && s.view.range == 1500.0 && s.view.heading == 90.0);
      assert! (!s.place_url);
   }

   #[test]
   fn reads_a_photon_answer ()
   {
      let json = r#"{"features":[{"geometry":{"coordinates":[-0.1246,51.5007],"type":"Point"},
         "properties":{"name":"Big Ben","city":"London","country":"United Kingdom","type":"house"}}]}"#;
      let v = search_view (json).unwrap ();

      assert_eq! (v.label, "Big Ben, London, United Kingdom");
      assert_eq! (v.range, 1200.0);
      assert! (search_view (r#"{"features":[]}"#).is_none ());
   }

   #[test]
   fn reads_an_ion_endpoint ()
   {
      assert_eq! (ion_tileset (r#"{"type":"3DTILES","options":{"url":"https://tile.googleapis.com/v1/3dtiles/root.json?key=K"}}"#).as_deref (),
         Some ("https://tile.googleapis.com/v1/3dtiles/root.json?key=K"));
      assert_eq! (ion_tileset (r#"{"url":"https://assets.ion.cesium.com/1/tileset.json","accessToken":"T"}"#).as_deref (),
         Some ("https://assets.ion.cesium.com/1/tileset.json?access_token=T"));
   }
}
