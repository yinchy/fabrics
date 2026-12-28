#![allow(non_snake_case)]

// The fabric module. The host owns the camera. WASD, the wheel and the look
// drag move that camera; each tick the guest reads it and picks imagery and
// buildings for the eye it implies, fetching what is new and dropping what has
// left the view. The world stays in true metres, Earth-centred, so a parent
// body's surface and this mesh are the same size. A place in the fabric URL
// moves the camera there, plus the primary camera offset. Without that
// parameter the camera is left alone, so a nested fabric does not grab it.
// A place key, zoom or turn only changes what is loaded.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use sneeze::abi::{kSNEEZE_ABI_METHOD_VIEWPORT_POSITION_GET, kSNEEZE_ABI_METHOD_VIEWPORT_POSITION_SET, kSNEEZE_ABI_METHOD_VIEWPORT_ROTATION_GET, kSNEEZE_ABI_METHOD_VIEWPORT_ROTATION_SET, kSNEEZE_ABI_TYPE_VIEWPORT};
use sneeze::*;

use crate::dem::{self, Grid};
use crate::geo::{self, Frame, V3, DEG};
use crate::panel;
use crate::query;
use crate::settings::{self, Photo, View, DETAIL, EXAG, LAYERS, PLACES};
use crate::tiles::{self, Lod, BLD_Z};
use crate::{buildings, globe, mvt, raster, terrain};

const TICK_MS: i32 = 50;
const MAX_INFLIGHT: usize = 12;
const BUILDS_PER_TICK: usize = 3;
const NET_CAP: usize = 40 << 20;
const GRID_CAP: usize = 80;
const SPARE_NODES: usize = 120;
const SETTLE_TICKS: u64 = 240;
// Ticks a drawn tile stays up after the tile that replaces it is shown. A
// hidden tile is scale 0, and the host does not upload those, so the
// replacement has to be on screen before the old one can go.
const COVER_TICKS: u64 = 30;
const RETRY_TICKS: u64 = 80;
const PANEL_TICKS: u64 = 20;
// Pixels per radian for a 1000 px tall view.
const K_PIXELS: f64 = 1000.0;
const GLOBE_RANGE: f64 = 1.5e5;
// A jump further than this rebuilds in a frame centred on the new place.
const REFRAME: f64 = 0.5 * DEG;
const DEM_MAX_Z: u32 = 15;
const UNSET: u32 = u32::MAX;

const TYPE_NODE: u16 = 8;
const METHOD_MODEL: u16 = 9;
const TYPE_VIEWPORT: u16 = 5;
const METHOD_CLICK: u16 = 5;
const METHOD_KEY: u16 = 60;

const DEFAULT_PANEL_POSITION: [f64; 3] = [-325.0, 250.0, 241.0];
const DEFAULT_PANEL_BOUND: [f64; 3] = [0.0, 180.0, 240.0];

#[link(wasm_import_module = "Sneeze")]
extern "C"
{
   fn Call (nOffset: i32, nSize: i32) -> i64;
}

// ---------- network ----------

enum Got
{
   Wait,
   Ok (Rc<Vec<u8>>),
   // A definite no: not found, or refused for good.
   Missing,
   // Network trouble; asked again after a pause.
   Failed,
}

struct FETCH
{
   req: u64,
   done: bool,
   status: i32,
   body: Option<Rc<Vec<u8>>>,
   used: u64,
   at: u64,
}

#[derive(Default)]
struct NET
{
   map: HashMap<String, FETCH>,
   reqs: HashMap<u64, String>,
   queue: VecDeque<String>,
   bytes: usize,
   ok: u64,
   failed: u64,
}

fn Issue (pHost: &HOST, sUrl: &str) -> u64
{
   let pRequest = pHost.Network ().Request_Open (eSNEEZE_ABI_REQUEST_VERB::kSNEEZE_ABI_REQUEST_VERB_GET, sUrl);

   if !pRequest.IsValid ()
   {
      return 0;
   }

   pRequest.Header_Set ("User-Agent", "fabrics-open-earth/0.1 (spatial fabric)");
   pRequest.Header_Set ("Accept", "*/*");
   pRequest.Timeout_Set (25_000);

   if !pRequest.Send ()
   {
      pRequest.Close ();
      return 0;
   }

   pRequest.Index ()
}

impl NET
{
   fn want (&mut self, url: &str, tick: u64) -> Got
   {
      if let Some (f) = self.map.get_mut (url)
      {
         f.used = tick;

         if !f.done
         {
            return Got::Wait;
         }

         let s = f.status;

         if let (200, Some (b)) = (s, &f.body)
         {
            return Got::Ok (b.clone ());
         }

         if s == 200 || s == 204 || ((400..500).contains (&s) && s != 429)
         {
            return Got::Missing;
         }

         if tick < f.at + RETRY_TICKS
         {
            return Got::Failed;
         }

         self.map.remove (url);
      }

      self.map.insert (url.to_string (), FETCH { req: 0, done: false, status: 0, body: None, used: tick, at: tick });
      self.queue.push_back (url.to_string ());
      Got::Wait
   }

   fn pump (&mut self, pHost: &HOST, tick: u64)
   {
      while self.reqs.len () < MAX_INFLIGHT
      {
         let Some (url) = self.queue.pop_front () else { break };
         let Some (f) = self.map.get_mut (&url) else { continue };

         if f.done || f.req != 0
         {
            continue;
         }

         let id = Issue (pHost, &url);

         if id == 0
         {
            f.done = true;
            f.at = tick;
            self.failed += 1;
         }
         else
         {
            f.req = id;
            self.reqs.insert (id, url);
         }
      }
   }

   fn take (&mut self, id: u64, status: i32, body: Vec<u8>, tick: u64)
   {
      let Some (url) = self.reqs.remove (&id) else { return };
      let Some (f) = self.map.get_mut (&url) else { return };

      f.done = true;
      f.status = status;
      f.at = tick;

      if status == 200 && !body.is_empty ()
      {
         self.bytes += body.len ();
         f.body = Some (Rc::new (body));
         self.ok += 1;
      }
      else if status == 0 || status >= 500 || status == 429
      {
         self.failed += 1;
      }
   }

   // Requests not yet sent are forgotten; whatever is still wanted asks again
   // in the new order.
   fn drop_queued (&mut self)
   {
      for url in self.queue.drain (..)
      {
         if self.map.get (&url).map_or (false, |f| !f.done && f.req == 0)
         {
            self.map.remove (&url);
         }
      }
   }

   fn forget (&mut self, url: &str)
   {
      if self.map.get (url).map_or (false, |f| f.done)
      {
         if let Some (b) = self.map.remove (url).and_then (|f| f.body)
         {
            self.bytes -= b.len ();
         }
      }
   }

   fn trim (&mut self, tick: u64)
   {
      if self.bytes <= NET_CAP
      {
         return;
      }

      let mut old: Vec<(u64, String)> = self.map.iter ()
         .filter (|(_, f)| f.done && f.body.is_some () && f.used < tick)
         .map (|(u, f)| (f.used, u.clone ()))
         .collect ();
      old.sort ();

      for (_, url) in old
      {
         if self.bytes <= NET_CAP * 3 / 4
         {
            break;
         }

         self.forget (&url);
      }
   }

