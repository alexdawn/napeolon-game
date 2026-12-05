//! Nation mechanics of the Europe game, phase 5b (`docs/europe.md`, "Nations (phase 5b)"):
//! generic uprisings with per-territory resistance and sympathy nations, per-nation unrest,
//! edge-nation penalties (Spain's Bourbon decay), reform after defeat, historical starting
//! relationships and British subsidies.
//!
//! Every mechanic is a rule option in [`NationRules`] (`RulesConfig::nations`), off by default.
//! The scenario data lives in its own block, [`PoliticsDef`] (`ScenarioDef::politics`), kept
//! apart from the rest of the scenario so the economy fields (phase 5a) don't collide with it.
//! The engine side is in `game/nations.rs`.

use crate::action::PlayerId;
use crate::map::{Map, TerritoryId};
use crate::scenario::{NationDef, ReformDef, UnrestDef};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Rule options for the nation mechanics (`RulesConfig::nations`). Every default is off and
/// leaves the game as before; the struct is left out of serialised configs when default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NationRules {
    /// Generic uprisings (`PoliticsDef::resistance` and `unrest`): replaces
    /// `scenario_rules.unrest` (Britain-only unrest) when on. Territories with a resistance
    /// score rise against holders other than their sympathy nation; nations with an unrest
    /// track revolt against their own government; a sympathy nation walking into its rebels'
    /// territory takes it without a fight.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub uprisings: bool,
    /// Unrest: the income-leader rise and the not-all-home rise add up (`true`) or the larger
    /// one counts (`false`, the default: measured in `docs/notes.md`, "Nations (phase 5b)").
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unrest_add: bool,
    /// An uprising's chance is multiplied by this when the sympathy nation is near: it holds a
    /// land neighbour of the territory, or has a ship in a sea on its coast.
    #[serde(skip_serializing_if = "is_two")]
    pub near_factor: f64,
    /// When the sympathy nation walks into its rebels' territory, this share of the partisans
    /// (rounded down, at least 1) joins its garrison there; the rest disband.
    #[serde(skip_serializing_if = "is_half")]
    pub join_fraction: f64,
    /// Edge-nation penalties (`PoliticsDef::decay`, Spain's Bourbon decay): an income penalty
    /// that a `reform` removes, like Russia's and the Ottomans'.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub decay: bool,
    /// Reform after defeat (`PoliticsDef::defeat_reform`, Austria and Prussia): losing the
    /// capital, or the army falling to a share of its start, unlocks a cheap reform that
    /// gives income and militia.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub defeat_reform: bool,
    /// Starting attitudes of the AIs (`PoliticsDef::relations`): historical seeds β from the
    /// scenario's matrix; ahistorical (the default) starts every β at rest.
    #[serde(skip_serializing_if = "Relations::is_default")]
    pub relations: Relations,
    /// British subsidies (`PoliticsDef::subsidisers`): a subsidiser may pay part of its
    /// income to another major power (`Action::Subsidy`), received at that power's next turn.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub subsidies: bool,
    /// The most a subsidiser may pay per turn, as a share of its turn's income (rounded down).
    #[serde(skip_serializing_if = "is_half")]
    pub subsidy_share: f64,
    /// Treaties (`PoliticsDef::treaties`, balance round): pairs of major powers at peace for
    /// the first rounds. Neither may attack, march into or land on the other's territory while
    /// the treaty holds (fleets at sea still fight).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub treaties: bool,
    /// General subsidies (diplomacy round): any major power may pay any other major power any
    /// amount up to its pool (`Action::Subsidy`; no `subsidisers` list, no `subsidy_share`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub subsidies_general: bool,
    /// Unrest for passivity (`PoliticsDef::passive`, Britain against France): a nation's unrest
    /// rises at the start of its turn when, in its last turn, the VP leader was its rival and
    /// it did nothing against it (no subsidy to a power fighting the rival, no attack on the
    /// rival, no army of its own outside its home).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub passive_unrest: bool,
    /// Breakable treaties (diplomacy round): a major power may break its treaties with another
    /// (`Action::BreakTreaty`), at a cost of `break_unrest` unrest and `break_beta` of every
    /// other major power's friendliness. Gives every major power an unrest track (majors
    /// without one get a quiet track from `PoliticsDef::unrest_rebels`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub breakable: bool,
    #[serde(skip_serializing_if = "is_three")]
    pub break_unrest: u32,
    #[serde(skip_serializing_if = "is_break_beta")]
    pub break_beta: f64,
    /// Offers between major powers (diplomacy round): `Action::Offer` (non-aggression, military
    /// access or trade, for some rounds, with an optional payment) and `Action::Respond`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub diplomacy: bool,
    /// Income each partner of a trade treaty gains per turn (in income units).
    #[serde(skip_serializing_if = "is_two_u")]
    pub trade_income: u32,
    /// The most trade treaties a power may hold at once (0: no limit); an offer of trade to or
    /// from a power at the limit is not allowed.
    #[serde(skip_serializing_if = "is_two_u")]
    pub trade_max: u32,
    /// The treaty length the canonical offers of `legal_actions` propose (any 1..=
    /// `MAX_OFFER_ROUNDS` is accepted).
    #[serde(skip_serializing_if = "is_five")]
    pub offer_rounds: u32,
    /// Standing access (second diplomacy round; needs `diplomacy`, marshals and unit types): an
    /// army may end its march in the land of a power that granted it military access and stay
    /// there as a **guest**, without taking the territory. A guest's units are part of the
    /// territory's defence (they take the losses first) and its train adds to the forage
    /// limit; attrition there falls on guests first. A power at peace with a guest may not
    /// attack the territory it stands in. When access ends (expiry, a broken treaty) the guest
    /// is sent to the nearest territory of its own at once (`army_expelled`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub access_stay: bool,
    /// Unrest the guest's nation gains at the end of its turn for each of its guest armies in a
    /// territory at or over its forage limit that no enemy of the host or the guest borders.
    #[serde(skip_serializing_if = "is_one_u")]
    pub guest_unrest: u32,
    /// Friendliness the host loses toward the guest (for good, like a betrayal but only the
    /// host's) for each guest army over the forage limit, unthreatened, at the end of the
    /// guest's turn.
    #[serde(skip_serializing_if = "is_guest_beta")]
    pub guest_beta: f64,
    /// Counter offers (rules round 3; needs `diplomacy`): the responder may answer an offer
    /// with other terms (`Action::Counter`: another deal kind, length or payment), once per
    /// offer; the proposer then accepts or rejects the counter (`Action::Respond`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub counter_offers: bool,
    /// Overstaying guests anger the host's people (rules round 3): `guest_unrest` goes to the
    /// **host**'s unrest instead of the guest's. The host's friendliness penalty is unchanged.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overstay_host_unrest: bool,
    /// When access ends (expiry, or the host breaking the treaty), each guest army chooses
    /// (rules round 3; needs `access_stay`): leave for the nearest own territory, or **stay
    /// regardless** (`Action::AccessEnd`). Staying is a breach: it costs what breaking a
    /// treaty costs, ends every treaty with the host, and the guest army at once fights the
    /// host's units on the territory to the end; if it wins it takes the territory.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub access_end_choice: bool,
}

