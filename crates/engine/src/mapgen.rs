//! Procedural map generator. Random maps are the main defence against tuning AIs to one board.
//!
//! The generator scatters points with a minimum spacing and connects them with a Gabriel graph
//! (planar, neighbours roughly "touch"). It grows regions from far-apart seeds, then sets each
//! region's bonus from its size and how many of its territories border other regions, roughly
//! following the proportions of the classic board.

use crate::map::{Map, MapDef, MapError, RegionDef, TerritoryDef, TerritoryId};
use crate::rng::Rng;

#[derive(Clone, Debug)]
pub struct MapGenConfig {
    pub territories: usize,
    pub regions: usize,
    pub width: f32,
    pub height: f32,
    /// Fraction of the longest Gabriel edges removed, so the map has some chokepoints. Edges are
    /// only removed if the map stays connected.
    pub prune_long_edges: f32,
}

impl Default for MapGenConfig {
    fn default() -> Self {
        MapGenConfig { territories: 40, regions: 6, width: 1000.0, height: 700.0, prune_long_edges: 0.15 }
    }
}

pub fn generate(cfg: &MapGenConfig, seed: u64) -> Result<Map, MapError> {
    let mut rng = Rng::new(seed);
    let n = cfg.territories;
    let margin = 40.0f32;

    // 1. Points with a minimum spacing (dart throwing; the spacing is relaxed if it gets stuck).
    let area = (cfg.width - 2.0 * margin) * (cfg.height - 2.0 * margin);
    let mut min_d = (area / n as f32).sqrt() * 0.7;
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(n);
    let mut fails = 0;
    while pts.len() < n {
        let p = (
            margin + rng.f64() as f32 * (cfg.width - 2.0 * margin),
            margin + rng.f64() as f32 * (cfg.height - 2.0 * margin),
        );
        if pts.iter().all(|q| dist2(p, *q) >= min_d * min_d) {
            pts.push(p);
            fails = 0;
        } else {
            fails += 1;
            if fails > 2000 {
                min_d *= 0.9;
                fails = 0;
            }
        }
    }

    // 2. Gabriel graph: i-j is an edge if no other point is inside the circle on diameter ij.
    let mut edges: Vec<(usize, usize, f32)> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            let c = ((pts[i].0 + pts[j].0) / 2.0, (pts[i].1 + pts[j].1) / 2.0);
            let r2 = dist2(pts[i], pts[j]) / 4.0;
            if (0..n).all(|k| k == i || k == j || dist2(pts[k], c) >= r2) {
                edges.push((i, j, dist2(pts[i], pts[j]).sqrt()));
            }
        }
    }

    // 3. Prune some of the longest edges, keeping the graph connected and every node at degree >= 2.
    edges.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap());
    let to_prune = (edges.len() as f32 * cfg.prune_long_edges) as usize;
    let mut pruned = 0;
    let mut k = 0;
    while pruned < to_prune && k < edges.len() {
        let (a, b, _) = edges[k];
        let deg = |x: usize, es: &[(usize, usize, f32)]| es.iter().filter(|e| e.0 == x || e.1 == x).count();
        if deg(a, &edges) > 2 && deg(b, &edges) > 2 {
            let candidate: Vec<_> = edges.iter().enumerate().filter(|(i, _)| *i != k).map(|(_, e)| *e).collect();
            if connected(n, &candidate) {
                edges = candidate;
                pruned += 1;
                continue;
            }
        }
        k += 1;
    }

    // 4. Regions: farthest-point seeds, then balanced multi-source BFS growth.
    let nbrs = adjacency_lists(n, &edges);
    let regions = cfg.regions.min(n);
    let mut seeds = vec![rng.below(n as u32) as usize];
    while seeds.len() < regions {
        let next = (0..n)
            .filter(|i| !seeds.contains(i))
            .max_by(|&a, &b| {
                let da = seeds.iter().map(|&s| dist2(pts[a], pts[s])).fold(f32::MAX, f32::min);
                let db = seeds.iter().map(|&s| dist2(pts[b], pts[s])).fold(f32::MAX, f32::min);
                da.partial_cmp(&db).unwrap()
            })
            .unwrap();
        seeds.push(next);
    }
    let mut region = vec![usize::MAX; n];
    let mut frontier: Vec<Vec<usize>> = seeds.iter().map(|&s| vec![s]).collect();
    for (r, &s) in seeds.iter().enumerate() {
        region[s] = r;
    }
    let mut sizes = vec![1usize; regions];
    let mut assigned = regions;
    while assigned < n {
        // Grow the smallest region that still has unassigned neighbours; random tie-break.
        let mut order: Vec<usize> = (0..regions).collect();
        rng.shuffle(&mut order);
        order.sort_by_key(|&r| sizes[r]);
        let mut grew = false;
        for r in order {
            let cands: Vec<usize> = frontier[r]
                .iter()
                .flat_map(|&t| nbrs[t].iter().copied())
                .filter(|&m| region[m] == usize::MAX)
                .collect();
            if let Some(&m) = rng.choose(&cands) {
                region[m] = r;
                frontier[r].push(m);
                sizes[r] += 1;
                assigned += 1;
                grew = true;
                break;
            }
        }
        assert!(grew, "graph is connected so some region can always grow");
    }

    // 5. Bonuses.
    let mut region_defs = Vec::new();
    for r in 0..regions {
        let size = sizes[r];
        let borders = (0..n)
            .filter(|&t| region[t] == r && nbrs[t].iter().any(|&m| region[m] != r))
            .count();
        let bonus = ((size + 2 * borders) as f32 / 3.5).round().max(1.0) as u32;
        region_defs.push(RegionDef { id: r as u16, name: region_name(&mut rng), bonus });
    }

    let territories = (0..n)
        .map(|i| TerritoryDef {
            id: i as TerritoryId,
            name: place_name(&mut rng),
            region: region[i] as u16,
            x: pts[i].0.round(),
            y: pts[i].1.round(),
            forage: None,
        })
        .collect();
    let adjacency = edges.iter().map(|&(a, b, _)| [a as TerritoryId, b as TerritoryId]).collect();
    Map::new(MapDef {
        id: format!("gen-{seed}-{n}"),
        name: format!("Generated {seed} ({n} territories)"),
        width: cfg.width,
        height: cfg.height,
        regions: region_defs,
        territories,
        adjacency,
        seas: Vec::new(),
        coasts: Vec::new(),
        sea_adjacency: Vec::new(),
        scenarios: Default::default(),
    })
}