   fn close (&mut self)
   {
      for id in self.reqs.keys ()
      {
         REQUEST::New (*id).Close ();
      }

      self.reqs.clear ();
   }
}

// ---------- scene state ----------

enum Need<T>
{
   Wait,
   Have (T),
   Fail,
}

// One build of the world: a frame, the imagery and exaggeration it was built
// with, and the node every tile hangs from.
struct GEN
{
   id: u32,
   frame: Frame,
   world: NODE,
   layer: usize,
   exag: usize,
   globe: Option<NODE>,
   globe_shown: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum STATE
{
   Want,
   Ready,
   Failed (u64),
}

// (generation, building tile, z, x, y)
type KEY = (u32, bool, u32, u32, u32);

struct TILE
{
   img_z: u32,
   state: STATE,
   node: Option<NODE>,
   shown: bool,
   used: u64,
   ready: u64,
   shown_at: u64,
}

enum IMAGE
{
   Bytes (u32, u32, u32, Rc<Vec<u8>>),
   Vector (u32, Option<Rc<Vec<u8>>>),
}

#[derive(Clone, Copy)]
struct PLACE
{
   aPosition: [f64; 3],
   aRotation: [f64; 4],
   aScale: [f64; 3],
   aBound: [f64; 3],
   nWidth: u32,
   nHeight: u32,
   nDensity: u32,
   nScale: u32,
   nBillboard: u32,
}

struct EARTH
{
   fabric: u64,
   root: NODE,
   gens: Vec<GEN>,
   gen_next: u32,
   tiles: HashMap<KEY, TILE>,
   want: Vec<KEY>,
   want_set: HashSet<KEY>,
   net: NET,
   grids: HashMap<(u32, u32, u32), (Rc<Grid>, u64)>,
   solid: Rc<Vec<u8>>,

   view: View,
   focus_h: f64,
   applied: Option<[f64; 5]>,
   layer: usize,
   exag: usize,
   detail: usize,
   buildings: bool,
   lit: bool,
   // The live camera, in Earth-centred metres, once the host has reported it.
   cam_eye: Option<V3>,
   cam_fwd: Option<V3>,
   // Set when the URL named a place. Live reads are ignored until the host
   // reports this position, so the opening camera near the origin cannot
   // pull the view back inside the Earth.
   posed: Option<V3>,
   max_tiles: usize,
   max_buildings: usize,

   dirty: bool,
   settle_from: u64,
   settled: bool,
   tick: u64,

   panel: Option<NODE>,
   place: PLACE,
   panel_on: bool,
   panel_dirty: bool,
   panel_at: u64,
   panel_status: String,
   message: String,

   search: Option<(String, String)>,
   photo: Option<(Photo, String)>,
   photo_on: bool,
   photo_url: Option<String>,
   photo_status: String,
   ion: Option<String>,
   // One tileset node for the whole session, under the root rather than a
   // generation's world: a reframe moves it instead of reopening it, so the
   // host keeps every tile it has loaded.
   photo_node: Option<NODE>,
}

static mut EARTHS: Vec<EARTH> = Vec::new ();

fn Earths () -> &'static mut Vec<EARTH>
{
   unsafe { &mut *core::ptr::addr_of_mut! (EARTHS) }
}

fn Find (twFabric: u64) -> Option<&'static mut EARTH>
{
   Earths ().iter_mut ().find (|p| p.fabric == twFabric)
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

fn Open_Group (pHost: &HOST, pParent: NODE, sName: &str) -> NODE
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Name (sName)
          .Parent (pParent.Class (), pParent.ObjectIx ())
          .Position (0.0, 0.0, 0.0)
          .Rotation (0.0, 0.0, 0.0, 1.0)
          .Scale_Axes (1.0, 1.0, 1.0)
          .Bound (0.0, 0.0, 0.0);

   pHost.Fabric ().Node_Open (&pObject)
}

// Opened hidden (scale 0); the visibility pass shows it.
fn Open_Model (pHost: &HOST, pParent: NODE, sName: &str, aPos: V3, aBound: [f64; 3], aGlb: &[u8]) -> Option<NODE>
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

   pObject.Name (sName)
          .Parent (pParent.Class (), pParent.ObjectIx ())
          .Position (aPos[0], aPos[1], aPos[2])
          .Rotation (0.0, 0.0, 0.0, 1.0)
          .Scale_Axes (0.0, 0.0, 0.0)
          .Bound (aBound[0], aBound[1], aBound[2].max (1.0));

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if pNode.IsValid () && Attach (pNode, aGlb)
   {
      return Some (pNode);
   }

   if pNode.IsValid ()
   {
      pHost.Fabric ().Node_Close (pNode);
   }

   None
}

fn Show (pNode: NODE, bShow: bool)
{
   let d = if bShow { 1.0 } else { 0.0 };
   pNode.Scale_Axes (d, d, d);
}

fn Grid_Of (grids: &mut HashMap<(u32, u32, u32), (Rc<Grid>, u64)>, net: &mut NET, z: u32, x: u32, y: u32, tick: u64) -> Need<Rc<Grid>>
{
   if let Some (e) = grids.get_mut (&(z, x, y))
   {
      e.1 = tick;
      return Need::Have (e.0.clone ());
   }

   let url = settings::dem_url (z, x, y);
   let grid = match net.want (&url, tick)
   {
      Got::Ok (b) => dem::decode (z, x, y, &b).unwrap_or_else (|| dem::flat (z, x, y)),
      Got::Missing => dem::flat (z, x, y),
      Got::Failed => return Need::Fail,
      Got::Wait => return Need::Wait,
   };

   net.forget (&url);

   let grid = Rc::new (grid);
   grids.insert ((z, x, y), (grid.clone (), tick));
   Need::Have (grid)
}

// The imagery for a terrain tile: this tile, or the nearest ancestor the
// source has (cropped through the texture coordinates), or for the map style
// the vector tile to draw.
fn Image_Of (net: &mut NET, tile: &mut TILE, layer: usize, z: u32, x: u32, y: u32, tick: u64, solid: &Rc<Vec<u8>>) -> Need<IMAGE>
{
   if LAYERS[layer].vector
   {
      let zv = z.min (BLD_Z);
      let d = z - zv;

      return match net.want (&settings::vector_url (zv, x >> d, y >> d), tick)
      {
         Got::Ok (b) => Need::Have (IMAGE::Vector (zv, Some (b))),
         Got::Missing => Need::Have (IMAGE::Vector (zv, None)),
         Got::Failed => Need::Fail,
         Got::Wait => Need::Wait,
      };
   }

   let top = z.min (LAYERS[layer].max);
   let floor = top.saturating_sub (6);

   if tile.img_z == UNSET || tile.img_z > top
   {
      tile.img_z = top;
   }

   loop
   {
      let zi = tile.img_z;
      let d = z - zi;
      let (xi, yi) = (x >> d, y >> d);

      match net.want (&settings::imagery_url (layer, zi, xi, yi), tick)
      {
         Got::Ok (b) => return Need::Have (IMAGE::Bytes (zi, xi, yi, b)),
         Got::Missing if zi > floor => tile.img_z -= 1,
         Got::Missing => return Need::Have (IMAGE::Bytes (z, x, y, solid.clone ())),
         Got::Failed => return Need::Fail,
         Got::Wait => return Need::Wait,
      }
   }
}

