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
    /// Victory cities: territory name to city name, 1 VP each (`scenario_rules.victory_vp`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub victory_cities: BTreeMap<String, String>,
    /// Nation mechanics of phase 5b (uprisings, relations, subsidies, decay, reform after
    /// defeat): `crate::politics`. Kept in its own block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub politics: Option<crate::politics::PoliticsDef>,
    /// Recruiting towns besides the victory cities: territory name to town name
    /// (`scenario_rules.city_recruiting`: units are placed only in cities).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cities: BTreeMap<String, String>,
    /// Province income (`scenario_rules.province_income`): a province's base value, paid to
    /// whoever holds it. Provinces not listed are worth 0.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub province_values: BTreeMap<String, u32>,
    /// Province income: the home bonus is a nation's home provinces still held, divided by
    /// this, rounded up (2: half an army per home province).
    #[serde(default = "two")]
    pub home_income_per: u32,
    /// Fortresses and mountain strongholds (`scenario_rules.fortresses`, balance round):
    /// territory name to its walls, extra defenders that every attack on it must get through.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fortresses: BTreeMap<String, FortressDef>,
    /// Scaled province income (`scenario_rules.income_scale`, balance round): a province's
    /// value in points (income points per unit = the scale). Provinces not listed are worth
    /// `province_points_default`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub province_points: BTreeMap<String, u32>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub province_points_default: u32,
    /// Scaled province income: the home bonus in points per home province still held.
    #[serde(default = "two", skip_serializing_if = "is_two_u32")]
    pub home_points: u32,
}

fn two() -> u32 {
    2
}

fn is_one(x: &u32) -> bool {
    *x == 1
}

fn is_two_u32(x: &u32) -> bool {
    *x == 2
}

/// A fortress or mountain stronghold (`ScenarioDef::fortresses`). Its `walls` fight as that
/// many extra defending infantry in every battle for the territory (blitz, attack, army
/// battle, landing). They take the defender's hits first, are never lost for good (each
/// battle starts with them whole) and never attack, move or eat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FortressDef {
    /// The fortress or the terrain, for logs and the UI ("Magdeburg", "the Alps").
    pub name: String,
    pub walls: u32,
    /// The walls only count for the territory's home nation (a fortress line that a
    /// conqueror can't use); otherwise for whoever holds it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub home_only: bool,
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
    /// Rookie marshals (`marshals.rookies`): the commanders who replace killed marshals, in
    /// order of appointment (historical commanders of the nation; cycled with a numeral when
    /// they run out).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rookies: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ships: Vec<ShipStart>,
    /// An income penalty that a `reform` action removes for good.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reform: Option<ReformDef>,
    /// Minor powers only: a small outside goal (territories it may take on top of retaking
    /// its home). Data for the `minor` agent; the engine doesn't enforce it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<MinorGoal>,
    /// Domestic unrest (rule `scenario_rules.unrest`): unrest rises each turn, the nation
    /// pays to lower it (`appease`), and at the threshold a home territory revolts to the
    /// rebel seat named here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unrest: Option<UnrestDef>,
    /// How hard the nation is to play well, for a start screen (preset round 4,
    /// `docs/europe.md`, "Difficulty labels"): from its win rate and mean placement against the
    /// agents. Data only; the engine doesn't use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty: Option<NationDifficulty>,
    /// One line on why the nation plays as it does ("an island fortress with the strongest
    /// navy"), shown with `difficulty`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blurb: Option<String>,
}

/// A nation's difficulty label (`NationDef::difficulty`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NationDifficulty {
    Easy,
    Normal,
    Hard,
    VeryHard,
}

impl NationDifficulty {
    /// The label a UI shows ("Very hard").
    pub fn label(self) -> &'static str {
        match self {
            NationDifficulty::Easy => "Easy",
            NationDifficulty::Normal => "Normal",
            NationDifficulty::Hard => "Hard",
            NationDifficulty::VeryHard => "Very hard",
        }
    }
}