fn is_one_u(x: &u32) -> bool {
    *x == 1
}

fn is_guest_beta(x: &f64) -> bool {
    *x == 0.05
}

/// The longest treaty an offer may propose, in rounds.
pub const MAX_OFFER_ROUNDS: u32 = 12;

fn is_three(x: &u32) -> bool {
    *x == 3
}

fn is_five(x: &u32) -> bool {
    *x == 5
}

fn is_two_u(x: &u32) -> bool {
    *x == 2
}

fn is_break_beta(x: &f64) -> bool {
    *x == 0.15
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relations {
    #[default]
    Ahistorical,
    Historical,
}

impl Relations {
    pub fn is_default(&self) -> bool {
        *self == Relations::Ahistorical
    }
}

fn is_two(x: &f64) -> bool {
    *x == 2.0
}

fn is_half(x: &f64) -> bool {
    *x == 0.5
}

impl Default for NationRules {
    fn default() -> Self {
        NationRules {
            uprisings: false,
            unrest_add: false,
            near_factor: 2.0,
            join_fraction: 0.5,
            decay: false,
            defeat_reform: false,
            relations: Relations::Ahistorical,
            subsidies: false,
            subsidy_share: 0.5,
            treaties: false,
            subsidies_general: false,
            passive_unrest: false,
            breakable: false,
            break_unrest: 3,
            break_beta: 0.15,
            diplomacy: false,
            trade_income: 2,
            trade_max: 2,
            offer_rounds: 5,
            access_stay: false,
            guest_unrest: 1,
            guest_beta: 0.05,
            counter_offers: false,
            overstay_host_unrest: false,
            access_end_choice: false,
        }
    }
}

impl NationRules {
    pub fn is_default(&self) -> bool {
        *self == NationRules::default()
    }
}

/// The scenario's politics block (`ScenarioDef::politics`). Nation and territory names, like
/// the rest of the scenario.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoliticsDef {
    /// Rebel seats: a minor nation with no territories, asleep until an uprising, with the
    /// nation it sympathises with (used where a territory names no sympathy of its own).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rebels: BTreeMap<String, RebelDef>,
    /// Territory name to its resistance: how readily it rises, for whom, and as which rebels.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resistance: BTreeMap<String, ResistanceDef>,
    /// Nation name to its unrest track (revolts against its own government).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unrest: BTreeMap<String, UnrestDef>,
    /// Historical starting relationships: nation to nation to a β offset (row: the AI holding
    /// the attitude, column: the player it is held toward). Missing pairs are 0.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub relations: BTreeMap<String, BTreeMap<String, f64>>,
    /// Nations that may pay subsidies (`Action::Subsidy`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subsidisers: Vec<String>,
    /// Edge-nation income penalties with a reform (Spain's Bourbon decay).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub decay: BTreeMap<String, ReformDef>,
    /// Reform after defeat (Austria, Prussia).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub defeat_reform: BTreeMap<String, DefeatReformDef>,
    /// Treaties of peace between pairs of major powers (`nations.treaties`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub treaties: Vec<TreatyDef>,
    /// Breakable treaties (`nations.breakable`): the rebel seat of each major power that has no
    /// unrest track of its own. Such a power gets a quiet track (no rise of its own; unrest
    /// comes from breaking treaties; threshold 6, 3 rebels), and a revolt hands a home
    /// territory to this seat.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unrest_rebels: BTreeMap<String, String>,
    /// Unrest for passivity (`nations.passive_unrest`): nation to its rival and the rise.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub passive: BTreeMap<String, PassiveDef>,
}