fn Fmt_Distance (m: f64) -> String
{
   if m > 1e5 { format! ("{:.0} km", m / 1000.0) }
   else if m > 1e4 { format! ("{:.1} km", m / 1000.0) }
   else { format! ("{m:.0} m") }
}

fn viewport_read (fabric: u64, method: u16, out: &mut [u8]) -> bool
{
   let mut pkt = Vec::with_capacity (24);

   pkt.extend_from_slice (&kSNEEZE_ABI_TYPE_VIEWPORT.to_le_bytes ());
   pkt.extend_from_slice (&method.to_le_bytes ());
   pkt.extend_from_slice (&0u32.to_le_bytes ());
   pkt.extend_from_slice (&fabric.to_le_bytes ());
   pkt.extend_from_slice (&(out.as_ptr () as u32 as i32).to_le_bytes ());
   pkt.extend_from_slice (&(out.len () as i32).to_le_bytes ());

   let n = (pkt.len () - 8) as u32;
   pkt[4..8].copy_from_slice (&n.to_le_bytes ());

   unsafe { Call (pkt.as_ptr () as i32, pkt.len () as i32) == out.len () as i64 }
}

fn viewport_write (fabric: u64, method: u16, values: &[f64]) -> bool
{
   let mut pkt = Vec::with_capacity (8 + 8 + values.len () * 8);

   pkt.extend_from_slice (&kSNEEZE_ABI_TYPE_VIEWPORT.to_le_bytes ());
   pkt.extend_from_slice (&method.to_le_bytes ());
   pkt.extend_from_slice (&0u32.to_le_bytes ());
   pkt.extend_from_slice (&fabric.to_le_bytes ());

   for v in values
   {
      pkt.extend_from_slice (&v.to_le_bytes ());
   }

   let n = (pkt.len () - 8) as u32;
   pkt[4..8].copy_from_slice (&n.to_le_bytes ());

   unsafe { Call (pkt.as_ptr () as i32, pkt.len () as i32) == 1 }
}

// The host's camera quaternion takes +X to the look direction.
fn quat_x (q: [f64; 4]) -> V3
{
   let (x, y, z, w) = (q[0], q[1], q[2], q[3]);

   [1.0 - 2.0 * (y * y + z * z), 2.0 * (w * z + x * y), 2.0 * (x * z - w * y)]
}

// The host's inverse: a quaternion whose +X image is this direction.
fn quat_from_forward (f: V3) -> [f64; 4]
{
   let l = geo::len (f);
   let (x, y, z) = if l > 1e-9 { (f[0] / l, f[1] / l, f[2] / l) } else { (1.0, 0.0, 0.0) };
   let (qy, qz, w) = (-z, y, 1.0 + x);
   let n = (qy * qy + qz * qz + w * w).sqrt ();

   if n < 1e-8 { [0.0, 0.0, 1.0, 0.0] } else { [0.0, qy / n, qz / n, w / n] }
}

impl EARTH
{
   fn current (&self) -> &GEN
   {
      self.gens.last ().expect ("a generation is always open")
   }

   fn new_gen (&mut self, pHost: &HOST, bReframe: bool)
   {
      let frame = match self.gens.last ()
      {
         Some (g) if !bReframe => g.frame,
         _ => Frame::new (self.view.lat, self.view.lon),
      };
      let world = Open_Group (pHost, self.root, "World");

      if !world.IsValid ()
      {
         pHost.Console ().Error ("open earth: world node was not created");
      }

      self.gens.push (GEN { id: self.gen_next, frame, world, layer: self.layer, exag: self.exag, globe: None, globe_shown: false });
      self.gen_next += 1;
      self.applied = None;
      self.dirty = true;
      self.panel_dirty = true;
   }

   // The view place, Earth-centred, until the live camera is read.
   fn eye (&self) -> V3
   {
      let g = self.current ();

      g.frame.ecef (g.frame.llh (self.view.lat, self.view.lon, self.focus_h))
   }

   // Looking down on the view place, in Earth-centred metres.
   fn forward (&self) -> V3
   {
      self.current ().frame.ecef_dir ([0.0, 0.0, -1.0])
   }

   fn recompute (&mut self)
   {
      let gen = self.current ().id;
      let eye = self.cam_eye.unwrap_or_else (|| self.eye ());
      let forward = self.cam_fwd.or_else (|| Some (self.forward ()));
      let lod = Lod { eye, k: K_PIXELS, threshold: DETAIL[self.detail].1, exag: EXAG[self.current ().exag], forward };
      let picks = tiles::select_within (&lod, self.max_tiles);
      let (near, far): (Vec<&tiles::Pick>, Vec<&tiles::Pick>) = picks.iter ().partition (|p| p.z >= BLD_Z);
      let mut want: Vec<KEY> = near.iter ().map (|p| (gen, false, p.z, p.x, p.y)).collect ();

      if self.buildings && self.max_buildings > 0
      {
         want.extend (tiles::building_tiles (&picks, eye, self.max_buildings).into_iter ().map (|(x, y)| (gen, true, BLD_Z, x, y)));
      }

      want.extend (far.iter ().map (|p| (gen, false, p.z, p.x, p.y)));

      if want.len () == self.want_set.len () && want.iter ().all (|k| self.want_set.contains (k))
      {
         return;
      }

      for k in &want
      {
         let t = self.tiles.entry (*k).or_insert (TILE { img_z: UNSET, state: STATE::Want, node: None, shown: false, used: 0, ready: 0, shown_at: 0 });
         t.used = self.tick;
      }

      self.want_set = want.iter ().copied ().collect ();
      self.want = want;
      self.net.drop_queued ();

      // A flight that keeps changing the set still unloads: the clock started
      // on the first change is left running, so a pause is not required.
      if self.settled
      {
         self.settle_from = self.tick;
         self.settled = false;
      }
   }

