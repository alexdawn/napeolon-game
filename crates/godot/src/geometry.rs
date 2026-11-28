//! Pure geometry for the optional shapes file (`docs/log-format.md`, "Optional shapes file"):
//! the same analysis `viewer/js/shapes.js` does, plus triangulation and hit testing. No Godot
//! types here, so `cargo test -p strategy-godot` can check it without an engine.
//!
//! Fill rule: each territory's rings are filled even-odd, as the viewer's SVG does. A ring
//! inside an odd number of the territory's other rings is a hole (a lake, or an enclave that
//! belongs to another territory).

use engine::map::{Map, TerritoryId};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

pub type P = [f32; 2];

#[derive(Debug, Clone, Deserialize)]
pub struct ShapesDef {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
    pub territories: Vec<ShapeDef>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ShapeDef {
    pub id: TerritoryId,
    #[serde(default)]
    pub paths: Vec<Vec<P>>,
}

/// One filled piece of a territory: an outer ring with its holes, triangulated.
#[derive(Debug, Clone, Default)]
pub struct Piece {
    /// Outer ring then each hole, concatenated (the triangles index into this).
    pub points: Vec<P>,
    /// Start offsets of the holes in `points`.
    pub hole_starts: Vec<usize>,
    pub triangles: Vec<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct TerritoryGeom {
    /// Every ring with 3+ points, in file order (for outlines and hit tests).
    pub rings: Vec<Vec<P>>,
    pub pieces: Vec<Piece>,
    /// min x, min y, max x, max y.
    pub bbox: [f32; 4],
}

#[derive(Debug, Clone, Default)]
pub struct MapGeometry {
    /// Indexed by territory id; `None` when the shapes file has no rings for it.
    pub territories: Vec<Option<TerritoryGeom>>,
    /// Polylines along borders between territories of different regions.
    pub region_borders: Vec<Vec<P>>,
    /// Polylines along edges that belong to one territory only (coastlines).
    pub coasts: Vec<Vec<P>>,
    /// Adjacency pairs whose shapes share a vertex (land borders) and those that don't (sea lanes).
    pub land_edges: Vec<[TerritoryId; 2]>,
    pub sea_lanes: Vec<[TerritoryId; 2]>,
    pub missing: Vec<TerritoryId>,
    pub warnings: Vec<String>,
}

/// Vertex key at the format's 0.1 precision (as `shapes.js` does).
fn key(p: P) -> (i32, i32) {
    ((p[0] * 10.0).round() as i32, (p[1] * 10.0).round() as i32)
}

/// Even-odd point in ring test.
pub fn point_in_ring(p: P, ring: &[P]) -> bool {
    let (x, y) = (p[0], p[1]);
    let mut inside = false;
    let n = ring.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (ring[i][0], ring[i][1]);
        let (xj, yj) = (ring[j][0], ring[j][1]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Group rings into outer rings with holes, by containment depth, and triangulate each group.
pub fn pieces_for(rings: &[Vec<P>]) -> Vec<Piece> {
    let n = rings.len();
    // containers[i]: the rings that contain ring i (tested with its first vertex).
    let containers: Vec<Vec<usize>> =
        (0..n).map(|i| (0..n).filter(|&j| j != i && point_in_ring(rings[i][0], &rings[j])).collect()).collect();
    let depth: Vec<usize> = containers.iter().map(Vec::len).collect();
    let mut holes_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        if depth[i] % 2 == 1 {
            // Parent: the deepest container, which has depth one less.
            if let Some(&parent) = containers[i].iter().max_by_key(|&&j| depth[j]) {
                holes_of[parent].push(i);
            }
        }
    }
    let mut ec = earcut::Earcut::new();
    let mut out = Vec::new();
    for i in (0..n).filter(|&i| depth[i] % 2 == 0) {
        let mut piece = Piece { points: rings[i].clone(), ..Default::default() };
        for &h in &holes_of[i] {
            piece.hole_starts.push(piece.points.len());
            piece.points.extend_from_slice(&rings[h]);
        }
        let pts: Vec<[f64; 2]> = piece.points.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        let holes: Vec<u32> = piece.hole_starts.iter().map(|&s| s as u32).collect();
        ec.earcut(pts, &holes, &mut piece.triangles);
        out.push(piece);
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum EdgeClass {
    Coast,
    Region,
    Skip,
}

impl MapGeometry {
    pub fn build(map: &Map, shapes: &ShapesDef) -> MapGeometry {
        let def = &map.def;
        let n = map.num_territories();
        let mut g = MapGeometry { territories: vec![None; n], ..Default::default() };
        if let Some(id) = &shapes.id {
            if id != &def.id {
                g.warnings.push(format!("shapes id \"{id}\" differs from map id \"{}\"", def.id));
            }
        }
        if let (Some(w), Some(h)) = (shapes.width, shapes.height) {
            if w != def.width || h != def.height {
                g.warnings.push(format!("shapes size {w}x{h} differs from map size {}x{}", def.width, def.height));
            }
        }
        for s in &shapes.territories {
            if s.id as usize >= n {
                g.warnings.push(format!("shape for unknown territory id {} ignored", s.id));
                continue;
            }
            let rings: Vec<Vec<P>> = s.paths.iter().filter(|r| r.len() >= 3).cloned().collect();
            if rings.is_empty() {
                continue;
            }
            let mut b = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
            for p in rings.iter().flatten() {
                b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
            }
            let pieces = pieces_for(&rings);
            g.territories[s.id as usize] = Some(TerritoryGeom { rings, pieces, bbox: b });
        }
        g.missing = (0..n as TerritoryId).filter(|&t| g.territories[t as usize].is_none()).collect();
        if !g.missing.is_empty() {
            g.warnings.push(format!("{} territories have no shape", g.missing.len()));
        }

        // Vertex -> territories and edge -> territories.
        let mut vertex_owners: HashMap<(i32, i32), Vec<TerritoryId>> = HashMap::new();
        let mut edge_owners: HashMap<((i32, i32), (i32, i32)), Vec<TerritoryId>> = HashMap::new();
        let ekey = |a: (i32, i32), b: (i32, i32)| if a < b { (a, b) } else { (b, a) };
        for (id, tg) in g.territories.iter().enumerate() {
            let Some(tg) = tg else { continue };
            let id = id as TerritoryId;
            for r in &tg.rings {
                for i in 0..r.len() {
                    let k = key(r[i]);
                    let k2 = key(r[(i + 1) % r.len()]);
                    let v = vertex_owners.entry(k).or_default();
                    if !v.contains(&id) {
                        v.push(id);
                    }
                    let e = edge_owners.entry(ekey(k, k2)).or_default();
                    if !e.contains(&id) {
                        e.push(id);
                    }
                }
            }
        }
        let mut touching: HashSet<(TerritoryId, TerritoryId)> = HashSet::new();
        for v in vertex_owners.values() {
            for i in 0..v.len() {
                for j in i + 1..v.len() {
                    touching.insert((v[i].min(v[j]), v[i].max(v[j])));
                }
            }
        }
        for &[a, b] in &def.adjacency {
            if g.territories[a as usize].is_none() || g.territories[b as usize].is_none() {
                continue;
            }
            if touching.contains(&(a.min(b), a.max(b))) {
                g.land_edges.push([a, b]);
            } else {
                g.sea_lanes.push([a, b]);
            }
        }

        // Border runs: walk each ring, emitting runs of region-border or coast edges. A shared
        // edge is emitted once, from its lowest-id owner.
        for (id, tg) in g.territories.iter().enumerate() {
            let Some(tg) = tg else { continue };
            let id = id as TerritoryId;
            let region = map.region_of(id);
            for r in &tg.rings {
                let n = r.len();
                let cls: Vec<EdgeClass> = (0..n)
                    .map(|i| {
                        let owners = &edge_owners[&ekey(key(r[i]), key(r[(i + 1) % n]))];
                        if owners.len() == 1 {
                            EdgeClass::Coast
                        } else if owners.iter().any(|&o| o < id) {
                            EdgeClass::Skip
                        } else if owners.iter().any(|&o| o != id && map.region_of(o) != region) {
                            EdgeClass::Region
                        } else {
                            EdgeClass::Skip
                        }
                    })
                    .collect();
                let start = (0..n).find(|&i| cls[i] != cls[(i + n - 1) % n]).unwrap_or(0);
                let mut cur = EdgeClass::Skip;
                let mut line: Vec<P> = Vec::new();
                let flush = |cur: EdgeClass, line: &mut Vec<P>, g_rb: &mut Vec<Vec<P>>, g_c: &mut Vec<Vec<P>>| {
                    if line.len() >= 2 {
                        match cur {
                            EdgeClass::Coast => g_c.push(std::mem::take(line)),
                            EdgeClass::Region => g_rb.push(std::mem::take(line)),
                            EdgeClass::Skip => {}
                        }
                    }
                    line.clear();
                };
                for j in 0..n {
                    let i = (start + j) % n;
                    let c = cls[i];
                    if c != cur {
                        flush(cur, &mut line, &mut g.region_borders, &mut g.coasts);
                        cur = c;
                        if c != EdgeClass::Skip {
                            line.push(r[i]);
                        }
                    }
                    if c != EdgeClass::Skip {
                        line.push(r[(i + 1) % n]);
                    }
                }
                flush(cur, &mut line, &mut g.region_borders, &mut g.coasts);
            }
        }
        g
    }

    /// The territory whose shape contains `p` (even-odd over its rings), if any.
    pub fn territory_at(&self, p: P) -> Option<TerritoryId> {
        for (id, tg) in self.territories.iter().enumerate() {
            let Some(tg) = tg else { continue };
            let b = tg.bbox;
            if p[0] < b[0] || p[0] > b[2] || p[1] < b[1] || p[1] > b[3] {
                continue;
            }
            let crossings = tg.rings.iter().filter(|r| point_in_ring(p, r)).count();
            if crossings % 2 == 1 {
                return Some(id as TerritoryId);
            }
        }
        None
    }
}

/// Median distance from each point to its nearest neighbour (`shapes.js` `medianNearest`).
pub fn median_nearest(points: &[P]) -> f32 {
    if points.len() < 2 {
        return 100.0;
    }
    let mut d: Vec<f32> = points
        .iter()
        .enumerate()
        .map(|(i, p)| {
            points
                .iter()
                .enumerate()
                .filter(|&(j, _)| j != i)
                .map(|(_, q)| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt())
                .fold(f32::INFINITY, f32::min)
        })
        .collect();
    d.sort_by(|a, b| a.total_cmp(b));
    d[d.len() / 2]
}

/// Shapes file next to a map: `maps/us-states.json` -> `maps/us-states.shapes.json`.
pub fn shapes_path_for(map_path: &str) -> Option<String> {
    if map_path.ends_with(".shapes.json") {
        return None;
    }
    Some(match map_path.strip_suffix(".json") {
        Some(stem) => format!("{stem}.shapes.json"),
        None => format!("{map_path}.shapes.json"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::map::{MapDef, RegionDef, TerritoryDef};

    fn sq(x: f32, y: f32, s: f32) -> Vec<P> {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
    }

    /// Two squares side by side in different regions, the left one with a lake.
    fn two() -> (Map, ShapesDef) {
        let def = MapDef {
            id: "t".into(),
            name: "t".into(),
            width: 30.0,
            height: 10.0,
            regions: vec![RegionDef { id: 0, name: "a".into(), bonus: 1 }, RegionDef { id: 1, name: "b".into(), bonus: 1 }],
            territories: (0..2)
                .map(|i| TerritoryDef { id: i, name: format!("t{i}"), region: i, x: 0.0, y: 0.0, forage: None })
                .collect(),
            adjacency: vec![[0, 1]],
            seas: vec![],
            coasts: vec![],
            sea_adjacency: vec![],
            scenarios: Default::default(),
        };
        let shapes = ShapesDef {
            id: Some("t".into()),
            width: Some(30.0),
            height: Some(10.0),
            territories: vec![
                ShapeDef { id: 0, paths: vec![sq(0.0, 0.0, 10.0), sq(3.0, 3.0, 4.0)] },
                ShapeDef { id: 1, paths: vec![sq(10.0, 0.0, 10.0)] },
            ],
        };
        (Map::new(def).unwrap(), shapes)
    }

    #[test]
    fn holes_are_cut_and_hit_test_is_even_odd() {
        let (m, s) = two();
        let g = MapGeometry::build(&m, &s);
        let t0 = g.territories[0].as_ref().unwrap();
        assert_eq!(t0.pieces.len(), 1, "the lake joins its outer ring");
        assert_eq!(t0.pieces[0].hole_starts, vec![4]);
        // An 8-point ring with one hole triangulates into 8 triangles.
        assert_eq!(t0.pieces[0].triangles.len(), 8 * 3);
        assert_eq!(g.territory_at([1.0, 1.0]), Some(0));
        assert_eq!(g.territory_at([5.0, 5.0]), None, "inside the lake");
        assert_eq!(g.territory_at([15.0, 5.0]), Some(1));
        assert_eq!(g.territory_at([25.0, 5.0]), None);
        assert!(g.warnings.is_empty(), "{:?}", g.warnings);
    }

    #[test]
    fn borders_and_edges() {
        let (m, s) = two();
        let g = MapGeometry::build(&m, &s);
        assert_eq!(g.land_edges, vec![[0, 1]]);
        assert!(g.sea_lanes.is_empty());
        // The shared edge x=10 is one region border; the rest is coast (outer runs plus the lake).
        assert_eq!(g.region_borders.len(), 1);
        assert_eq!(g.region_borders[0], vec![[10.0, 0.0], [10.0, 10.0]]);
        let coast_len: usize = g.coasts.iter().map(|l| l.len() - 1).sum();
        assert_eq!(coast_len, 3 + 4 + 3, "3 outer edges each, 4 lake edges");
    }

    #[test]
    fn island_pieces_and_paths() {
        let p = pieces_for(&[sq(0.0, 0.0, 1.0), sq(5.0, 5.0, 1.0)]);
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|x| x.hole_starts.is_empty() && x.triangles.len() == 6));
        // An island inside a lake is its own piece again (depth 2).
        let p = pieces_for(&[sq(0.0, 0.0, 10.0), sq(2.0, 2.0, 6.0), sq(4.0, 4.0, 2.0)]);
        assert_eq!(p.len(), 2);
        assert_eq!(shapes_path_for("maps/a.json").as_deref(), Some("maps/a.shapes.json"));
        assert_eq!(shapes_path_for("maps/a.shapes.json"), None);
    }

    fn area(r: &[P]) -> f64 {
        let n = r.len();
        (0..n).map(|i| (r[i][0] as f64) * (r[(i + 1) % n][1] as f64) - (r[(i + 1) % n][0] as f64) * (r[i][1] as f64)).sum::<f64>().abs() / 2.0
    }

    /// Every shaped map in maps/: no warnings, triangles cover the even-odd area, and each label
    /// point hits its own territory.
    #[test]
    fn real_maps() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps");
        let mut seen = 0;
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path().to_string_lossy().into_owned();
            let Some(sp) = path.strip_suffix(".shapes.json").map(|s| format!("{s}.shapes.json")) else { continue };
            let map = Map::load(std::path::Path::new(&format!("{}.json", sp.strip_suffix(".shapes.json").unwrap()))).unwrap();
            let shapes: ShapesDef = serde_json::from_str(&std::fs::read_to_string(&sp).unwrap()).unwrap();
            let g = MapGeometry::build(&map, &shapes);
            assert!(g.warnings.is_empty(), "{sp}: {:?}", g.warnings);
            for (t, tg) in g.territories.iter().enumerate() {
                let tg = tg.as_ref().unwrap();
                let tri: f64 = tg.pieces.iter().map(|p| p.triangles.chunks(3).map(|c| area(&[p.points[c[0] as usize], p.points[c[1] as usize], p.points[c[2] as usize]])).sum::<f64>()).sum();
                let want: f64 = tg.pieces.iter().map(|p| {
                    let ends: Vec<usize> = p.hole_starts.iter().copied().chain([p.points.len()]).collect();
                    let outer = area(&p.points[..ends[0]]);
                    outer - ends.windows(2).map(|w| area(&p.points[w[0]..w[1]])).sum::<f64>()
                }).sum();
                assert!((tri - want).abs() <= want * 1e-2 + 1e-3, "{sp} t{t}: triangles {tri} vs area {want}");
                let d = &map.def.territories[t];
                assert_eq!(g.territory_at([d.x, d.y]), Some(t as TerritoryId), "{sp}: label point of {}", d.name);
            }
            seen += 1;
        }
        assert!(seen >= 5);
    }
}
