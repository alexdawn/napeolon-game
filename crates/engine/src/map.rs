//! Map definition (serialised form) and the validated, indexed runtime `Map`.
//!
//! Sea zones (naval ruleset, `docs/rules-naval.md`) are optional and have their own id space
//! (`SeaId`), so land territories, and everything indexed by them, are the same with or
//! without seas. A map without seas is a plain Risk map.

use serde::{Deserialize, Serialize};
use std::fmt;

pub type TerritoryId = u16;
pub type RegionId = u16;
pub type SeaId = u16;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TerritoryDef {
    pub id: TerritoryId,
    pub name: String,
    pub region: RegionId,
    pub x: f32,
    pub y: f32,
    /// Forage limit (armies the territory feeds) under the forage ruleset. `None` uses the
    /// region-based formula (`RulesConfig.forage`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forage: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RegionDef {
    pub id: RegionId,
    pub name: String,
    pub bonus: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SeaDef {
    pub id: SeaId,
    pub name: String,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MapDef {
    pub id: String,
    pub name: String,
    #[serde(default = "default_width")]
    pub width: f32,
    #[serde(default = "default_height")]
    pub height: f32,
    pub regions: Vec<RegionDef>,
    pub territories: Vec<TerritoryDef>,
    pub adjacency: Vec<[TerritoryId; 2]>,
    /// Sea zones. They can't be owned and hold only ships.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seas: Vec<SeaDef>,
    /// Coast edges `[territory, sea]`: armies load and unload across them, and ships are built
    /// in a sea next to an owned coastal territory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coasts: Vec<[u16; 2]>,
    /// Edges between sea zones, along which ships move.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sea_adjacency: Vec<[SeaId; 2]>,
    /// Named scenarios: fixed starts with nations, marshals, ships and scenario rules
    /// (`crate::scenario`, `docs/europe.md`). Used by `SetupMode::Scenario`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub scenarios: std::collections::BTreeMap<String, crate::scenario::ScenarioDef>,
}

fn default_width() -> f32 {
    1000.0
}
fn default_height() -> f32 {
    700.0
}

#[derive(Debug, Clone, PartialEq)]
pub enum MapError {
    Parse(String),
    TooSmall,
    NonContiguousTerritoryIds(usize),
    NonContiguousRegionIds(usize),
    UnknownRegion { territory: TerritoryId, region: RegionId },
    EmptyRegion(RegionId),
    BadEdge([TerritoryId; 2]),
    SelfLoop(TerritoryId),
    DuplicateEdge([TerritoryId; 2]),
    Isolated(TerritoryId),
    NonContiguousSeaIds(usize),
    BadCoast([u16; 2]),
    DuplicateCoast([u16; 2]),
    BadSeaEdge([SeaId; 2]),
    DuplicateSeaEdge([SeaId; 2]),
    IsolatedSea(SeaId),
    Disconnected { reachable: usize, total: usize },
    Scenario(String),
}

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for MapError {}

/// Validated map with precomputed lookups. Immutable; share it via `Arc`.
#[derive(Debug, Clone)]
pub struct Map {
    pub def: MapDef,
    neighbours: Vec<Vec<TerritoryId>>,
    region_of: Vec<RegionId>,
    region_members: Vec<Vec<TerritoryId>>,
    /// Dense adjacency bit matrix, row-major, `n` x `n`.
    adj: Vec<bool>,
    /// Seas next to each territory, and territories next to each sea (both sorted).
    coast_seas: Vec<Vec<SeaId>>,
    sea_coasts: Vec<Vec<TerritoryId>>,
    sea_neighbours: Vec<Vec<SeaId>>,
    /// Compiled `def.scenarios`, in key order.
    scenarios: Vec<std::sync::Arc<crate::scenario::Scenario>>,
}

impl Map {
    pub fn from_json(s: &str) -> Result<Map, MapError> {
        let def: MapDef = serde_json::from_str(s).map_err(|e| MapError::Parse(e.to_string()))?;
        Map::new(def)
    }

    pub fn load(path: &std::path::Path) -> Result<Map, Box<dyn std::error::Error>> {
        let s = std::fs::read_to_string(path)?;
        Ok(Map::from_json(&s)?)
    }

    pub fn new(def: MapDef) -> Result<Map, MapError> {
        let n = def.territories.len();
        if n < 2 || def.regions.is_empty() {
            return Err(MapError::TooSmall);
        }
        for (i, t) in def.territories.iter().enumerate() {
            if t.id as usize != i {
                return Err(MapError::NonContiguousTerritoryIds(i));
            }
            if t.region as usize >= def.regions.len() {
                return Err(MapError::UnknownRegion { territory: t.id, region: t.region });
            }
        }
        for (i, r) in def.regions.iter().enumerate() {
            if r.id as usize != i {
                return Err(MapError::NonContiguousRegionIds(i));
            }
        }
        let mut adj = vec![false; n * n];
        let mut neighbours = vec![Vec::new(); n];
        for &[a, b] in &def.adjacency {
            if a as usize >= n || b as usize >= n {
                return Err(MapError::BadEdge([a, b]));
            }
            if a == b {
                return Err(MapError::SelfLoop(a));
            }
            let (ai, bi) = (a as usize, b as usize);
            if adj[ai * n + bi] {
                return Err(MapError::DuplicateEdge([a, b]));
            }
            adj[ai * n + bi] = true;
            adj[bi * n + ai] = true;
            neighbours[ai].push(b);
            neighbours[bi].push(a);
        }
        // Seas.
        let ns = def.seas.len();
        for (i, z) in def.seas.iter().enumerate() {
            if z.id as usize != i {
                return Err(MapError::NonContiguousSeaIds(i));
            }
        }
        let mut coast_seas = vec![Vec::new(); n];
        let mut sea_coasts = vec![Vec::new(); ns];
        for &[t, z] in &def.coasts {
            if t as usize >= n || z as usize >= ns {
                return Err(MapError::BadCoast([t, z]));
            }
            if coast_seas[t as usize].contains(&z) {
                return Err(MapError::DuplicateCoast([t, z]));
            }
            coast_seas[t as usize].push(z);
            sea_coasts[z as usize].push(t);
        }
        let mut sea_neighbours = vec![Vec::new(); ns];
        for &[a, b] in &def.sea_adjacency {
            if a as usize >= ns || b as usize >= ns || a == b {
                return Err(MapError::BadSeaEdge([a, b]));
            }
            if sea_neighbours[a as usize].contains(&b) {
                return Err(MapError::DuplicateSeaEdge([a, b]));
            }
            sea_neighbours[a as usize].push(b);
            sea_neighbours[b as usize].push(a);
        }
        for v in coast_seas.iter_mut().chain(sea_coasts.iter_mut()).chain(sea_neighbours.iter_mut()) {
            v.sort_unstable();
        }
        for (i, nb) in neighbours.iter_mut().enumerate() {
            if nb.is_empty() && coast_seas[i].is_empty() {
                return Err(MapError::Isolated(i as TerritoryId));
            }
            nb.sort_unstable();
        }
        for (z, c) in sea_coasts.iter().enumerate() {
            if c.is_empty() && sea_neighbours[z].is_empty() {
                return Err(MapError::IsolatedSea(z as SeaId));
            }
        }
        // Connectivity over land, coast and sea edges together (BFS from territory 0); seas
        // are nodes n..n+ns.
        let total = n + ns;
        let mut seen = vec![false; total];
        let mut stack = vec![0usize];
        seen[0] = true;
        let mut reachable = 1;
        while let Some(x) = stack.pop() {
            let next: Vec<usize> = if x < n {
                neighbours[x].iter().map(|&m| m as usize).chain(coast_seas[x].iter().map(|&z| n + z as usize)).collect()
            } else {
                let z = x - n;
                sea_coasts[z].iter().map(|&t| t as usize).chain(sea_neighbours[z].iter().map(|&w| n + w as usize)).collect()
            };
            for m in next {
                if !seen[m] {
                    seen[m] = true;
                    reachable += 1;
                    stack.push(m);
                }
            }
        }
        if reachable != total {
            return Err(MapError::Disconnected { reachable, total });
        }
        let region_of: Vec<RegionId> = def.territories.iter().map(|t| t.region).collect();
        let mut region_members = vec![Vec::new(); def.regions.len()];
        for t in &def.territories {
            region_members[t.region as usize].push(t.id);
        }
        for (r, m) in region_members.iter().enumerate() {
            if m.is_empty() {
                return Err(MapError::EmptyRegion(r as RegionId));
            }
        }
        let mut map = Map { def, neighbours, region_of, region_members, adj, coast_seas, sea_coasts, sea_neighbours, scenarios: Vec::new() };
        let mut compiled = Vec::new();
        for (k, d) in &map.def.scenarios {
            let sc = crate::scenario::Scenario::compile(k, d, &map).map_err(|e| MapError::Scenario(format!("{k}: {e}")))?;
            compiled.push(std::sync::Arc::new(sc));
        }
        map.scenarios = compiled;
        Ok(map)
    }

    /// The scenario named `key`, or the first one (in key order) when `key` is `None`.
    pub fn scenario(&self, key: Option<&str>) -> Option<&std::sync::Arc<crate::scenario::Scenario>> {
        match key {
            Some(k) => self.scenarios.iter().find(|s| s.key == k),
            None => self.scenarios.first(),
        }
    }

    #[inline]
    pub fn num_territories(&self) -> usize {
        self.neighbours.len()
    }
    #[inline]
    pub fn num_regions(&self) -> usize {
        self.region_members.len()
    }
    #[inline]
    pub fn neighbours(&self, t: TerritoryId) -> &[TerritoryId] {
        &self.neighbours[t as usize]
    }
    #[inline]
    pub fn adjacent(&self, a: TerritoryId, b: TerritoryId) -> bool {
        self.adj[a as usize * self.num_territories() + b as usize]
    }
    #[inline]
    pub fn region_of(&self, t: TerritoryId) -> RegionId {
        self.region_of[t as usize]
    }
    #[inline]
    pub fn region_members(&self, r: RegionId) -> &[TerritoryId] {
        &self.region_members[r as usize]
    }
    #[inline]
    pub fn region_bonus(&self, r: RegionId) -> u32 {
        self.def.regions[r as usize].bonus
    }
    pub fn territory_name(&self, t: TerritoryId) -> &str {
        &self.def.territories[t as usize].name
    }
    pub fn territory_ids(&self) -> impl Iterator<Item = TerritoryId> {
        0..self.num_territories() as TerritoryId
    }
    #[inline]
    pub fn num_seas(&self) -> usize {
        self.sea_neighbours.len()
    }
    pub fn has_seas(&self) -> bool {
        !self.sea_neighbours.is_empty()
    }
    /// Seas next to territory `t` (empty unless `t` is coastal).
    #[inline]
    pub fn coast_seas(&self, t: TerritoryId) -> &[SeaId] {
        &self.coast_seas[t as usize]
    }
    /// Territories next to sea `z`.
    #[inline]
    pub fn sea_coasts(&self, z: SeaId) -> &[TerritoryId] {
        &self.sea_coasts[z as usize]
    }
    #[inline]
    pub fn sea_neighbours(&self, z: SeaId) -> &[SeaId] {
        &self.sea_neighbours[z as usize]
    }
    pub fn is_coast(&self, t: TerritoryId, z: SeaId) -> bool {
        self.coast_seas[t as usize].contains(&z)
    }
    pub fn sea_name(&self, z: SeaId) -> &str {
        &self.def.seas[z as usize].name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny(edges: Vec<[u16; 2]>) -> MapDef {
        MapDef {
            id: "t".into(),
            name: "t".into(),
            width: 10.0,
            height: 10.0,
            regions: vec![RegionDef { id: 0, name: "r".into(), bonus: 1 }],
            territories: (0..3)
                .map(|i| TerritoryDef { id: i, name: format!("t{i}"), region: 0, x: 0.0, y: 0.0, forage: None })
                .collect(),
            adjacency: edges,
            seas: Vec::new(),
            coasts: Vec::new(),
            sea_adjacency: Vec::new(),
            scenarios: Default::default(),
        }
    }

    #[test]
    fn valid_map() {
        let m = Map::new(tiny(vec![[0, 1], [1, 2]])).unwrap();
        assert!(m.adjacent(1, 0));
        assert!(!m.adjacent(0, 2));
        assert_eq!(m.neighbours(1), &[0, 2]);
    }

    #[test]
    fn rejects_bad_maps() {
        assert_eq!(Map::new(tiny(vec![[0, 1]])).unwrap_err(), MapError::Isolated(2));
        assert_eq!(Map::new(tiny(vec![[0, 0], [1, 2]])).unwrap_err(), MapError::SelfLoop(0));
        assert_eq!(
            Map::new(tiny(vec![[0, 1], [1, 0], [1, 2]])).unwrap_err(),
            MapError::DuplicateEdge([1, 0])
        );
        assert_eq!(Map::new(tiny(vec![[0, 5]])).unwrap_err(), MapError::BadEdge([0, 5]));
    }

    #[test]
    fn rejects_disconnected() {
        let mut d = tiny(vec![[0, 1]]);
        d.territories.push(TerritoryDef { id: 3, name: "t3".into(), region: 0, x: 0., y: 0., forage: None });
        d.adjacency.push([2, 3]);
        assert_eq!(Map::new(d).unwrap_err(), MapError::Disconnected { reachable: 2, total: 4 });
    }

    /// Two islands joined only by sea: valid with seas, disconnected without.
    #[test]
    fn seas_connect_islands() {
        let mut d = tiny(vec![[0, 1]]);
        d.territories.push(TerritoryDef { id: 3, name: "t3".into(), region: 0, x: 0., y: 0., forage: None });
        d.adjacency.push([2, 3]);
        d.seas = vec![
            SeaDef { id: 0, name: "s0".into(), x: 0., y: 0. },
            SeaDef { id: 1, name: "s1".into(), x: 0., y: 0. },
        ];
        d.coasts = vec![[1, 0], [2, 1]];
        d.sea_adjacency = vec![[0, 1]];
        let m = Map::new(d.clone()).unwrap();
        assert_eq!(m.num_seas(), 2);
        assert_eq!(m.coast_seas(1), &[0]);
        assert_eq!(m.sea_coasts(1), &[2]);
        assert_eq!(m.sea_neighbours(0), &[1]);
        assert!(m.is_coast(2, 1) && !m.is_coast(2, 0));
        // An island with only a coast is fine; a sea with no edges is not.
        let mut lone = d.clone();
        lone.territories.push(TerritoryDef { id: 4, name: "t4".into(), region: 0, x: 0., y: 0., forage: None });
        lone.coasts.push([4, 1]);
        assert!(Map::new(lone).is_ok());
        let mut bad = d.clone();
        bad.seas.push(SeaDef { id: 2, name: "s2".into(), x: 0., y: 0. });
        assert_eq!(Map::new(bad).unwrap_err(), MapError::IsolatedSea(2));
        let mut dup = d.clone();
        dup.coasts.push([1, 0]);
        assert_eq!(Map::new(dup).unwrap_err(), MapError::DuplicateCoast([1, 0]));
        d.sea_adjacency.clear();
        assert_eq!(Map::new(d).unwrap_err(), MapError::Disconnected { reachable: 3, total: 6 });
    }
}