   fn try_tile (&mut self, pHost: &HOST, key: KEY, bBuild: bool) -> bool
   {
      let (gen, bld, z, x, y) = key;
      let Some (g) = self.gens.iter ().find (|g| g.id == gen) else { return false };
      let (frame, world, layer, exag) = (g.frame, g.world, g.layer, EXAG[g.exag]);
      let tick = self.tick;
      let lit = self.lit;
      let Some (tile) = self.tiles.get_mut (&key) else { return false };

      if bld
      {
         let grid = Grid_Of (&mut self.grids, &mut self.net, BLD_Z, x, y, tick);
         let vt = match self.net.want (&settings::vector_url (BLD_Z, x, y), tick)
         {
            Got::Ok (b) => Need::Have (Some (b)),
            Got::Missing => Need::Have (None),
            Got::Failed => Need::Fail,
            Got::Wait => Need::Wait,
         };

         let (grid, vt) = match (grid, vt)
         {
            (Need::Fail, _) | (_, Need::Fail) => { tile.state = STATE::Failed (tick); return false; }
            (Need::Have (g), Need::Have (v)) => (g, v),
            _ => return false,
         };

         if !bBuild
         {
            return false;
         }

         let layers = vt.map (|b| mvt::decode (&b)).unwrap_or_default ();
         let built = mvt::layer (&layers, "building").and_then (|l| buildings::build (&frame, x, y, l, &grid, exag));

         tile.state = STATE::Ready;

         if let Some (b) = built
         {
            let w = geo::tile_width_m (BLD_Z, y);
            tile.node = Open_Model (pHost, world, &format! ("Buildings {x}/{y}"), b.center, [w, w, b.top], &b.glb);

            if tile.node.is_none ()
            {
               tile.state = STATE::Failed (tick);
            }
         }

         return true;
      }

      let zt = z.saturating_sub (2).min (DEM_MAX_Z);
      let d = z - zt;
      let grid = Grid_Of (&mut self.grids, &mut self.net, zt, x >> d, y >> d, tick);
      let image = Image_Of (&mut self.net, tile, layer, z, x, y, tick, &self.solid);

      let (grid, image) = match (grid, image)
      {
         (Need::Fail, _) | (_, Need::Fail) => { tile.state = STATE::Failed (tick); return false; }
         (Need::Have (g), Need::Have (i)) => (g, i),
         _ => return false,
      };

      if !bBuild
      {
         return false;
      }

      let (img, bytes) = match image
      {
         IMAGE::Bytes (zi, xi, yi, b) => ((zi, xi, yi), b),
         IMAGE::Vector (zv, b) =>
         {
            let layers = b.map (|b| mvt::decode (&b)).unwrap_or_default ();
            ((z, x, y), Rc::new (raster::map_tile (&layers, z, x, y, zv)))
         }
      };

      let built = terrain::build (&frame, z, x, y, &grid, exag, img, &bytes, lit);
      tile.node = Open_Model (pHost, world, &format! ("Terrain {z}/{x}/{y}"), built.center, [built.width, built.width, built.top], &built.glb);
      tile.state = if tile.node.is_some () { tile.ready = tick; STATE::Ready } else { STATE::Failed (tick) };
      true
   }

   fn build_some (&mut self, pHost: &HOST)
   {
      let mut built = 0;

      for key in self.want.clone ()
      {
         let Some (t) = self.tiles.get_mut (&key) else { continue };

         match t.state
         {
            STATE::Ready => continue,
            STATE::Failed (at) if self.tick < at + RETRY_TICKS => continue,
            STATE::Failed (_) => t.state = STATE::Want,
            STATE::Want => {}
         }

         if self.try_tile (pHost, key, built < BUILDS_PER_TICK)
         {
            built += 1;
         }
      }
   }

   fn retire (&mut self, pHost: &HOST)
   {
      if self.gens.len () < 2
      {
         return;
      }

      let cur = self.current ().id;
      let old: Vec<GEN> = self.gens.drain (..self.gens.len () - 1).collect ();

      self.tiles.retain (|k, t|
      {
         if k.0 == cur
         {
            return true;
         }

         if let Some (n) = t.node
         {
            pHost.Fabric ().Node_Close (n);
         }

         false
      });

      for g in old
      {
         if let Some (n) = g.globe
         {
            pHost.Fabric ().Node_Close (n);
         }

         pHost.Fabric ().Node_Close (g.world);
      }
   }

   fn update_visibility (&mut self, pHost: &HOST)
   {
      if !self.settled
      {
         let done = self.want.iter ().all (|k| self.tiles.get (k).map_or (true, |t| t.state != STATE::Want));

         if done || self.tick > self.settle_from + SETTLE_TICKS
         {
            self.settled = true;
            self.retire (pHost);
            self.panel_dirty = true;
         }
      }

      // A selected tile keeps the tiles already drawn over that ground until
      // it has itself been shown for COVER_TICKS. Showing it (scale 1) is what
      // makes the host upload the mesh; the old tile fills the hole until then.
      let mut hold: HashSet<KEY> = HashSet::new ();
      let built: Vec<KEY> = self.tiles.iter ()
         .filter (|(k, t)| !k.1 && t.node.is_some ())
         .map (|(k, _)| *k)
         .collect ();

      for &k in &self.want
      {
         if k.1
         {
            continue;
         }

         let on_screen = self.tiles.get (&k).map_or (false, |t| t.shown_at != 0 && self.tick >= t.shown_at + COVER_TICKS);

         if on_screen
         {
            continue;
         }

         let (gen, _, z, x, y) = k;
         let mut zz = z;
         let mut xx = x;
         let mut yy = y;

         while zz > 0
         {
            zz -= 1;
            xx >>= 1;
            yy >>= 1;
            let pk = (gen, false, zz, xx, yy);

            if self.tiles.get (&pk).map_or (false, |t| t.node.is_some ())
            {
               hold.insert (pk);
            }
         }

         for &d in &built
         {
            if d.0 != gen || d.2 <= z
            {
               continue;
            }

            let s = d.2 - z;

            if d.3 >> s == x && d.4 >> s == y
            {
               hold.insert (d);
            }
         }
      }

      let photo = self.photo_on && self.photo_node.is_some ();
      let near: HashSet<u32> = self.gens.iter ()
         .filter (|g| geo::angle (g.frame.lat, g.frame.lon, self.view.lat, self.view.lon) < 2.0 * DEG)
         .map (|g| g.id)
         .collect ();

      for (key, t) in self.tiles.iter_mut ()
      {
         let Some (node) = t.node else { continue };
         let desired = self.want_set.contains (key);
         let show = if photo || (key.1 && !self.buildings) || !near.contains (&key.0) { false }
            else if desired || hold.contains (key) { true }
            else if self.settled { false }
            else { t.shown };

         if show && t.shown_at == 0
         {
            t.shown_at = self.tick;
         }

         if !show
         {
            t.shown_at = 0;
         }

         if show != t.shown
         {
            Show (node, show);
            t.shown = show;
         }

         if desired
         {
            t.used = self.tick;
         }
      }

      // Spare built tiles stay (hidden) for when the view comes back, up to a cap.
      let cur = self.current ().id;
      let mut spare: Vec<(u64, KEY)> = self.tiles.iter ()
         .filter (|(k, t)| k.0 == cur && t.node.is_some () && !t.shown && !self.want_set.contains (k))
         .map (|(k, t)| (t.used, *k))
         .collect ();

      if spare.len () > SPARE_NODES
      {
         spare.sort ();

         for (_, k) in spare.iter ().take (spare.len () - SPARE_NODES)
         {
            if let Some (n) = self.tiles.remove (k).and_then (|t| t.node)
            {
               pHost.Fabric ().Node_Close (n);
            }
         }
      }

      let want_set = &self.want_set;
      self.tiles.retain (|k, t| t.node.is_some () || want_set.contains (k));
   }

   fn update_focus (&mut self)
   {
      let (gx, gy) = (geo::merc_x (self.view.lon), geo::merc_y (self.view.lat));
      let n = geo::tiles_at (12);
      let _ = Grid_Of (&mut self.grids, &mut self.net, 12, (gx * n) as u32, (gy * n) as u32, self.tick);

      let mut target = None;

      for z in (0..=DEM_MAX_Z).rev ()
      {
         let n = geo::tiles_at (z);

         if let Some (e) = self.grids.get (&(z, (gx * n) as u32, (gy * n) as u32))
         {
            target = Some (e.0.sample (gx, gy) * EXAG[self.current ().exag]);
            break;
         }
      }

      if let Some (h) = target
      {
         self.focus_h += (h - self.focus_h) * 0.2;

         if (h - self.focus_h).abs () < 0.05
         {
            self.focus_h = h;
         }
      }
   }