/// Domestic unrest (`docs/europe.md`, "Domestic unrest"). At the start of each of the nation's
/// turns unrest rises by `rise`, plus `leader_rise` when the nation has the highest income
/// of the major powers. If it is still at least `threshold` at the end of the turn (after any
/// `appease`), a home territory revolts: the rebels take it with `armies` armies, the
/// garrison is lost, and unrest drops to 0.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnrestDef {
    /// The rebel seat: a minor power with no starting territories, whose home is this
    /// nation's home. It sleeps (is not alive) until a revolt gives it a territory.
    pub rebels: String,
    #[serde(default = "one")]
    pub rise: u32,
    #[serde(default = "one")]
    pub leader_rise: u32,
    #[serde(default = "six")]
    pub threshold: u32,
    #[serde(default = "three")]
    pub armies: u32,
    /// Generic uprisings (`nations.uprisings`): the extra rise when the nation doesn't hold all
    /// of its home territories (with `leader_rise`: the larger, or both with
    /// `nations.unrest_add`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub home_rise: u32,
    /// Generic uprisings: the extra rise when the rebels' sympathy nation holds one of the
    /// nation's home territories (French troops ashore in Britain or Ireland).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub invader_rise: u32,
}

fn is_zero(x: &u32) -> bool {
    *x == 0
}

fn six() -> u32 {
    6
}