/// An archipelago: islands with no land path between them, joined only by sea zones, so that
/// every conquest beyond the home island needs ships.
#[derive(Clone, Debug)]
pub struct ArchipelagoConfig {
    pub islands: usize,
    /// Territories per island: a ring of coastal territories, plus one interior territory from
    /// 6 territories up.
    pub per_island: usize,
    pub width: f32,
    pub height: f32,
}

impl Default for ArchipelagoConfig {
    fn default() -> Self {
        ArchipelagoConfig { islands: 5, per_island: 6, width: 1000.0, height: 700.0 }
    }
}

/// Generate an archipelago. Islands sit on a ring around a central Inner Sea; each island is
/// one region and has two seas: an inner sea facing the centre (joined to the Inner Sea) and an
/// outer sea facing away (joined to the neighbouring islands' outer seas and to its own inner
/// sea). Ring territories on the inner half coast the inner sea, the others the outer sea. So a
/// neighbouring island is one or two moves away along the outer ring and the far side of the
/// map two moves through the Inner Sea, which fleets can hold. The seed rotates and jitters the
/// layout and names the places.
pub fn archipelago(cfg: &ArchipelagoConfig, seed: u64) -> Result<Map, MapError> {
    use crate::map::SeaDef;
    use std::f32::consts::TAU;
    assert!(cfg.islands >= 2 && cfg.per_island >= 3, "need 2+ islands of 3+ territories");
    let mut rng = Rng::new(seed);
    let (cx, cy) = (cfg.width / 2.0, cfg.height / 2.0);
    let (rx, ry) = (cfg.width * 0.34, cfg.height * 0.33);
    let rot = rng.f64() as f32 * TAU;
    let ring = if cfg.per_island >= 6 { cfg.per_island - 1 } else { cfg.per_island };
    let r_isl = (cfg.width.min(cfg.height) * 0.09).max(40.0);

    let mut territories = Vec::new();
    let mut adjacency: Vec<[TerritoryId; 2]> = Vec::new();
    let mut regions = Vec::new();
    let mut seas = vec![SeaDef { id: 0, name: "Inner Sea".into(), x: cx.round(), y: cy.round() }];
    let mut coasts: Vec<[u16; 2]> = Vec::new();
    let mut sea_adjacency: Vec<[u16; 2]> = Vec::new();
    for i in 0..cfg.islands {
        let a = rot + TAU * i as f32 / cfg.islands as f32 + (rng.f64() as f32 - 0.5) * 0.25;
        let (ix, iy) = (cx + rx * a.cos(), cy + ry * a.sin());
        let region = i as u16;
        let rname = region_name(&mut rng);
        let inner = (1 + 2 * i) as u16;
        let outer = inner + 1;
        // Sea markers: the inner sea between the island and the centre, the outer sea beyond.
        seas.push(SeaDef { id: inner, name: format!("{rname} Sound"), x: (ix + (cx - ix) * 0.45).round(), y: (iy + (cy - iy) * 0.45).round() });
        seas.push(SeaDef {
            id: outer,
            name: format!("{rname} Deep"),
            x: (ix + a.cos() * r_isl * 1.9).clamp(15.0, cfg.width - 15.0).round(),
            y: (iy + a.sin() * r_isl * 1.9).clamp(15.0, cfg.height - 15.0).round(),
        });
        sea_adjacency.push([0, inner]);
        sea_adjacency.push([inner, outer]);
        let next_outer = (1 + 2 * ((i + 1) % cfg.islands) + 1) as u16;
        if cfg.islands > 2 || i == 0 {
            sea_adjacency.push([outer, next_outer]);
        }
        let first = territories.len() as TerritoryId;
        for k in 0..ring {
            // Ring position: angle measured so k = 0 faces the centre.
            let b = a + std::f32::consts::PI + TAU * k as f32 / ring as f32;
            let id = territories.len() as TerritoryId;
            territories.push(TerritoryDef {
                id,
                name: place_name(&mut rng),
                region,
                x: (ix + r_isl * b.cos()).round(),
                y: (iy + r_isl * b.sin()).round(),
                forage: None,
            });
            // Facing the centre: within a quarter turn of k = 0.
            let facing = (TAU * k as f32 / ring as f32 - std::f32::consts::PI).abs() > std::f32::consts::PI / 2.0;
            coasts.push([id, if facing { inner } else { outer }]);
            adjacency.push([id, first + ((k + 1) % ring) as TerritoryId]);
        }
        if ring < cfg.per_island {
            let id = territories.len() as TerritoryId;
            territories.push(TerritoryDef { id, name: place_name(&mut rng), region, x: ix.round(), y: iy.round(), forage: None });
            for k in 0..ring {
                adjacency.push([first + k as TerritoryId, id]);
            }
        }
        let bonus = ((cfg.per_island as f32) * 0.6).round().max(2.0) as u32;
        regions.push(RegionDef { id: region, name: rname, bonus });
    }
    // The outer ring for two islands is a single edge (pushed once above).
    sea_adjacency.sort();
    sea_adjacency.dedup();
    Map::new(MapDef {
        id: format!("archipelago-{}x{}-{seed}", cfg.islands, cfg.per_island),
        name: format!("Archipelago {seed} ({} islands of {})", cfg.islands, cfg.per_island),
        width: cfg.width,
        height: cfg.height,
        regions,
        territories,
        adjacency,
        seas,
        coasts,
        sea_adjacency,
        scenarios: Default::default(),
    })
}