   fn place_worlds (&mut self)
   {
      if self.applied.is_none ()
      {
         self.applied = Some ([0.0; 5]);

         for g in &self.gens
         {
            // q takes Earth-centred axes into this frame. The node rotation
            // takes the frame's local vertices out to Earth-centred metres.
            let o = g.frame.ecef ([0.0, 0.0, 0.0]);
            let q = g.frame.quaternion ();

            g.world.Position (o[0], o[1], o[2]);
            g.world.Rotation (-q[0], -q[1], -q[2], q[3]);
            g.world.Scale_Axes (1.0, 1.0, 1.0);
         }
      }

      self.place_photo ();
   }

   // Photoreal tiles are already Earth-centred. The root sits on the parent
   // origin, which for a body is that body's centre.
   fn place_photo (&self)
   {
      let Some (node) = self.photo_node else { return };

      node.Position (0.0, 0.0, 0.0);
      node.Rotation (0.0, 0.0, 0.0, 1.0);
      node.Scale_Axes (1.0, 1.0, 1.0);
   }

   fn update_globe (&mut self, pHost: &HOST)
   {
      let show = self.view.range > GLOBE_RANGE && !(self.photo_on && self.photo_url.is_some ());
      let g = self.gens.last_mut ().expect ("a generation is always open");

      if show && g.globe.is_none ()
      {
         g.globe = Open_Model (pHost, g.world, "Base globe", [0.0; 3], [2.0 * geo::R, 2.0 * geo::R, 2.0 * geo::R], &globe::build (&g.frame));
         g.globe_shown = false;
      }

      if let Some (n) = g.globe
      {
         if g.globe_shown != show
         {
            Show (n, show);
            g.globe_shown = show;
         }
      }
   }

   fn update_photo (&mut self, pHost: &HOST)
   {
      if let Some (url) = self.ion.clone ()
      {
         match self.net.want (&url, self.tick)
         {
            Got::Ok (b) =>
            {
               match settings::ion_tileset (&String::from_utf8_lossy (&b))
               {
                  Some (u) => { self.photo_url = Some (settings::with_lit (u, self.lit)); self.photo_status = "Cesium ion granted access; streaming Google tiles.".into (); }
                  None => self.photo_status = "Cesium ion answered without a tileset. Check the token has asset 2275207.".into (),
               }
               self.ion = None;
               self.net.forget (&url);
               self.panel_dirty = true;
            }
            Got::Missing =>
            {
               self.photo_status = "Cesium ion rejected the token. Check it is correct and has access to asset 2275207.".into ();
               self.ion = None;
               self.panel_dirty = true;
            }
            Got::Failed | Got::Wait => {}
         }
      }

      let (Some (url), true) = (self.photo_url.clone (), self.photo_on) else { return };

      if self.photo_node.is_some ()
      {
         return;
      }

      let mut pObject = SNEEZE_ABI_MAPOBJECT::Physical ();

      // The host copies Resource.sReference when the node is opened and does
      // not read a later Resource call, so the tileset URL has to be on the
      // object first. The field holds 127 bytes; this root URL fits.
      pObject.Name ("Photorealistic 3D Tiles")
             .Reference (&url)
             .Parent (self.root.Class (), self.root.ObjectIx ())
             .Position (0.0, 0.0, 0.0)
             .Rotation (0.0, 0.0, 0.0, 1.0)
             .Scale_Axes (0.0, 0.0, 0.0)
             .Bound (0.0, 0.0, 0.0);

      let node = pHost.Fabric ().Node_Open (&pObject);

      if node.IsValid ()
      {
         self.photo_node = Some (node);
         self.place_photo ();
         pHost.Console ().Info ("open earth: photorealistic 3D tiles requested");
      }
      else
      {
         self.photo_status = "The photorealistic tiles node was not created.".into ();
      }

      self.panel_dirty = true;
   }

   fn update_search (&mut self, pHost: &HOST)
   {
      let Some ((q, url)) = self.search.clone () else { return };

      match self.net.want (&url, self.tick)
      {
         Got::Ok (b) =>
         {
            match settings::search_view (&String::from_utf8_lossy (&b))
            {
               Some (v) => { self.message.clear (); self.go (pHost, v); }
               None => self.message = format! ("No match for “{q}”."),
            }
            self.search = None;
            self.net.forget (&url);
            self.panel_dirty = true;
         }
         Got::Missing | Got::Failed =>
         {
            self.message = "Search failed — check the connection.".into ();
            self.search = None;
            self.panel_dirty = true;
         }
         Got::Wait => {}
      }
   }

   fn loading (&self) -> usize
   {
      self.want.iter ().filter (|k| self.tiles.get (k).map_or (false, |t| t.state == STATE::Want)).count ()
   }

   fn status (&self) -> String
   {
      let lat = self.view.lat / DEG;
      let lon = self.view.lon / DEG;
      let n = self.loading ();
      let mut s = format! (
         "{:.4}°{} {:.4}°{} · eye {} · ground {:.0} m · heading {:.0}°",
         lat.abs (), if lat >= 0.0 { 'N' } else { 'S' }, lon.abs (), if lon >= 0.0 { 'E' } else { 'W' },
         Fmt_Distance (self.view.range), self.focus_h, self.view.heading
      );

      if n > 0
      {
         s += &format! (" · loading {n}");
      }

      if self.net.ok == 0 && self.net.failed >= 6
      {
         s += " · map servers unreachable";
      }

      s
   }

   fn update_panel (&mut self, pHost: &HOST)
   {
      if !self.panel_on
      {
         if let Some (n) = self.panel.take ()
         {
            pHost.Fabric ().Node_Close (n);
         }

         return;
      }

      let status = self.status ();

      if !self.panel_dirty && (self.tick < self.panel_at + PANEL_TICKS || status == self.panel_status)
      {
         return;
      }

      let photo = if self.photo.is_some () && !self.photo_on { "Off (press P)".to_string () } else { self.photo_status.clone () };
      let credit = if self.photo_on && self.photo_url.is_some ()
      {
         "Photorealistic 3D Tiles: Google".to_string ()
      }
      else
      {
         format! ("{} · {}", LAYERS[self.layer].credit, settings::CREDIT_REST)
      };

      let rml = panel::document (&panel::State
      {
         label: &self.view.label,
         status: &status,
         layer: self.layer,
         buildings: self.buildings,
         exag: self.exag,
         detail: self.detail,
         photo: &photo,
         message: &self.message,
         credit: &credit,
      });

      let Some (node) = Open_Panel (pHost, self.root, &self.place, &rml) else
      {
         pHost.Console ().Error ("open earth: panel was not created");
         self.panel_on = false;
         return;
      };

      // Show the new panel before retiring the old one so there is no blank frame.
      node.Bound (self.place.aBound[0], self.place.aBound[1], self.place.aBound[2]);

      if let Some (old) = self.panel.replace (node)
      {
         if !pHost.Fabric ().Node_Close (old)
         {
            old.Bound (0.0, 0.0, 0.0);
         }
      }

      self.panel_status = status;
      self.panel_dirty = false;
      self.panel_at = self.tick;
   }

