//! `MapData`: read-only map data for drawing and picking.

use crate::geometry::{median_nearest, shapes_path_for, MapGeometry, ShapesDef, P};
use engine::map::{Map, TerritoryId};
use godot::prelude::*;
use std::path::Path;

/// A loaded map. Build with `MapData.load(map_path, shapes_path)`; check `is_ok()` and
/// `get_error()`. Ids are the engine's: territories `0..territory_count()`, regions and seas
/// likewise. Out-of-range ids return empty values rather than erroring.
#[derive(GodotClass)]
#[class(base = RefCounted, init)]
pub struct MapData {
    map: Option<Map>,
    geom: Option<MapGeometry>,
    error: String,
    shapes_path: String,
}

fn v2(p: P) -> Vector2 {
    Vector2::new(p[0], p[1])
}

fn pairs<T: Copy + Into<i32>>(edges: &[[T; 2]]) -> Array<Vector2i> {
    let mut a = Array::new();
    for &[x, y] in edges {
        a.push(Vector2i::new(x.into(), y.into()));
    }
    a
}

fn ids<T: Copy + Into<i32>>(v: &[T]) -> PackedInt32Array {
    v.iter().map(|&x| x.into()).collect()
}

fn polylines(lines: &[Vec<P>]) -> Array<PackedVector2Array> {
    let mut a = Array::new();
    for l in lines {
        let pv: PackedVector2Array = l.iter().map(|&p| v2(p)).collect();
        a.push(&pv);
    }
    a
}

impl MapData {
    fn load_inner(map_path: &str, shapes_path: &str) -> Result<(Map, Option<MapGeometry>, String), String> {
        let map = Map::load(Path::new(map_path)).map_err(|e| format!("{map_path}: {e}"))?;
        let shapes_path = if shapes_path.is_empty() {
            shapes_path_for(map_path).filter(|p| Path::new(p).is_file()).unwrap_or_default()
        } else {
            shapes_path.to_string()
        };
        if shapes_path.is_empty() {
            return Ok((map, None, shapes_path));
        }
        let text = std::fs::read_to_string(&shapes_path).map_err(|e| format!("{shapes_path}: {e}"))?;
        let shapes: ShapesDef = serde_json::from_str(&text).map_err(|e| format!("{shapes_path}: {e}"))?;
        let geom = MapGeometry::build(&map, &shapes);
        Ok((map, Some(geom), shapes_path))
    }

    fn tid(&self, t: i32) -> Option<TerritoryId> {
        let m = self.map.as_ref()?;
        (t >= 0 && (t as usize) < m.num_territories()).then_some(t as TerritoryId)
    }
    fn rid(&self, r: i32) -> Option<u16> {
        let m = self.map.as_ref()?;
        (r >= 0 && (r as usize) < m.num_regions()).then_some(r as u16)
    }
    fn sid(&self, z: i32) -> Option<u16> {
        let m = self.map.as_ref()?;
        (z >= 0 && (z as usize) < m.num_seas()).then_some(z as u16)
    }
    fn tgeom(&self, t: i32) -> Option<&crate::geometry::TerritoryGeom> {
        let t = self.tid(t)?;
        self.geom.as_ref()?.territories[t as usize].as_ref()
    }
}

#[godot_api]
impl MapData {
    /// Load a map JSON and its shapes file. An empty `shapes_path` uses `<map>.shapes.json`
    /// when that file exists. Paths are filesystem paths (globalize `res://` ones first).
    #[func]
    fn load(map_path: GString, shapes_path: GString) -> Gd<MapData> {
        let r = std::panic::catch_unwind(|| Self::load_inner(&map_path.to_string(), &shapes_path.to_string()));
        let mut md = MapData { map: None, geom: None, error: String::new(), shapes_path: String::new() };
        match r {
            Ok(Ok((map, geom, sp))) => {
                md.map = Some(map);
                md.geom = geom;
                md.shapes_path = sp;
            }
            Ok(Err(e)) => md.error = e,
            Err(_) => md.error = format!("{map_path}: panic while loading"),
        }
        Gd::from_object(md)
    }