fn dist2(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
}

fn adjacency_lists(n: usize, edges: &[(usize, usize, f32)]) -> Vec<Vec<usize>> {
    let mut v = vec![Vec::new(); n];
    for &(a, b, _) in edges {
        v[a].push(b);
        v[b].push(a);
    }
    v
}

fn connected(n: usize, edges: &[(usize, usize, f32)]) -> bool {
    let nb = adjacency_lists(n, edges);
    let mut seen = vec![false; n];
    let mut stack = vec![0];
    seen[0] = true;
    let mut count = 1;
    while let Some(t) = stack.pop() {
        for &m in &nb[t] {
            if !seen[m] {
                seen[m] = true;
                count += 1;
                stack.push(m);
            }
        }
    }
    count == n
}

const ONSETS: &[&str] = &["b", "br", "c", "d", "dr", "f", "g", "gr", "h", "k", "l", "m", "n", "p", "r", "s", "st", "t", "th", "v", "w", "z"];
const VOWELS: &[&str] = &["a", "e", "i", "o", "u", "ae", "ia", "ou"];
const CODAS: &[&str] = &["", "", "n", "r", "s", "l", "th", "nd", "rk", "m"];
const SUFFIXES: &[&str] = &["", "", "", "ford", "mere", "holm", "vale", "wick", "moor", "gate"];