/// Unrest for passivity (`PoliticsDef::passive`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassiveDef {
    /// The rival: the rise applies only while it is the VP leader.
    pub against: String,
    #[serde(default = "one")]
    pub rise: u32,
}

fn one() -> u32 {
    1
}

/// The kinds of treaty (diplomacy round). Every treaty keeps the pair at peace (no attack,
/// march or landing on each other's territory); access and trade add to that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TreatyKind {
    /// Non-aggression only (the starting treaties are of this kind).
    Peace,
    /// Military access, both ways: each partner's armies may march through the other's
    /// territory without taking it (`Action::MarchThrough`).
    Access,
    /// Trade: each partner gains `nations.trade_income` a turn.
    Trade,
}

impl TreatyKind {
    pub const ALL: [TreatyKind; 3] = [TreatyKind::Peace, TreatyKind::Access, TreatyKind::Trade];

    pub fn name(self) -> &'static str {
        match self {
            TreatyKind::Peace => "non-aggression",
            TreatyKind::Access => "military access",
            TreatyKind::Trade => "trade",
        }
    }
}

/// A treaty in force (`NationState::treaties`): `a` and `b` through round `until`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Treaty {
    pub a: PlayerId,
    pub b: PlayerId,
    pub kind: TreatyKind,
    pub until: u32,
    /// A starting treaty: its index in the scenario's `treaties` (for its name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u8>,
}