   fn trim_grids (&mut self)
   {
      if self.grids.len () <= GRID_CAP
      {
         return;
      }

      let mut old: Vec<(u64, (u32, u32, u32))> = self.grids.iter ().map (|(k, e)| (e.1, *k)).collect ();
      old.sort ();

      for (_, k) in old.iter ().take (self.grids.len () - GRID_CAP)
      {
         self.grids.remove (k);
      }
   }

   // The host camera, in the same metres as the world node. None until the
   // viewport has a basis.
   fn camera_live (fabric: u64) -> Option<([f64; 3], [f64; 4])>
   {
      let mut pos = [0u8; 24];
      let mut rot = [0u8; 32];

      if !viewport_read (fabric, kSNEEZE_ABI_METHOD_VIEWPORT_POSITION_GET, &mut pos)
         || !viewport_read (fabric, kSNEEZE_ABI_METHOD_VIEWPORT_ROTATION_GET, &mut rot)
      {
         return None;
      }

      let f64s = |b: &[u8]| -> f64 { f64::from_le_bytes (b.try_into ().unwrap ()) };

      Some ((
         [f64s (&pos[0..8]), f64s (&pos[8..16]), f64s (&pos[16..24])],
         [f64s (&rot[0..8]), f64s (&rot[8..16]), f64s (&rot[16..24]), f64s (&rot[24..32])],
      ))
   }

   // The live camera is already in world metres. The world node is not scaled
   // or shifted, so this position is the eye.
   fn note_camera (&mut self)
   {
      let Some ((pos, rot)) = Self::camera_live (self.fabric) else { return };

      if let Some (want) = self.posed
      {
         if geo::dist (pos, want) > 5.0
         {
            return;
         }

         self.posed = None;
      }

      let eye = pos;
      let mut fwd = quat_x (rot);
      let fl = geo::len (fwd);

      if fl < 1e-9
      {
         return;
      }

      fwd = [fwd[0] / fl, fwd[1] / fl, fwd[2] / fl];

      let moved = match (self.cam_eye, self.cam_fwd)
      {
         (Some (e), Some (d)) =>
         {
            let alt = (geo::len (eye) - geo::R).abs ().max (50.0);

            geo::dist (e, eye) > alt * 0.12 || geo::dot (d, fwd) < 0.978
         }
         _ => true,
      };

      if moved
      {
         self.cam_eye = Some (eye);
         self.cam_fwd = Some (fwd);
         self.dirty = true;
      }
   }

   fn step (&mut self, pHost: &HOST)
   {
      self.tick += 1;
      self.update_search (pHost);
      self.note_camera ();

      if self.dirty
      {
         self.dirty = false;
         self.recompute ();
         self.panel_dirty = true;
      }

      self.build_some (pHost);
      self.update_visibility (pHost);
      self.update_focus ();
      self.place_worlds ();
      self.update_globe (pHost);
      self.update_photo (pHost);
      self.update_panel (pHost);
      self.trim_grids ();
      self.net.trim (self.tick);
      self.net.pump (pHost, self.tick);
   }

   // ---------- actions ----------

   fn go (&mut self, pHost: &HOST, v: View)
   {
      let far = geo::angle (v.lat, v.lon, self.current ().frame.lat, self.current ().frame.lon) > REFRAME;
      self.view = v;
      self.view.clamp ();
      self.redo (pHost, far);
   }

   fn redo (&mut self, pHost: &HOST, bReframe: bool)
   {
      if bReframe
      {
         self.new_gen (pHost, true);
      }

      self.dirty = true;
      self.panel_dirty = true;
   }

   fn coords_label (&mut self)
   {
      let v = View::at (self.view.lat / DEG, self.view.lon / DEG, self.view.range, self.view.heading);
      self.view.label = v.label;
   }

   fn zoom (&mut self, pHost: &HOST, k: f64)
   {
      self.view.range *= k;
      self.view.clamp ();
      self.redo (pHost, false);
   }

   fn turn (&mut self, pHost: &HOST, deg: f64)
   {
      self.view.heading += deg;
      self.view.clamp ();
      self.redo (pHost, false);
   }

   fn pan (&mut self, pHost: &HOST, fwd: f64, right: f64)
   {
      let d = 0.35 * self.view.range;
      let h = self.view.heading * DEG;
      let (de, dn) = (d * (fwd * h.sin () + right * h.cos ()), d * (fwd * h.cos () - right * h.sin ()));

      self.view.lat += dn / geo::R;
      self.view.lon += de / (geo::R * self.view.lat.cos ().max (0.05));
      self.view.clamp ();
      self.coords_label ();

      let far = geo::angle (self.view.lat, self.view.lon, self.current ().frame.lat, self.current ().frame.lon) > REFRAME;
      self.redo (pHost, far);
   }

   fn set_layer (&mut self, pHost: &HOST, i: usize)
   {
      if i < LAYERS.len () && i != self.layer
      {
         self.layer = i;
         self.new_gen (pHost, false);
      }
   }

   fn set_exag (&mut self, pHost: &HOST, i: usize)
   {
      if i < EXAG.len () && i != self.exag
      {
         self.exag = i;
         self.new_gen (pHost, false);
      }
   }

   fn set_detail (&mut self, pHost: &HOST, i: usize)
   {
      if i < DETAIL.len ()
      {
         self.detail = i;
         self.redo (pHost, false);
      }
   }

   fn toggle_buildings (&mut self, pHost: &HOST)
   {
      self.buildings = !self.buildings;
      self.redo (pHost, false);
   }

   fn toggle_photo (&mut self, pHost: &HOST)
   {
      if self.photo.is_none ()
      {
         return;
      }

      self.photo_on = !self.photo_on;

      if !self.photo_on
      {
         // Closed rather than hidden, so the host stops streaming.
         if let Some (n) = self.photo_node.take ()
         {
            pHost.Fabric ().Node_Close (n);
         }
      }

      self.panel_dirty = true;
   }

   fn on_key (&mut self, pHost: &HOST, nCode: u64)
   {
      let c = if (b'a' as u64..=b'z' as u64).contains (&nCode) { nCode - 32 } else { nCode };

      match c
      {
         0..=9 => { let i = ((c + 9) % 10) as usize; self.message.clear (); self.go (pHost, View::of (&PLACES[i])); }
         0x4D => self.set_layer (pHost, (self.layer + 1) % LAYERS.len ()),   // M
         0x42 => self.toggle_buildings (pHost),                               // B
         0x54 => self.set_exag (pHost, (self.exag + 1) % EXAG.len ()),       // T
         0x47 => self.set_detail (pHost, (self.detail + 1) % DETAIL.len ()), // G
         0x48 => { self.panel_on = !self.panel_on; self.panel_dirty = true; } // H
         0x50 => self.toggle_photo (pHost),                                      // P
         0x51 => self.turn (pHost, -22.5),                                    // Q
         0x45 => self.turn (pHost, 22.5),                                     // E
         0x3D | 0x2B => self.zoom (pHost, 0.6),                               // = +
         0x2D | 0x5F => self.zoom (pHost, 1.0 / 0.6),                         // - _
         0x4E => { self.view.heading = 0.0; self.redo (pHost, false); }      // N
         _ => {}
      }
   }