    /// Map JSON files in `dir` (not shapes files), sorted, as full paths.
    #[func]
    fn list_maps(dir: GString) -> PackedStringArray {
        let dir = dir.to_string();
        let mut v: Vec<String> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                        n.ends_with(".json") && !n.ends_with(".shapes.json")
                    })
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v.iter().map(|s| GString::from(s.as_str())).collect()
    }

    #[func]
    fn is_ok(&self) -> bool {
        self.map.is_some()
    }
    #[func]
    fn get_error(&self) -> GString {
        GString::from(self.error.as_str())
    }
    /// Data checks from the shapes analysis (id or size mismatch, missing shapes).
    #[func]
    fn get_warnings(&self) -> PackedStringArray {
        self.geom.iter().flat_map(|g| g.warnings.iter()).map(|s| GString::from(s.as_str())).collect()
    }
    #[func]
    fn get_id(&self) -> GString {
        self.map.as_ref().map(|m| GString::from(m.def.id.as_str())).unwrap_or_default()
    }
    #[func]
    fn get_name(&self) -> GString {
        self.map.as_ref().map(|m| GString::from(m.def.name.as_str())).unwrap_or_default()
    }
    /// Map extent in map units (the shapes and label points share this space).
    #[func]
    fn get_size(&self) -> Vector2 {
        self.map.as_ref().map(|m| Vector2::new(m.def.width, m.def.height)).unwrap_or_default()
    }
    #[func]
    fn has_shapes(&self) -> bool {
        self.geom.is_some()
    }
    #[func]
    fn get_shapes_path(&self) -> GString {
        GString::from(self.shapes_path.as_str())
    }
    /// Node radius in map units, as the web viewer sizes its badges.
    #[func]
    fn node_radius(&self) -> f32 {
        let Some(m) = &self.map else { return 10.0 };
        if self.geom.is_some() {
            let pts: Vec<P> = m.def.territories.iter().map(|t| [t.x, t.y]).collect();
            (median_nearest(&pts) * 0.32).clamp(6.0, 20.0)
        } else {
            let n = m.num_territories().max(1) as f32;
            ((m.def.width * m.def.height / n).sqrt() / 6.5).clamp(10.0, 26.0)
        }
    }

    // --- Territories ---

    #[func]
    fn territory_count(&self) -> i32 {
        self.map.as_ref().map_or(0, |m| m.num_territories() as i32)
    }
    #[func]
    fn territory_name(&self, t: i32) -> GString {
        self.tid(t).map(|t| GString::from(self.map.as_ref().unwrap().territory_name(t))).unwrap_or_default()
    }
    #[func]
    fn territory_region(&self, t: i32) -> i32 {
        self.tid(t).map_or(-1, |t| self.map.as_ref().unwrap().region_of(t) as i32)
    }
    /// The label point (the map's `x, y`, placed inside the shape by the map builder).
    #[func]
    fn territory_label_point(&self, t: i32) -> Vector2 {
        self.tid(t)
            .map(|t| {
                let d = &self.map.as_ref().unwrap().def.territories[t as usize];
                Vector2::new(d.x, d.y)
            })
            .unwrap_or_default()
    }
    #[func]
    fn territory_neighbours(&self, t: i32) -> PackedInt32Array {
        self.tid(t).map(|t| ids(self.map.as_ref().unwrap().neighbours(t))).unwrap_or_default()
    }
    /// Seas next to the territory (naval maps).
    #[func]
    fn territory_seas(&self, t: i32) -> PackedInt32Array {
        self.tid(t).map(|t| ids(self.map.as_ref().unwrap().coast_seas(t))).unwrap_or_default()
    }
    /// All land adjacency pairs.
    #[func]
    fn adjacency(&self) -> Array<Vector2i> {
        self.map.as_ref().map(|m| pairs(&m.def.adjacency)).unwrap_or_default()
    }
    /// Adjacency pairs whose shapes touch (empty without shapes).
    #[func]
    fn land_edges(&self) -> Array<Vector2i> {
        self.geom.as_ref().map(|g| pairs(&g.land_edges)).unwrap_or_default()
    }
    /// Adjacency pairs whose shapes don't touch: crossings over water, drawn as dashed lines.
    #[func]
    fn sea_lanes(&self) -> Array<Vector2i> {
        self.geom.as_ref().map(|g| pairs(&g.sea_lanes)).unwrap_or_default()
    }

    // --- Shapes ---

    /// Every ring of the territory (outer rings and holes), for outlines.
    #[func]
    fn territory_rings(&self, t: i32) -> Array<PackedVector2Array> {
        self.tgeom(t).map(|g| polylines(&g.rings)).unwrap_or_default()
    }
    /// Filled pieces: one per outer ring, with its holes cut out.
    #[func]
    fn territory_piece_count(&self, t: i32) -> i32 {
        self.tgeom(t).map_or(0, |g| g.pieces.len() as i32)
    }
    /// A piece's points: the outer ring, then its holes.
    #[func]
    fn territory_piece_points(&self, t: i32, k: i32) -> PackedVector2Array {
        self.tgeom(t)
            .and_then(|g| g.pieces.get(k.max(0) as usize).filter(|_| k >= 0))
            .map(|p| p.points.iter().map(|&q| v2(q)).collect())
            .unwrap_or_default()
    }
    /// A piece's triangles, three indices into its points each.
    #[func]
    fn territory_piece_triangles(&self, t: i32, k: i32) -> PackedInt32Array {
        self.tgeom(t)
            .and_then(|g| g.pieces.get(k.max(0) as usize).filter(|_| k >= 0))
            .map(|p| p.triangles.iter().map(|&i| i as i32).collect())
            .unwrap_or_default()
    }
    #[func]
    fn territory_bbox(&self, t: i32) -> Rect2 {
        self.tgeom(t)
            .map(|g| Rect2::new(Vector2::new(g.bbox[0], g.bbox[1]), Vector2::new(g.bbox[2] - g.bbox[0], g.bbox[3] - g.bbox[1])))
            .unwrap_or_default()
    }
    /// Polylines along borders between regions.
    #[func]
    fn region_border_lines(&self) -> Array<PackedVector2Array> {
        self.geom.as_ref().map(|g| polylines(&g.region_borders)).unwrap_or_default()
    }
    /// Polylines along coastlines (edges with one territory only).
    #[func]
    fn coast_lines(&self) -> Array<PackedVector2Array> {
        self.geom.as_ref().map(|g| polylines(&g.coasts)).unwrap_or_default()
    }

    /// The territory at a map position, or -1. With shapes: the shape containing it (even-odd).
    /// Without: the nearest label point within `node_radius() * 1.2`.
    #[func]
    fn territory_at(&self, pos: Vector2) -> i32 {
        let Some(m) = &self.map else { return -1 };
        if let Some(g) = &self.geom {
            return g.territory_at([pos.x, pos.y]).map_or(-1, |t| t as i32);
        }
        let r = self.node_radius() * 1.2;
        m.def
            .territories
            .iter()
            .map(|t| (t.id, (t.x - pos.x).hypot(t.y - pos.y)))
            .filter(|&(_, d)| d <= r)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(-1, |(id, _)| id as i32)
    }
    /// The sea zone whose marker is within `radius` of a map position, or -1.
    #[func]
    fn sea_at(&self, pos: Vector2, radius: f32) -> i32 {
        let Some(m) = &self.map else { return -1 };
        m.def
            .seas
            .iter()
            .map(|z| (z.id, (z.x - pos.x).hypot(z.y - pos.y)))
            .filter(|&(_, d)| d <= radius)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(-1, |(id, _)| id as i32)
    }

    // --- Regions ---

    #[func]
    fn region_count(&self) -> i32 {
        self.map.as_ref().map_or(0, |m| m.num_regions() as i32)
    }
    #[func]
    fn region_name(&self, r: i32) -> GString {
        self.rid(r).map(|r| GString::from(self.map.as_ref().unwrap().def.regions[r as usize].name.as_str())).unwrap_or_default()
    }
    #[func]
    fn region_bonus(&self, r: i32) -> i32 {
        self.rid(r).map_or(0, |r| self.map.as_ref().unwrap().region_bonus(r) as i32)
    }
    #[func]
    fn region_members(&self, r: i32) -> PackedInt32Array {
        self.rid(r).map(|r| ids(self.map.as_ref().unwrap().region_members(r))).unwrap_or_default()
    }

    // --- Seas (naval maps; empty otherwise) ---

    #[func]
    fn sea_count(&self) -> i32 {
        self.map.as_ref().map_or(0, |m| m.num_seas() as i32)
    }
    #[func]
    fn sea_name(&self, z: i32) -> GString {
        self.sid(z).map(|z| GString::from(self.map.as_ref().unwrap().sea_name(z))).unwrap_or_default()
    }
    #[func]
    fn sea_position(&self, z: i32) -> Vector2 {
        self.sid(z)
            .map(|z| {
                let d = &self.map.as_ref().unwrap().def.seas[z as usize];
                Vector2::new(d.x, d.y)
            })
            .unwrap_or_default()
    }
    #[func]
    fn sea_neighbours(&self, z: i32) -> PackedInt32Array {
        self.sid(z).map(|z| ids(self.map.as_ref().unwrap().sea_neighbours(z))).unwrap_or_default()
    }
    #[func]
    fn sea_coasts(&self, z: i32) -> PackedInt32Array {
        self.sid(z).map(|z| ids(self.map.as_ref().unwrap().sea_coasts(z))).unwrap_or_default()
    }
    /// Coast links `[territory, sea]`.
    #[func]
    fn coasts(&self) -> Array<Vector2i> {
        self.map.as_ref().map(|m| pairs(&m.def.coasts)).unwrap_or_default()
    }
    /// Sea zone shape (maps with shapes and seas): the sea's Voronoi cell, convex; land is
    /// drawn over it. Empty without one.
    #[func]
    fn sea_cell(&self, z: i32) -> PackedVector2Array {
        let Some(z) = self.sid(z) else { return PackedVector2Array::new() };
        self.geom
            .as_ref()
            .and_then(|g| g.sea_cells.get(z as usize))
            .map(|c| c.iter().map(|&p| v2(p)).collect())
            .unwrap_or_default()
    }
    /// Do the seas have shapes (cells)?
    #[func]
    fn has_sea_cells(&self) -> bool {
        self.geom.as_ref().is_some_and(|g| !g.sea_cells.is_empty())
    }
    /// Sea links `[sea, sea]` whose cells don't touch (drawn as hints).
    #[func]
    fn sea_hint_links(&self) -> Array<Vector2i> {
        self.geom.as_ref().map(|g| pairs(&g.sea_hints)).unwrap_or_default()
    }
    /// Coast links `[territory, sea]` whose territory doesn't reach the sea's cell.
    #[func]
    fn coast_hint_links(&self) -> Array<Vector2i> {
        self.geom.as_ref().map(|g| pairs(&g.coast_hints)).unwrap_or_default()
    }
    /// The sea whose shape holds a map position (water only), or -1.
    #[func]
    fn sea_cell_at(&self, pos: Vector2) -> i32 {
        self.geom.as_ref().and_then(|g| g.sea_cell_at([pos.x, pos.y])).map_or(-1, |z| z as i32)
    }
    /// Sea-to-sea links `[sea, sea]`.
    #[func]
    fn sea_adjacency(&self) -> Array<Vector2i> {
        self.map.as_ref().map(|m| pairs(&m.def.sea_adjacency)).unwrap_or_default()
    }
}
