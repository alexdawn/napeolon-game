//! Scenarios: fixed starts stored in the map file (`docs/europe.md`, "How starts are
//! expressed"). A scenario names every seat's nation, its territories and armies, marshals
//! and ships, and adds the scenario rules: minor powers, trade zones and reforms.
//!
//! Territories and seas are named, not numbered, so a scenario survives a map rebuild. The
//! map compiles its scenarios once when it is loaded (`Map::scenario`), and `GameState` keeps
//! the compiled form behind an `Arc`.

use crate::action::PlayerId;
use crate::map::{Map, SeaId, TerritoryId};
use crate::naval::ShipKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The serialised scenario (the map file's `scenarios.<key>`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioDef {
    pub name: String,
    /// One entry per seat, in seat order. Major powers come first, minor powers last, so
    /// tournaments rotate agents over the leading major seats only.
    pub nations: Vec<NationDef>,
    /// Trade zones: sea name to the income its controller gains (`GameState::trade_income`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub trade_zones: BTreeMap<String, u32>,
    /// A minor power's income is its home territories still held, divided by this, rounded
    /// up (2: one army per two home territories).
    #[serde(default = "two")]
    pub minor_income_per: u32,
    /// Colonial trade zones (the off-map Americas): sea name to income. In play only with
    /// `scenario_rules.colonies`; the controller needs a port anywhere, not on the zone.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colonies: BTreeMap<String, u32>,
    /// Victory cities: territory name to city name, 1 VP each (`scenario_rules.victory_vp`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub victory_cities: BTreeMap<String, String>,
}