fn syllable(rng: &mut Rng) -> String {
    format!("{}{}{}", rng.choose(ONSETS).unwrap(), rng.choose(VOWELS).unwrap(), rng.choose(CODAS).unwrap())
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn place_name(rng: &mut Rng) -> String {
    let n = 1 + rng.below(2) as usize;
    let base: String = (0..n).map(|_| syllable(rng)).collect();
    capitalise(&(base + rng.choose(SUFFIXES).unwrap()))
}

fn region_name(rng: &mut Rng) -> String {
    let base: String = (0..2).map(|_| syllable(rng)).collect();
    capitalise(&base) + "ia"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_maps() {
        for seed in 0..20 {
            for &(t, r) in &[(20, 4), (42, 6), (80, 9)] {
                let cfg = MapGenConfig { territories: t, regions: r, ..Default::default() };
                let m = generate(&cfg, seed).expect("valid map");
                assert_eq!(m.num_territories(), t);
                assert_eq!(m.num_regions(), r);
            }
        }
    }

    #[test]
    fn archipelagos_are_valid_and_need_ships() {
        for seed in 0..10 {
            for &(i, k) in &[(2, 4), (4, 6), (5, 6), (6, 8)] {
                let cfg = ArchipelagoConfig { islands: i, per_island: k, ..Default::default() };
                let m = archipelago(&cfg, seed).expect("valid map");
                assert_eq!(m.num_territories(), i * k);
                assert_eq!(m.num_regions(), i);
                // No land path between islands: every land edge stays inside a region.
                for e in &m.def.adjacency {
                    assert_eq!(m.region_of(e[0]), m.region_of(e[1]));
                }
                // Every island has coasts.
                for r in 0..i as u16 {
                    assert!(m.region_members(r).iter().any(|&t| !m.coast_seas(t).is_empty()));
                }
            }
        }
        let cfg = ArchipelagoConfig::default();
        assert_eq!(archipelago(&cfg, 3).unwrap().def, archipelago(&cfg, 3).unwrap().def);
    }

    #[test]
    fn deterministic() {
        let cfg = MapGenConfig::default();
        assert_eq!(generate(&cfg, 3).unwrap().def, generate(&cfg, 3).unwrap().def);
    }
}