   fn on_click (&mut self, pHost: &HOST, sId: &str)
   {
      let (head, n) = match sId.rsplit_once ('-')
      {
         Some ((h, n)) => (h, n.parse::<usize> ().ok ()),
         None => (sId, None),
      };

      match (head, n)
      {
         ("place", Some (i)) if i < PLACES.len () => { self.message.clear (); self.go (pHost, View::of (&PLACES[i])); }
         ("layer", Some (i)) => self.set_layer (pHost, i),
         ("exag", Some (i)) => self.set_exag (pHost, i),
         ("detail", Some (i)) => self.set_detail (pHost, i),
         _ => match sId
         {
            "buildings" => self.toggle_buildings (pHost),
            "zoom-in" => self.zoom (pHost, 0.6),
            "zoom-out" => self.zoom (pHost, 1.0 / 0.6),
            "turn-left" => self.turn (pHost, -22.5),
            "turn-right" => self.turn (pHost, 22.5),
            "pan-fwd" => self.pan (pHost, 1.0, 0.0),
            "pan-back" => self.pan (pHost, -1.0, 0.0),
            "pan-left" => self.pan (pHost, 0.0, -1.0),
            "pan-right" => self.pan (pHost, 0.0, 1.0),
            "north" => { self.view.heading = 0.0; self.redo (pHost, false); }
            _ => {}
         },
      }
   }

   fn close (&mut self, pHost: &HOST)
   {
      self.net.close ();

      for t in self.tiles.values ()
      {
         if let Some (n) = t.node
         {
            pHost.Fabric ().Node_Close (n);
         }
      }

      for g in &self.gens
      {
         if let Some (n) = g.globe
         {
            pHost.Fabric ().Node_Close (n);
         }

         pHost.Fabric ().Node_Close (g.world);
      }

      if let Some (n) = self.photo_node.take ()
      {
         pHost.Fabric ().Node_Close (n);
      }

      if let Some (n) = self.panel.take ()
      {
         pHost.Fabric ().Node_Close (n);
      }
   }
}

// ---------- panel ----------

fn Load_Place (pHost: &HOST) -> PLACE
{
   let pData = pHost.Data ();
   let mut p = PLACE
   {
      aPosition: DEFAULT_PANEL_POSITION,
      aRotation: [0.0, 0.0, 0.0, 1.0],
      aScale: [1.0, 1.0, 1.0],
      aBound: DEFAULT_PANEL_BOUND,
      nWidth: 600,
      nHeight: 800,
      nDensity: 1,
      nScale: 1,
      nBillboard: 1,
   };

   let fill = |path: &str, out: &mut [f64]|
   {
      if let Some (s) = pData.Get (path)
      {
         let n = query::numbers (&s);

         if n.len () == out.len ()
         {
            out.copy_from_slice (&n);
         }
      }
   };

   fill ("Panel.Transform.Position", &mut p.aPosition);
   fill ("Panel.Transform.Rotation", &mut p.aRotation);
   fill ("Panel.Transform.Scale", &mut p.aScale);
   fill ("Panel.Bound.Max", &mut p.aBound);

   let int = |path: &str, d: u32| pData.Get (path).and_then (|s| settings::text (&s).parse::<f64> ().ok ()).map_or (d, |v| v.max (0.0) as u32);

   p.nWidth = int ("Panel.Properties.nWidth", p.nWidth);
   p.nHeight = int ("Panel.Properties.nHeight", p.nHeight);
   p.nDensity = int ("Panel.Properties.bDensity", p.nDensity);
   p.nScale = int ("Panel.Properties.bScale", p.nScale);
   p.nBillboard = int ("Panel.Properties.bBillboard", p.nBillboard);

   // Older fabrics stored width and height in Bound x and y, with z unused.
   if p.aBound[2] <= 0.0 && p.aBound[0] > 0.0 && p.aBound[1] > 0.0
   {
      p.aBound = [0.0, p.aBound[0], p.aBound[1]];
   }

   p
}

// Panel controls sit in the 32-byte properties region: u16 width, u16 height,
// u8 scale mode, u8 billboard, u8 density. sneeze 0.2.0 writes that region as
// two floats, so those integers go in through the float bits.
//
// The panel opens with a zero bound and gets its RML before it is shown:
// reloading RML on a panel that is already drawing crashes the host, so every
// change opens a new panel.
fn Open_Panel (pHost: &HOST, pRoot: NODE, p: &PLACE, sRml: &str) -> Option<NODE>
{
   let mut pObject = SNEEZE_ABI_MAPOBJECT::Panel ();
   let nRaster = (p.nWidth & 0xffff) | ((p.nHeight & 0xffff) << 16);
   let nMode = (p.nScale & 0xff) | ((p.nBillboard & 0xff) << 8) | ((p.nDensity & 0xff) << 16);

   pObject.Name ("Open Earth controls")
          .Parent (pRoot.Class (), pRoot.ObjectIx ())
          .Position (p.aPosition[0], p.aPosition[1], p.aPosition[2])
          .Rotation (p.aRotation[0], p.aRotation[1], p.aRotation[2], p.aRotation[3])
          .Scale_Axes (p.aScale[0], p.aScale[1], p.aScale[2])
          .Bound (0.0, 0.0, 0.0);
   pObject.Properties_Celestial (f32::from_bits (nRaster), f32::from_bits (nMode), 0, 0.0, 0.0);

   let pNode = pHost.Fabric ().Node_Open (&pObject);

   if !pNode.IsValid ()
   {
      return None;
   }

   pNode.Panel (sRml);
   Some (pNode)
}

// ---------- instance ----------

struct OPEN_EARTH;