fn three() -> u32 {
    3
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
    /// Per seat.
    pub minor: Vec<bool>,
    pub home: Vec<Vec<TerritoryId>>,
    pub reform: Vec<Option<ReformDef>>,
    /// Per seat: goal targets, ratio and cap (minors only; empty otherwise).
    pub goal_targets: Vec<Vec<TerritoryId>>,
    pub goal_ratio: Vec<f64>,
    pub goal_max_extra: Vec<u32>,
    pub trade: Vec<(SeaId, u32)>,
    /// Victory-city territories (sorted) and their city names (parallel).
    pub vp_cities: Vec<TerritoryId>,
    pub vp_names: Vec<String>,
    pub minor_income_per: u32,
    /// Per seat: the nation's unrest rule and its rebel seat (`UnrestDef`).
    pub unrest: Vec<Option<(UnrestDef, PlayerId)>>,
    /// Per seat: a rebel seat (no starting territories; asleep until a revolt).
    pub rebels: Vec<bool>,
    /// The compiled politics block (phase 5b nation mechanics; empty without one).
    pub politics: crate::politics::Politics,
    /// Per territory: base value under province income (`province_values`).
    pub value: Vec<u32>,
    /// Per territory: a city (victory city or recruiting town), and its name ("" if none).
    pub city: Vec<bool>,
    pub city_names: Vec<String>,
    /// Per territory: the seat whose home it is (`PlayerId::MAX`: nobody's). A rebel seat
    /// shares its nation's home; this records the nation.
    pub home_of: Vec<PlayerId>,
    pub home_income_per: u32,
    /// Per territory: walls, whether they count only for the home nation, and the name
    /// (`ScenarioDef::fortresses`; 0 / false / "" elsewhere).
    pub walls: Vec<u32>,
    pub walls_home_only: Vec<bool>,
    pub fortress_names: Vec<String>,
    /// Per territory: value in points under `scenario_rules.income_scale`.
    pub points: Vec<u32>,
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
        if !(2..=crate::game::MAX_PLAYERS).contains(&seats) {
            return Err(format!("{seats} nations; 2..={} supported", crate::game::MAX_PLAYERS));
        }
        if def.nations.iter().skip_while(|x| !x.minor).any(|x| !x.minor) {
            return Err("minor powers must come after the major powers".into());
        }
        if def.nations.iter().filter(|x| !x.minor).count() < 2 {
            return Err("at least two major powers".into());
        }
        // Rebel seats (named by a nation's `unrest`): minor powers that start with nothing.
        let mut unrest = vec![None; seats];
        let mut rebels = vec![false; seats];
        for (p, nat) in def.nations.iter().enumerate() {
            if let Some(u) = &nat.unrest {
                let r = def.nations.iter().position(|x| x.name == u.rebels).ok_or_else(|| format!("unknown rebels '{}'", u.rebels))?;
                let rn = &def.nations[r];
                if nat.minor || !rn.minor || !rn.territories.is_empty() || rebels[r] {
                    return Err(format!("{}: rebels must be an unused minor power with no territories", nat.name));
                }
                if u.threshold == 0 {
                    return Err(format!("{}: unrest threshold must be at least 1", nat.name));
                }
                rebels[r] = true;
                unrest[p] = Some((u.clone(), r as PlayerId));
            }
        }
        // Rebel seats of the politics block (phase 5b) may also start with nothing.
        let politics_rebels: Vec<bool> = def.nations.iter().map(|x| def.politics.as_ref().is_some_and(|pd| {
            pd.rebels.contains_key(&x.name)
                || pd.resistance.values().any(|r| r.rebels == x.name)
                || pd.unrest.values().any(|u| u.rebels == x.name)
        })).collect();
        let mut owner = vec![PlayerId::MAX; n];
        let mut armies = vec![0u32; n];
        let (mut marshals, mut marshal_names, mut ships) = (Vec::new(), Vec::new(), Vec::new());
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
            if mine.is_empty() && !rebels[p as usize] && !politics_rebels[p as usize] {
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
                for _ in 0..sh.count {
                    ships.push((p, sh.kind, z));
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
        // A rebel seat's home is the home of the nation it rebels against.
        for (p, u) in unrest.iter().enumerate() {
            if let Some((_, r)) = u {
                home[*r as usize] = home[p].clone();
            }
        }
        let politics = crate::politics::Politics::compile(def.politics.as_ref(), &def.nations, map, &owner, &armies)?;
        for (r, h) in politics.rebel_home.iter().enumerate() {
            if politics.rebels[r] {
                rebels[r] = true;
                let mut all = std::mem::take(&mut home[r]);
                all.extend(h.iter().copied());
                all.sort();
                all.dedup();
                home[r] = all;
            }
        }
        let trade = def.trade_zones.iter().map(|(k, &v)| Ok((sid(k)?, v))).collect::<Result<Vec<_>, String>>()?;
        let mut vp: Vec<(TerritoryId, String)> =
            def.victory_cities.iter().map(|(k, v)| Ok((tid(k)?, v.clone()))).collect::<Result<Vec<_>, String>>()?;
        vp.sort();
        let mut value = vec![0u32; n];
        for (k, &v) in &def.province_values {
            value[tid(k)? as usize] = v;
        }
        let mut city = vec![false; n];
        let mut city_names = vec![String::new(); n];
        for (k, v) in def.victory_cities.iter().chain(def.cities.iter()) {
            let t = tid(k)? as usize;
            city[t] = true;
            city_names[t] = v.clone();
        }
        let (mut walls, mut walls_home_only, mut fortress_names) = (vec![0u32; n], vec![false; n], vec![String::new(); n]);
        for (k, f) in &def.fortresses {
            let t = tid(k)? as usize;
            walls[t] = f.walls;
            walls_home_only[t] = f.home_only;
            fortress_names[t] = f.name.clone();
        }
        let mut points = vec![def.province_points_default; n];
        for (k, &v) in &def.province_points {
            points[tid(k)? as usize] = v;
        }
        let mut home_of = vec![PlayerId::MAX; n];
        for (p, h) in home.iter().enumerate() {
            if rebels[p] {
                continue;
            }
            for &t in h {
                home_of[t as usize] = p as PlayerId;
            }
        }
        Ok(Scenario {
            key: key.to_string(),
            def: def.clone(),
            owner,
            armies,
            marshals,
            marshal_names,
            ships,
            minor: def.nations.iter().map(|x| x.minor).collect(),
            home,
            reform: def.nations.iter().map(|x| x.reform).collect(),
            goal_targets,
            goal_ratio,
            goal_max_extra,
            trade,
            vp_cities: vp.iter().map(|x| x.0).collect(),
            vp_names: vp.into_iter().map(|x| x.1).collect(),
            minor_income_per: def.minor_income_per.max(1),
            unrest,
            rebels,
            politics,
            value,
            city,
            city_names,
            home_of,
            home_income_per: def.home_income_per.max(1),
            walls,
            walls_home_only,
            fortress_names,
            points,
        })
    }
}