impl Treaty {
    pub fn involves(&self, p: PlayerId) -> bool {
        self.a == p || self.b == p
    }

    pub fn between(&self, p: PlayerId, q: PlayerId) -> bool {
        (self.a == p && self.b == q) || (self.a == q && self.b == p)
    }

    /// The other partner (for `p` in it).
    pub fn partner(&self, p: PlayerId) -> PlayerId {
        if self.a == p { self.b } else { self.a }
    }
}

/// An offer waiting for its answer (`NationState::offers`): made by `from` to `to` on its
/// turn; `to` answers on its own next turn (`Action::Respond`), or it lapses at the end of
/// that turn. The `payment` left `from`'s pool when offered (held until the answer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub from: PlayerId,
    pub to: PlayerId,
    pub deal: TreatyKind,
    pub rounds: u32,
    pub payment: u32,
    /// The round it was made in.
    pub round: u32,
    /// Counter offers: these are the responder's counter terms (`Action::Counter`); the
    /// proposer (`from`) now answers them, and no further counter is allowed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub countered: bool,
}

/// A treaty (`PoliticsDef::treaties`): two major powers at peace through round `rounds`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreatyDef {
    /// For logs and the UI ("the Third Coalition").
    pub name: String,
    pub nations: [String; 2],
    /// The last round the treaty holds.
    pub rounds: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RebelDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sympathy: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResistanceDef {
    /// The chance per turn of its holder (other than `sympathy`) that it rises, before the
    /// near factor.
    pub score: f64,
    /// The nation the territory wants: its uprisings are against everyone else, and when this
    /// nation walks in the rebels join it.
    pub sympathy: String,
    /// The rebel seat that takes the territory when it rises.
    pub rebels: String,
    /// Partisans an uprising raises (all infantry).
    #[serde(default = "two")]
    pub armies: u32,
}

fn two() -> u32 {
    2
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefeatReformDef {
    /// The capital: losing it unlocks the reform.
    pub capital: String,
    /// The reform also unlocks when the nation's armies fall to at most this share of its
    /// starting armies (a large defeat).
    pub army_drop: f64,
    /// Income gained each turn once reformed.
    pub income: u32,
    /// Militia raised at once when the reform takes (added to the reinforcement pool).
    pub militia: u32,
    /// Reinforcement points the reform costs.
    pub cost: u32,
}

/// One territory's resistance, compiled.
#[derive(Clone, Debug, PartialEq)]
pub struct Resistance {
    pub score: f64,
    pub sympathy: PlayerId,
    pub rebels: PlayerId,
    pub armies: u32,
}

/// Reform after defeat, compiled.
#[derive(Clone, Debug, PartialEq)]
pub struct DefeatReform {
    pub capital: TerritoryId,
    pub army_drop: f64,
    pub income: u32,
    pub militia: u32,
    pub cost: u32,
}

/// The compiled politics block (`Scenario::politics`): names resolved, per seat or per
/// territory. Empty vectors-of-`None` when the scenario has no politics block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Politics {
    /// Per seat: a rebel seat's sympathy nation.
    pub rebel_sympathy: Vec<Option<PlayerId>>,
    /// Per territory.
    pub resistance: Vec<Option<Resistance>>,
    /// Per seat: the unrest track and its default rebel seat.
    pub unrest: Vec<Option<(UnrestDef, PlayerId)>>,
    /// Seats × seats, row-major: the historical β offsets.
    pub relations: Vec<f64>,
    pub subsidiser: Vec<bool>,
    pub decay: Vec<Option<ReformDef>>,
    pub defeat: Vec<Option<DefeatReform>>,
    /// Per seat: its starting armies (for the "large defeat" of `defeat_reform`).
    pub start_armies: Vec<u32>,
    /// Per seat: rebel seats named by the block (they must start with no territories).
    pub rebels: Vec<bool>,
    /// Per rebel seat: its home (the territories whose rising it takes, and the unrest
    /// nations' homes it rebels in), sorted.
    pub rebel_home: Vec<Vec<TerritoryId>>,
    /// Seats × seats, row-major: the last round a starting treaty holds between the two (0:
    /// none).
    pub peace_until: Vec<u32>,
    /// The starting treaties: (seat, seat, last round), in the block's order.
    pub treaties: Vec<(PlayerId, PlayerId, u32)>,
    /// Per seat: the quiet unrest track of a major power without its own (`unrest_rebels`).
    pub generic_unrest: Vec<Option<(UnrestDef, PlayerId)>>,
    /// Per seat: its rival and the rise for passivity (`passive`).
    pub passive: Vec<Option<(PlayerId, u32)>>,
}