impl INSTANCE for OPEN_EARTH
{
   fn Open (pHost: &HOST)
   {
      let sHref = pHost.Location ().Href ().to_string ();
      let start = settings::start (|p| pHost.Data ().Get (p), &sHref);
      let mut pRootObj = SNEEZE_ABI_MAPOBJECT::Root ();
      pRootObj.Name ("Open Earth");
      let root = pHost.Fabric ().Node_Root (&pRootObj);

      if !root.IsValid ()
      {
         pHost.Console ().Error ("open earth: root node was not created");
         return;
      }

      let photo_status = match &start.photo
      {
         Some ((Photo::Google, _)) => "Streaming Google Photorealistic 3D Tiles.".to_string (),
         Some ((Photo::Ion, _)) => "Asking Cesium ion for Google Photorealistic 3D Tiles…".to_string (),
         None => String::new (),
      };

      let mut earth = EARTH
      {
         fabric: pHost.Index (),
         root,
         gens: Vec::new (),
         gen_next: 1,
         tiles: HashMap::new (),
         want: Vec::new (),
         want_set: HashSet::new (),
         net: NET::default (),
         grids: HashMap::new (),
         solid: Rc::new (raster::solid ()),
         view: start.view,
         focus_h: 0.0,
         applied: None,
         layer: start.layer,
         exag: start.exag,
         detail: start.detail,
         buildings: start.buildings,
         lit: start.lit,
         cam_eye: None,
         cam_fwd: None,
         posed: None,
         max_tiles: start.max_tiles,
         max_buildings: start.max_buildings,
         dirty: true,
         settle_from: 0,
         settled: true,
         tick: 0,
         panel: None,
         place: Load_Place (pHost),
         panel_on: true,
         panel_dirty: true,
         panel_at: 0,
         panel_status: String::new (),
         message: String::new (),
         search: None,
         photo_on: start.photo.is_some (),
         photo_url: match &start.photo { Some ((Photo::Google, k)) => Some (settings::with_lit (settings::google_url (k), start.lit)), _ => None },
         ion: match &start.photo { Some ((Photo::Ion, k)) => Some (settings::ion_url (k)), _ => None },
         photo: start.photo,
         photo_status,
         photo_node: None,
      };

      if let Some (q) = start.search
      {
         earth.message = format! ("Searching for “{q}”…");
         earth.search = Some ((q.clone (), settings::photon_url (&q)));
      }

      earth.new_gen (pHost, true);

      if start.place_url
      {
         let (eye, fwd) = earth.current ().frame.place_eye (earth.view.lat, earth.view.lon, 0.0, earth.view.heading, earth.view.range, start.camera);
         let q = quat_from_forward (fwd);

         if viewport_write (earth.fabric, kSNEEZE_ABI_METHOD_VIEWPORT_POSITION_SET, &eye)
            && viewport_write (earth.fabric, kSNEEZE_ABI_METHOD_VIEWPORT_ROTATION_SET, &q)
         {
            earth.cam_eye = Some (eye);
            earth.cam_fwd = Some (fwd);
            earth.posed = Some (eye);
         }
      }

      pHost.Console ().Info (&format! (
         "open earth: {} ({:.5}, {:.5}) range {:.0} m, {} imagery, WASD moves and reloads imagery, keys 1-0 places, M imagery, B buildings, T terrain, G detail, Q/E turn, +/- zoom, N north, H panel",
         earth.view.label, earth.view.lat / DEG, earth.view.lon / DEG, earth.view.range, LAYERS[earth.layer].name
      ));

      let twFabric = earth.fabric;

      if let Some (i) = Earths ().iter ().position (|p| p.fabric == twFabric)
      {
         let mut old = Earths ().remove (i);
         old.close (pHost);
      }

      Earths ().push (earth);

      if pHost.Timer ().Interval (TICK_MS, eSNEEZE_ABI_TIMER_UNIT::kSNEEZE_ABI_TIMER_UNIT_MS, 0) == 0
      {
         pHost.Console ().Error ("open earth: timer was not armed");
      }
   }

   fn Request (pHost: &HOST, pRequest: REQUEST, bSuccess: bool)
   {
      let id = pRequest.Index ();
      let nStatus = if bSuccess { pRequest.Status () } else { 0 };
      let aBody = if nStatus == 200 { pRequest.Body () } else { Vec::new () };

      pRequest.Close ();

      if let Some (e) = Find (pHost.Index ())
      {
         let tick = e.tick;
         e.net.take (id, nStatus, aBody, tick);
      }
   }

   fn Timer (pHost: &HOST, _twTimerIx: u64, _qwParam: u64)
   {
      if let Some (e) = Find (pHost.Index ())
      {
         e.step (pHost);
      }
   }

   fn Close (pHost: &HOST)
   {
      let twFabric = pHost.Index ();

      if let Some (i) = Earths ().iter ().position (|p| p.fabric == twFabric)
      {
         let mut e = Earths ().remove (i);
         e.close (pHost);
      }
   }
}

// Viewport notifies: a key (method 60: header, fabric, code) or a panel click
// (method 5: header, fabric, id length, UTF-8 id).
enum INPUT
{
   Key (&'static HOST, u64),
   Click (&'static HOST, String),
}

fn Input (nOffset: i32, nSize: i32) -> Option<INPUT>
{
   if nOffset == 0 || nSize < 24
   {
      return None;
   }

   let aByte = unsafe { core::slice::from_raw_parts (nOffset as u32 as *const u8, nSize as usize) };
   let wType = u16::from_le_bytes ([aByte[0], aByte[1]]);
   let wMethod = u16::from_le_bytes ([aByte[2], aByte[3]]);

   if wType != TYPE_VIEWPORT
   {
      return None;
   }

   let twFabric = u64::from_le_bytes (aByte[8..16].try_into ().ok ()?);
   let qwValue = u64::from_le_bytes (aByte[16..24].try_into ().ok ()?);
   let pHost = Host_Find (twFabric)?;

   match wMethod
   {
      METHOD_KEY => Some (INPUT::Key (pHost, qwValue)),
      METHOD_CLICK =>
      {
         let nLen = qwValue as usize;

         if nLen > 128 || 24 + nLen > aByte.len ()
         {
            return None;
         }

         Some (INPUT::Click (pHost, core::str::from_utf8 (&aByte[24..24 + nLen]).ok ()?.to_string ()))
      }
      _ => None,
   }
}

#[no_mangle]
pub extern "C" fn Init ()
{
   <OPEN_EARTH as INSTANCE>::Init ();
}

#[no_mangle]
pub extern "C" fn Open (twFabricIx: u64, nOffset: i32, nSize: i32)
{
   Snapshot_Load (SNAPSHOT::From_Raw (nOffset, nSize));
   <OPEN_EARTH as INSTANCE>::Open (Host_Acquire (twFabricIx));
}

#[no_mangle]
pub extern "C" fn Close (twFabricIx: u64)
{
   if let Some (pHost) = Host_Find (twFabricIx)
   {
      <OPEN_EARTH as INSTANCE>::Close (pHost);
   }

   Host_Release (twFabricIx);
}

#[no_mangle]
pub extern "C" fn Shutdown ()
{
   <OPEN_EARTH as INSTANCE>::Shutdown ();
}

#[no_mangle]
pub extern "C" fn Alloc (nSize: i32) -> i32
{
   sneeze::Alloc (nSize)
}

#[no_mangle]
pub extern "C" fn Free (nOffset: i32, nSize: i32)
{
   sneeze::Free (nOffset, nSize);
}

#[no_mangle]
pub extern "C" fn Notify (nOffset: i32, nSize: i32) -> i64
{
   match Input (nOffset, nSize)
   {
      Some (INPUT::Key (pHost, nCode)) =>
      {
         if let Some (e) = Find (pHost.Index ()) { e.on_key (pHost, nCode); }
         return 0;
      }
      Some (INPUT::Click (pHost, sId)) =>
      {
         if let Some (e) = Find (pHost.Index ()) { e.on_click (pHost, &sId); }
         return 0;
      }
      None => {}
   }

   match Event_Parse (nOffset, nSize)
   {
      EVENT::Timer { pHost, twTimerIx, qwParam } =>
         <OPEN_EARTH as INSTANCE>::Timer (pHost, twTimerIx, qwParam),

      EVENT::Request { pHost, pRequest, bSuccess } =>
         <OPEN_EARTH as INSTANCE>::Request (pHost, pRequest, bSuccess),

      EVENT::Socket_Opened { pHost, pSocket } =>
         <OPEN_EARTH as INSTANCE>::Socket_Opened (pHost, pSocket),

      EVENT::Socket_Received { pHost, pSocket, bBinary, nSize } =>
         <OPEN_EARTH as INSTANCE>::Socket_Received (pHost, pSocket, bBinary, nSize),

      EVENT::Socket_Failed { pHost, pSocket } =>
         <OPEN_EARTH as INSTANCE>::Socket_Failed (pHost, pSocket),

      EVENT::Socket_Closed { pHost, pSocket, wCode, bClean } =>
         <OPEN_EARTH as INSTANCE>::Socket_Closed (pHost, pSocket, wCode, bClean),

      EVENT::Unknown => {}
   }

   0
}
