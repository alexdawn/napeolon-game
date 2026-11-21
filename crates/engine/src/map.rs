//! Map definition (serialised form) and the validated, indexed runtime `Map`.

use serde::{Deserialize, Serialize};
use std::fmt;

pub type TerritoryId = u16;
pub type RegionId = u16;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TerritoryDef {
    pub id: TerritoryId,
    pub name: String,
    pub region: RegionId,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RegionDef {
    pub id: RegionId,
    pub name: String,
    pub bonus: u32,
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
    Disconnected { reachable: usize, total: usize },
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
        for (i, nb) in neighbours.iter_mut().enumerate() {
            if nb.is_empty() {
                return Err(MapError::Isolated(i as TerritoryId));
            }
            nb.sort_unstable();
        }
        // Connectivity (BFS from 0).
        let mut seen = vec![false; n];
        let mut stack = vec![0usize];
        seen[0] = true;
        let mut reachable = 1;
        while let Some(t) = stack.pop() {
            for &m in &neighbours[t] {
                if !seen[m as usize] {
                    seen[m as usize] = true;
                    reachable += 1;
                    stack.push(m as usize);
                }
            }
        }
        if reachable != n {
            return Err(MapError::Disconnected { reachable, total: n });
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
        Ok(Map { def, neighbours, region_of, region_members, adj })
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
                .map(|i| TerritoryDef { id: i, name: format!("t{i}"), region: 0, x: 0.0, y: 0.0 })
                .collect(),
            adjacency: edges,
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
        d.territories.push(TerritoryDef { id: 3, name: "t3".into(), region: 0, x: 0., y: 0. });
        d.adjacency.push([2, 3]);
        assert_eq!(Map::new(d).unwrap_err(), MapError::Disconnected { reachable: 2, total: 4 });
    }
}