impl Politics {
    /// The historical β offset of `i` toward `j` (0 when not given).
    pub fn relation(&self, i: PlayerId, j: PlayerId) -> f64 {
        let n = self.subsidiser.len();
        self.relations.get(i as usize * n + j as usize).copied().unwrap_or(0.0)
    }

    /// The last round a treaty keeps `i` and `j` at peace (0: no treaty).
    pub fn peace_until(&self, i: PlayerId, j: PlayerId) -> u32 {
        let n = self.subsidiser.len();
        self.peace_until.get(i as usize * n + j as usize).copied().unwrap_or(0)
    }

    /// Compile the block against the scenario's nations (`owner` and `armies`: the starting
    /// position; `home`: each seat's starting territories).
    pub fn compile(
        def: Option<&PoliticsDef>,
        nations: &[NationDef],
        map: &Map,
        owner: &[PlayerId],
        armies: &[u32],
    ) -> Result<Politics, String> {
        let seats = nations.len();
        let n = map.num_territories();
        let mut p = Politics {
            rebel_sympathy: vec![None; seats],
            resistance: vec![None; n],
            unrest: vec![None; seats],
            relations: vec![0.0; seats * seats],
            subsidiser: vec![false; seats],
            decay: vec![None; seats],
            defeat: vec![None; seats],
            start_armies: vec![0; seats],
            rebels: vec![false; seats],
            rebel_home: vec![Vec::new(); seats],
            peace_until: vec![0; seats * seats],
            treaties: Vec::new(),
            generic_unrest: vec![None; seats],
            passive: vec![None; seats],
        };
        for t in 0..n {
            if (owner[t] as usize) < seats {
                p.start_armies[owner[t] as usize] += armies[t];
            }
        }
        let Some(def) = def else { return Ok(p) };
        let seat = |name: &str| -> Result<PlayerId, String> {
            nations.iter().position(|x| x.name == name).map(|i| i as PlayerId).ok_or_else(|| format!("politics: unknown nation '{name}'"))
        };
        let tid = |name: &str| -> Result<TerritoryId, String> {
            map.territory_ids().find(|&t| map.territory_name(t) == name).ok_or_else(|| format!("politics: unknown territory '{name}'"))
        };
        let major = |q: PlayerId| !nations[q as usize].minor;
        let rebel = |q: PlayerId, p: &mut Politics| -> Result<(), String> {
            let nat = &nations[q as usize];
            if !nat.minor || !nat.territories.is_empty() {
                return Err(format!("politics: rebels '{}' must be a minor power with no territories", nat.name));
            }
            p.rebels[q as usize] = true;
            Ok(())
        };
        for (name, r) in &def.rebels {
            let q = seat(name)?;
            rebel(q, &mut p)?;
            p.rebel_sympathy[q as usize] = r.sympathy.as_deref().map(seat).transpose()?;
        }
        for (name, r) in &def.resistance {
            let t = tid(name)?;
            let (sympathy, rebels) = (seat(&r.sympathy)?, seat(&r.rebels)?);
            rebel(rebels, &mut p)?;
            if !(0.0..=1.0).contains(&r.score) || r.armies == 0 {
                return Err(format!("politics: '{name}' needs a score in [0, 1] and at least 1 army"));
            }
            p.resistance[t as usize] = Some(Resistance { score: r.score, sympathy, rebels, armies: r.armies });
            p.rebel_home[rebels as usize].push(t);
        }
        for (name, u) in &def.unrest {
            let q = seat(name)?;
            let r = seat(&u.rebels)?;
            rebel(r, &mut p)?;
            if !major(q) || u.threshold == 0 {
                return Err(format!("politics: unrest of '{name}' needs a major power and a threshold of at least 1"));
            }
            p.unrest[q as usize] = Some((u.clone(), r));
            let home: Vec<TerritoryId> = (0..n).filter(|&t| owner[t] == q).map(|t| t as TerritoryId).collect();
            p.rebel_home[r as usize].extend(home);
        }
        for h in p.rebel_home.iter_mut() {
            h.sort();
            h.dedup();
        }
        for (a, row) in &def.relations {
            let i = seat(a)?;
            for (b, &v) in row {
                let j = seat(b)?;
                if i == j || !v.is_finite() {
                    return Err(format!("politics: bad relation {a} -> {b}"));
                }
                p.relations[i as usize * seats + j as usize] = v;
            }
        }
        for name in &def.subsidisers {
            let q = seat(name)?;
            if !major(q) {
                return Err(format!("politics: subsidiser '{name}' must be a major power"));
            }
            p.subsidiser[q as usize] = true;
        }
        for (name, r) in &def.decay {
            let q = seat(name)?;
            if !major(q) || r.cost == 0 {
                return Err(format!("politics: decay of '{name}' needs a major power and a cost"));
            }
            p.decay[q as usize] = Some(*r);
        }
        for (name, d) in &def.defeat_reform {
            let q = seat(name)?;
            let capital = tid(&d.capital)?;
            if !major(q) || owner[capital as usize] != q || d.cost == 0 || !(0.0..1.0).contains(&d.army_drop) {
                return Err(format!("politics: defeat reform of '{name}' needs a major power, its own capital, a cost and army_drop in [0, 1)"));
            }
            p.defeat[q as usize] =
                Some(DefeatReform { capital, army_drop: d.army_drop, income: d.income, militia: d.militia, cost: d.cost });
        }
        for tr in &def.treaties {
            let (i, j) = (seat(&tr.nations[0])?, seat(&tr.nations[1])?);
            if i == j || !major(i) || !major(j) || tr.rounds == 0 {
                return Err(format!("politics: treaty '{}' needs two major powers and at least 1 round", tr.name));
            }
            p.peace_until[i as usize * seats + j as usize] = tr.rounds;
            p.peace_until[j as usize * seats + i as usize] = tr.rounds;
            p.treaties.push((i, j, tr.rounds));
        }
        for (name, r) in &def.unrest_rebels {
            let (q, rebels) = (seat(name)?, seat(r)?);
            if !major(q) || !p.rebels[rebels as usize] {
                return Err(format!("politics: unrest_rebels of '{name}' needs a major power and a rebel seat"));
            }
            if p.unrest[q as usize].is_none() {
                let u = UnrestDef { rebels: r.clone(), rise: 0, leader_rise: 0, threshold: 6, armies: 3, home_rise: 0, invader_rise: 0 };
                p.generic_unrest[q as usize] = Some((u, rebels));
            }
        }
        for (name, d) in &def.passive {
            let (q, r) = (seat(name)?, seat(&d.against)?);
            if !major(q) || !major(r) || q == r {
                return Err(format!("politics: passive unrest of '{name}' needs two major powers"));
            }
            p.passive[q as usize] = Some((r, d.rise));
        }
        Ok(p)
    }
}

/// Which reform a `reform` action makes (`GameState::reform_kind_open`): the scenario's own
/// (Russia, the Ottomans), an edge-nation decay (Spain), or the reform after defeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReformKind {
    Standard,
    Decay,
    Defeat,
}

/// Why a reform after defeat was unlocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnlockReason {
    /// The capital is held by someone else.
    Capital,
    /// The nation's armies fell to at most `army_drop` of its starting armies.
    Defeat,
}