fn two() -> u32 {
    2
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NationDef {
    pub name: String,
    pub colour: String,
    /// A minor power: run by the cheap `minor` agent, no cards, its own small income, and left
    /// out of placements and scoring (all minors together are one non-scoring side).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub minor: bool,
    /// Territory name to starting armies (all infantry). A minor's territories are its home.
    pub territories: BTreeMap<String, u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marshals: Vec<MarshalStart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ships: Vec<ShipStart>,
    /// An income penalty that a `reform` action removes for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reform: Option<ReformDef>,
    /// Minor powers only: a small outside goal (territories it may take on top of retaking
    /// its home). Data for the `minor` agent; the engine doesn't enforce it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<MinorGoal>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarshalStart {
    pub name: String,
    pub at: String,
    /// Units in his army (part of the territory's armies; the rest are its garrison).
    pub army: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShipStart {
    pub kind: ShipKind,
    pub sea: String,
    #[serde(default = "one")]
    pub count: u32,
    /// With colonies in play, the ship starts in this colonial sea instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colonial_sea: Option<String>,
}

fn one() -> u32 {
    1
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReformDef {
    /// Income lost each turn until reformed.
    pub penalty: u32,
    /// Reinforcement points the `reform` action costs.
    pub cost: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MinorGoal {
    /// Territories the minor may take when they are weakly held.
    pub targets: Vec<String>,
    /// Attack a target only with at least this many attacking units per defender.
    pub ratio: f64,
    /// Hold at most this many territories beyond its home (the cap on expansion).
    pub max_extra: u32,
}

/// A compiled scenario: names resolved to ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Scenario {
    pub key: String,
    pub def: ScenarioDef,
    pub owner: Vec<PlayerId>,
    pub armies: Vec<u32>,
    /// (owner, territory, army units) in marshal-id order, with `marshal_names` parallel.
    pub marshals: Vec<(PlayerId, TerritoryId, u32)>,
    pub marshal_names: Vec<String>,
    pub ships: Vec<(PlayerId, ShipKind, SeaId)>,
    /// Parallel to `ships`: the colonial sea the ship starts in when colonies are in play.
    pub ship_colonial: Vec<Option<SeaId>>,
    /// Per seat.
    pub minor: Vec<bool>,
    pub home: Vec<Vec<TerritoryId>>,
    pub reform: Vec<Option<ReformDef>>,
    /// Per seat: goal targets, ratio and cap (minors only; empty otherwise).
    pub goal_targets: Vec<Vec<TerritoryId>>,
    pub goal_ratio: Vec<f64>,
    pub goal_max_extra: Vec<u32>,
    pub trade: Vec<(SeaId, u32)>,
    pub colonies: Vec<(SeaId, u32)>,
    /// Victory-city territories (sorted) and their city names (parallel).
    pub vp_cities: Vec<TerritoryId>,
    pub vp_names: Vec<String>,
    pub minor_income_per: u32,
}

impl Scenario {
    pub fn seats(&self) -> usize {
        self.def.nations.len()
    }

    /// Seats played by major powers (they come first).
    pub fn majors(&self) -> usize {
        self.minor.iter().filter(|&&m| !m).count()
    }

    pub fn compile(key: &str, def: &ScenarioDef, map: &Map) -> Result<Scenario, String> {
        let n = map.num_territories();
        let tid = |name: &str| -> Result<TerritoryId, String> {
            map.territory_ids().find(|&t| map.territory_name(t) == name).ok_or_else(|| format!("unknown territory '{name}'"))
        };
        let sid = |name: &str| -> Result<SeaId, String> {
            (0..map.num_seas() as SeaId).find(|&z| map.sea_name(z) == name).ok_or_else(|| format!("unknown sea '{name}'"))
        };
        let seats = def.nations.len();
        if !(2..=16).contains(&seats) {
            return Err(format!("{seats} nations; 2..=16 supported"));
        }
        if def.nations.iter().skip_while(|x| !x.minor).any(|x| !x.minor) {
            return Err("minor powers must come after the major powers".into());
        }
        if def.nations.iter().filter(|x| !x.minor).count() < 2 {
            return Err("at least two major powers".into());
        }
        let mut owner = vec![PlayerId::MAX; n];
        let mut armies = vec![0u32; n];
        let (mut marshals, mut marshal_names, mut ships, mut ship_colonial) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut home, mut goal_targets, mut goal_ratio, mut goal_max_extra) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (p, nat) in def.nations.iter().enumerate() {
            let p = p as PlayerId;
            let mut mine = Vec::new();
            for (name, &a) in &nat.territories {
                let t = tid(name)?;
                if owner[t as usize] != PlayerId::MAX {
                    return Err(format!("'{name}' is given twice"));
                }
                if a == 0 {
                    return Err(format!("'{name}' starts with no armies"));
                }
                owner[t as usize] = p;
                armies[t as usize] = a;
                mine.push(t);
            }
            if mine.is_empty() {
                return Err(format!("{} has no territories", nat.name));
            }
            mine.sort();
            home.push(mine);
            for m in &nat.marshals {
                let t = tid(&m.at)?;
                if owner[t as usize] != p {
                    return Err(format!("marshal {} stands on '{}', not {}'s", m.name, m.at, nat.name));
                }
                marshals.push((p, t, m.army));
                marshal_names.push(m.name.clone());
            }
            for sh in &nat.ships {
                let z = sid(&sh.sea)?;
                let col = match &sh.colonial_sea {
                    Some(c) if def.colonies.contains_key(c) => Some(sid(c)?),
                    Some(c) => return Err(format!("'{c}' is not a colony")),
                    None => None,
                };
                for _ in 0..sh.count {
                    ships.push((p, sh.kind, z));
                    ship_colonial.push(col);
                }
            }
            match &nat.goal {
                Some(g) if nat.minor => {
                    goal_targets.push(g.targets.iter().map(|x| tid(x)).collect::<Result<Vec<_>, _>>()?);
                    goal_ratio.push(g.ratio);
                    goal_max_extra.push(g.max_extra);
                }
                Some(_) => return Err(format!("{}: only minor powers have goals", nat.name)),
                None => {
                    goal_targets.push(Vec::new());
                    goal_ratio.push(0.0);
                    goal_max_extra.push(0);
                }
            }
            if nat.minor && (nat.reform.is_some() || !nat.marshals.is_empty()) {
                return Err(format!("{}: minor powers have no marshals or reforms", nat.name));
            }
        }
        if let Some(t) = owner.iter().position(|&o| o == PlayerId::MAX) {
            return Err(format!("'{}' has no owner", map.territory_name(t as TerritoryId)));
        }
        // Every marshal leaves at least one unit of garrison on his territory.
        for t in 0..n {
            let led: u32 = marshals.iter().filter(|m| m.1 as usize == t).map(|m| m.2).sum();
            if led >= armies[t] && led > 0 {
                return Err(format!("marshals on '{}' lead {led} of its {} armies", map.territory_name(t as TerritoryId), armies[t]));
            }
        }
        let trade = def.trade_zones.iter().map(|(k, &v)| Ok((sid(k)?, v))).collect::<Result<Vec<_>, String>>()?;
        let colonies = def.colonies.iter().map(|(k, &v)| Ok((sid(k)?, v))).collect::<Result<Vec<_>, String>>()?;
        if let Some(&(z, _)) = colonies.iter().find(|c| trade.iter().any(|t| t.0 == c.0)) {
            return Err(format!("'{}' is both a trade zone and a colony", map.sea_name(z)));
        }
        let mut vp: Vec<(TerritoryId, String)> =
            def.victory_cities.iter().map(|(k, v)| Ok((tid(k)?, v.clone()))).collect::<Result<Vec<_>, String>>()?;
        vp.sort();
        Ok(Scenario {
            key: key.to_string(),
            def: def.clone(),
            owner,
            armies,
            marshals,
            marshal_names,
            ships,
            ship_colonial,
            minor: def.nations.iter().map(|x| x.minor).collect(),
            home,
            reform: def.nations.iter().map(|x| x.reform).collect(),
            goal_targets,
            goal_ratio,
            goal_max_extra,
            trade,
            colonies,
            vp_cities: vp.iter().map(|x| x.0).collect(),
            vp_names: vp.into_iter().map(|x| x.1).collect(),
            minor_income_per: def.minor_income_per.max(1),
        })
    }
}
