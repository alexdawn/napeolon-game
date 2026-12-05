//! Game state and rules: the forward model.
//!
//! `GameState` holds no RNG. All randomness comes through the `Dice` argument to `apply`, so
//! an agent that gets a `&GameState` cannot see future dice or the deck order. A search can
//! clone the state and simulate with its own dice.

use crate::action::{Action, EndReason, Event, EventSink, PlaceSource, PlayerId};
use crate::battle::{BattleOdds, Dice};
use crate::cards::{self, Card, CardBonus};
use crate::map::{Map, SeaId, TerritoryId};
use crate::marshal::{ArmyBattle, Fate, Marshal, MarshalId, Skill};
use crate::naval::{Ship, ShipId, ShipKind};
use crate::rng::{streams, Rng};
use crate::rules::{AttritionTiming, FortifyMode, RulesConfig, SetupMode};
use crate::scenario::Scenario;
use crate::units::{self, Kinds, UnitKind, ART, CAV, INF};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

mod nations;
mod sea;
pub use nations::NationState;

/// The most seats a game can have (scenarios with rebel seats need more than 16).
pub const MAX_PLAYERS: usize = 24;

/// Battle odds used by the engine's own policies (defender retreats).
fn battle_odds() -> &'static BattleOdds {
    static O: std::sync::OnceLock<BattleOdds> = std::sync::OnceLock::new();
    O.get_or_init(|| BattleOdds::new(60))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    SetupPlace,
    Reinforce,
    Attack,
    /// Must choose how many armies to move into `to`, at least `min`.
    Occupy { from: TerritoryId, to: TerritoryId, min: u32 },
    ForcedTrade,
    PlaceAfterTrade,
    Fortify,
    /// Battle ruleset: an army attack is declared (`GameState::battle`, no round fought yet);
    /// the attacker commits armies within reach (`JoinBattle`) and starts it (`ContinueBattle`).
    Join,
    /// Battle ruleset: an army battle is under way (`GameState::battle`); the attacker
    /// continues or retreats.
    Battle,
    /// Offers (`nations.diplomacy`): the current player made an offer; the responder
    /// (`GameState::actor`, not `current`) answers with `Respond`, then the turn goes on.
    /// The acting seat differs from the current player only here (a general prompt-a-seat
    /// state; the defender's choices could use it later).
    Respond,
    /// Access ends with a choice (`nations.access_end_choice`): a guest army lost its access;
    /// its owner (`GameState::actor`) chooses to leave or to stay regardless (`AccessEnd`),
    /// then the turn goes on.
    AccessEnd,
    GameOver,
}

impl Phase {
    pub fn name(&self) -> &'static str {
        match self {
            Phase::SetupPlace => "setup_place",
            Phase::Reinforce => "reinforce",
            Phase::Attack => "attack",
            Phase::Occupy { .. } => "occupy",
            Phase::ForcedTrade => "forced_trade",
            Phase::PlaceAfterTrade => "place_after_trade",
            Phase::Fortify => "fortify",
            Phase::Join => "join",
            Phase::Battle => "battle",
            Phase::Respond => "respond",
            Phase::AccessEnd => "access_end",
            Phase::GameOver => "game_over",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameResult {
    pub reason: EndReason,
    pub winner: Option<PlayerId>,
    /// Seats from first place to last.
    pub placements: Vec<PlayerId>,
    pub turns: u32,
    pub rounds: u32,
}

impl GameResult {
    /// 0-based finishing position of `seat`.
    pub fn place_of(&self, seat: PlayerId) -> usize {
        self.placements.iter().position(|&p| p == seat).expect("seat in placements")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IllegalAction {
    pub action: Action,
    pub phase: &'static str,
    pub reason: &'static str,
}

impl fmt::Display for IllegalAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "illegal action {:?} in phase {}: {}", self.action, self.phase, self.reason)
    }
}
impl std::error::Error for IllegalAction {}

/// Full game state. The fields are public so agents and tests can read them directly. Agents
/// only ever get a shared reference.
#[derive(Clone, Debug)]
pub struct GameState {
    pub map: Arc<Map>,
    pub rules: Arc<RulesConfig>,
    pub num_players: u8,
    pub owner: Vec<PlayerId>,
    pub armies: Vec<u32>,
    pub territory_count: Vec<u32>,
    pub alive: Vec<bool>,
    pub current: PlayerId,
    pub phase: Phase,
    /// Armies waiting to be placed by the current player.
    pub pool: u32,
    pub hands: Vec<Vec<Card>>,
    pub deck: Vec<Card>,
    pub discard: Vec<Card>,
    pub trades: u32,
    pub conquered_this_turn: bool,
    /// Player-turns started so far (0 during setup).
    pub turn: u32,
    /// Times play has passed the first seat (0 during setup).
    pub round: u32,
    pub setup_pool: Vec<u32>,
    pub elimination_order: Vec<PlayerId>,
    pub result: Option<GameResult>,
    /// Ships at sea (naval ruleset; always empty on maps without seas), in id order.
    pub ships: Vec<Ship>,
    pub next_ship_id: ShipId,
    /// Marshals and their armies (marshal ruleset; empty when off), indexed by `MarshalId`.
    pub marshals: Vec<Marshal>,
    /// Territories taken by a garrison this turn (marshal ruleset): their units already made
    /// their one step, so they can't attack or fortify again this turn.
    pub fresh: Vec<bool>,
    /// The army battle in progress (battle ruleset), during `Phase::Battle`.
    pub battle: Option<ArmyBattle>,
    /// Unit types (step 4): cavalry and artillery among `armies[t]` (the rest are infantry),
    /// armies' and garrison's together. Empty when unit types are off.
    pub cavalry: Vec<u32>,
    pub artillery: Vec<u32>,
    /// The scenario being played (`SetupMode::Scenario`), with its minor powers, trade zones
    /// and reforms. `None` in every other setup.
    pub scenario: Option<Arc<Scenario>>,
    /// Scenario reforms: seats that have reformed (their income penalty is gone). Empty
    /// without a scenario.
    pub reformed: Vec<bool>,
    /// Domestic unrest level per seat (`scenario_rules.unrest`). Empty without a scenario.
    pub unrest: Vec<u32>,
    /// Nation mechanics of phase 5b (`crate::politics`): reforms, subsidies. Empty without a
    /// scenario.
    pub nations: NationState,
    /// Treasury (`treasury.enabled`): points each seat banked for later turns.
    pub treasury: Vec<u32>,
    /// Scaled province income (`scenario_rules.income_scale`): each seat's points left over
    /// from its last income (less than one unit), counted in its next income.
    pub income_carry: Vec<u32>,
}

/// Read-only view given to agents. For now it shows the whole state; it exists so hidden
/// information can be added later without changing every agent.
#[derive(Clone, Copy)]
pub struct Observation<'a> {
    pub state: &'a GameState,
    pub seat: PlayerId,
}

/// Per-player summary used in `turn_end` log lines.
#[derive(Clone, Debug, Serialize)]
pub struct PlayerStats {
    pub territories: Vec<u32>,
    pub armies: Vec<u32>,
    pub cards: Vec<u32>,
    pub income: Vec<u32>,
    pub alive: Vec<bool>,
    /// Treasury: points banked per seat (left out when the rule is off).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub treasury: Vec<u32>,
    /// Scaled province income: points carried to each seat's next income (left out when
    /// `scenario_rules.income_scale` is off). `income` already counts them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub income_carry: Vec<u32>,
}

impl GameState {
    /// Deal a new game. `seed` drives only the setup (the deal, and random placement if that
    /// rule is on). Dice during play come from the `Dice` passed to `apply`.
    pub fn new(map: Arc<Map>, rules: Arc<RulesConfig>, num_players: u8, seed: u64) -> GameState {
        assert!((2..=MAX_PLAYERS).contains(&(num_players as usize)), "2..={MAX_PLAYERS} players supported");
        let n = map.num_territories();
        assert!(n >= num_players as usize, "map has fewer territories than players");
        let mut rng = Rng::stream(seed, streams::SETUP);
        let np = num_players as usize;

        let mut owner = vec![0; n];
        let mut territory_count = vec![0u32; np];
        let scenario = (rules.setup == SetupMode::Scenario).then(|| {
            let sc = map.scenario(rules.scenario.as_deref()).unwrap_or_else(|| panic!("map {} has no scenario {:?}", map.def.id, rules.scenario));
            assert_eq!(sc.seats(), np, "scenario {} has {} seats", sc.key, sc.seats());
            sc.clone()
        });
        // Dealing whole regions needs a region for every player; otherwise deal at random.
        if let Some(sc) = &scenario {
            owner = sc.owner.clone();
            for &o in &owner {
                territory_count[o as usize] += 1;
            }
        } else if rules.setup == SetupMode::DealRegions && map.num_regions() >= np {
            let mut regions: Vec<u16> = (0..map.num_regions() as u16).collect();
            rng.shuffle(&mut regions);
            for r in regions {
                let p = (0..np).min_by_key(|&p| territory_count[p]).unwrap();
                for &t in map.region_members(r) {
                    owner[t as usize] = p as PlayerId;
                    territory_count[p] += 1;
                }
            }
        } else {
            let mut order: Vec<TerritoryId> = map.territory_ids().collect();
            rng.shuffle(&mut order);
            for (i, &t) in order.iter().enumerate() {
                let p = (i % np) as PlayerId;
                owner[t as usize] = p;
                territory_count[p as usize] += 1;
            }
        }
        let start = rules.starting_armies(np, n);
        let setup_pool: Vec<u32> = match &scenario {
            Some(_) => vec![0; np],
            None => territory_count.iter().map(|&c| start.saturating_sub(c)).collect(),
        };
        let armies = match &scenario {
            Some(sc) => sc.armies.clone(),
            None => vec![1; n],
        };
        let scenario_on = scenario.is_some();
        let reformed = if scenario.is_some() { vec![false; np] } else { Vec::new() };
        let unrest = if scenario.is_some() { vec![0; np] } else { Vec::new() };
        // Rebel seats sleep (not alive) until a revolt gives them a territory.
        let alive: Vec<bool> = (0..np).map(|p| !scenario.as_ref().is_some_and(|sc| sc.rebels[p])).collect();
        let deck = cards::build_deck(&map, rules.wild_cards);

        let mut s = GameState {
            map,
            rules,
            num_players,
            owner,
            armies,
            territory_count,
            alive,
            current: 0,
            phase: Phase::SetupPlace,
            pool: 0,
            hands: vec![Vec::new(); np],
            deck,
            discard: Vec::new(),
            trades: 0,
            conquered_this_turn: false,
            turn: 0,
            round: 0,
            setup_pool,
            elimination_order: Vec::new(),
            result: None,
            ships: Vec::new(),
            next_ship_id: 0,
            marshals: Vec::new(),
            fresh: vec![false; n],
            battle: None,
            cavalry: Vec::new(),
            artillery: Vec::new(),
            scenario,
            reformed,
            unrest,
            nations: NationState::new(np, scenario_on),
            treasury: vec![0; np],
            income_carry: vec![0; np],
        };
        if s.rules.units.enabled {
            s.cavalry = vec![0; n];
            s.artillery = vec![0; n];
        }

        match s.rules.setup {
            SetupMode::DealAndRandomPlace | SetupMode::DealRegions => {
                for p in 0..np {
                    let owned: Vec<TerritoryId> = s.owned_by(p as PlayerId).collect();
                    for _ in 0..s.setup_pool[p] {
                        let t = owned[rng.below(owned.len() as u32) as usize];
                        s.armies[t as usize] += 1;
                    }
                    s.setup_pool[p] = 0;
                }
                s.round = 1;
                s.init_marshals(&mut ());
                s.start_turn(0, &mut ());
            }
            SetupMode::Scenario => {
                s.round = 1;
                s.init_scenario_forces();
                s.init_treaties();
                s.start_turn(0, &mut ());
            }
            SetupMode::DealAndPlace => {
                if s.setup_pool.iter().all(|&x| x == 0) {
                    s.round = 1;
                    s.init_marshals(&mut ());
                    s.start_turn(0, &mut ());
                } else if s.setup_pool[0] == 0 {
                    s.current = s.next_setup_player(0).unwrap();
                }
            }
        }
        s
    }

    pub fn observe(&self, seat: PlayerId) -> Observation<'_> {
        Observation { state: self, seat }
    }

    /// The seat that acts now: the current player, except in `Phase::Respond`, where the
    /// responder to the pending offer answers. Drivers ask this seat's agent (or prompt this
    /// seat's human) for the next action; logs record it as the action's player.
    pub fn actor(&self) -> PlayerId {
        match (self.phase, self.pending_offer()) {
            (Phase::Respond, Some(o)) if o.countered => o.from,
            (Phase::Respond, Some(o)) => o.to,
            (Phase::AccessEnd, _) => self.pending_access_end().map_or(self.current, |id| self.marshals[id as usize].owner),
            _ => self.current,
        }
    }

    pub fn is_over(&self) -> bool {
        self.phase == Phase::GameOver
    }

    pub fn owned_by(&self, p: PlayerId) -> impl Iterator<Item = TerritoryId> + '_ {
        self.map.territory_ids().filter(move |&t| self.owner[t as usize] == p)
    }

    pub fn total_armies(&self, p: PlayerId) -> u32 {
        self.owned_by(p).map(|t| self.armies[t as usize]).sum()
    }

    pub fn owns_region(&self, p: PlayerId, r: crate::map::RegionId) -> bool {
        self.map.region_members(r).iter().all(|&t| self.owner[t as usize] == p)
    }

    /// Reinforcements `p` would receive at the start of a turn, not counting cards.
    pub fn reinforcement(&self, p: PlayerId) -> u32 {
        if !self.alive[p as usize] {
            return 0;
        }
        let base = (self.territory_count[p as usize] / self.rules.territory_divisor)
            .max(self.rules.min_reinforcement);
        let bonus: u32 = if self.rules.region_bonuses {
            (0..self.map.num_regions() as u16).filter(|&r| self.owns_region(p, r)).map(|r| self.map.region_bonus(r)).sum()
        } else {
            0
        };
        let mut income = base + bonus;
        if let Some(sc) = &self.scenario {
            if self.rules.scenario_rules.province_income {
                // Province income: base values held, plus the home bonus (home provinces
                // still held, per `home_income_per`, rounded up), plus region bonuses if on.
                let (value, home) = self.province_income(p);
                income = value + home;
                if !sc.minor[p as usize] {
                    income += bonus;
                    income = income.max(self.rules.min_reinforcement) + self.trade_income(p);
                    if let Some(r) = sc.reform[p as usize] {
                        if !self.reformed[p as usize] {
                            income = income.saturating_sub(r.penalty).max(1);
                        }
                    }
                    // Nation mechanics (phase 5b), on top of province income: decay penalty,
                    // reform after defeat.
                    income = self.nation_income(p, income);
                }
            } else if sc.minor[p as usize] {
                // A minor power: its home territories still held, per `minor_income_per`.
                let held = sc.home[p as usize].iter().filter(|&&t| self.owner[t as usize] == p).count() as u32;
                income = held.div_ceil(sc.minor_income_per);
            } else {
                income += self.trade_income(p);
                if let Some(r) = sc.reform[p as usize] {
                    if !self.reformed[p as usize] {
                        income = income.saturating_sub(r.penalty).max(1);
                    }
                }
                // Nation mechanics (phase 5b): decay penalty, reform after defeat.
                income = self.nation_income(p, income);
            }
        }
        match self.rules.upkeep {
            0 => income,
            d => income.saturating_sub(self.army_total(p) / d).max(1),
        }
    }

    /// Province income parts for `p` (`scenario_rules.province_income`): the base values of
    /// the provinces it holds, and its home bonus (its own home provinces held, divided by
    /// `home_income_per`, rounded up). A rebel seat's home is its nation's.
    pub fn province_income(&self, p: PlayerId) -> (u32, u32) {
        let Some(sc) = &self.scenario else { return (0, 0) };
        if let Some(scale) = self.income_scale() {
            // Scaled: points (values, home points and the carried remainder) per unit.
            let carry = self.income_carry.get(p as usize).copied().unwrap_or(0);
            return ((self.province_points(p) + carry) / scale, 0);
        }
        let mut value = 0;
        for t in self.owned_by(p) {
            value += sc.value[t as usize];
        }
        let held = sc.home[p as usize].iter().filter(|&&t| self.owner[t as usize] == p).count() as u32;
        (value, held.div_ceil(sc.home_income_per))
    }

    /// Scaled province income in force (`scenario_rules.income_scale` above 1 with province
    /// income and a scenario): the points per unit.
    pub fn income_scale(&self) -> Option<u32> {
        let r = &self.rules.scenario_rules;
        (r.province_income && r.income_scale > 1 && self.scenario.is_some()).then_some(r.income_scale)
    }

    /// Scaled province income: `p`'s points this turn before the carried remainder (the
    /// points of the provinces it holds, plus `home_points` per home province held).
    pub fn province_points(&self, p: PlayerId) -> u32 {
        let Some(sc) = &self.scenario else { return 0 };
        let value: u32 = self.owned_by(p).map(|t| sc.points[t as usize]).sum();
        let held = sc.home[p as usize].iter().filter(|&&t| self.owner[t as usize] == p).count() as u32;
        value + held * sc.def.home_points
    }

    /// Walls of `t` for its current holder (`scenario_rules.fortresses` with unit types):
    /// extra defending infantry in every battle for it. 0 elsewhere or when off.
    pub fn walls(&self, t: TerritoryId) -> u32 {
        if !self.rules.scenario_rules.fortresses || !self.units_on() {
            return 0;
        }
        let Some(sc) = &self.scenario else { return 0 };
        let w = sc.walls[t as usize];
        if w == 0 || (sc.walls_home_only[t as usize] && sc.home_of[t as usize] != self.owner[t as usize]) {
            return 0;
        }
        w
    }

    /// The defenders of `t` by type as an attacker meets them: its units plus its walls (as
    /// infantry). For agents' battle estimates.
    pub fn defence_kinds(&self, t: TerritoryId) -> Kinds {
        let mut k = self.kinds_at(t);
        k[0] += self.walls(t);
        k
    }

    /// `armies[t]` plus its walls: the defenders an attacker meets (agents' estimates).
    pub fn defence_armies(&self, t: TerritoryId) -> u32 {
        self.armies[t as usize] + self.walls(t)
    }

    /// A seat's capital: its first home city that is a victory city, else its first home
    /// city, else its first home territory (`None` without a scenario or home).
    pub fn capital_of(&self, p: PlayerId) -> Option<TerritoryId> {
        let sc = self.scenario.as_ref()?;
        let home = &sc.home[p as usize];
        home.iter()
            .copied()
            .find(|&t| sc.city[t as usize] && sc.vp_cities.binary_search(&t).is_ok())
            .or_else(|| home.iter().copied().find(|&t| sc.city[t as usize]))
            .or_else(|| home.first().copied())
    }

    /// Extra garrison room and forage of `t` as a minor's fortress capital
    /// (`scenario_rules.minor_fortress`; 0 elsewhere or when off).
    pub fn fortress_bonus(&self, t: TerritoryId) -> u32 {
        let f = self.rules.scenario_rules.minor_fortress;
        if f == 0 {
            return 0;
        }
        let Some(sc) = &self.scenario else { return 0 };
        let o = self.owner[t as usize] as usize;
        if sc.minor[o] && !sc.rebels[o] && self.capital_of(o as PlayerId) == Some(t) {
            f
        } else {
            0
        }
    }

    /// Is `t` one of `p`'s home provinces (its starting territories in the scenario)?
    pub fn is_home(&self, p: PlayerId, t: TerritoryId) -> bool {
        self.scenario.as_ref().is_some_and(|sc| sc.home[p as usize].binary_search(&t).is_ok())
    }

    /// Is city-only recruiting in force (`scenario_rules.city_recruiting` with a scenario)?
    #[inline]
    pub fn city_recruiting(&self) -> bool {
        self.rules.scenario_rules.city_recruiting && self.scenario.is_some()
    }

    /// Is `t` a city (victory city or recruiting town) of the scenario?
    pub fn is_city(&self, t: TerritoryId) -> bool {
        self.scenario.as_ref().is_some_and(|sc| sc.city[t as usize])
    }

    /// The cost multiplier for `p` placing units on `t`: `None` if it can't (not its
    /// territory; under city-only recruiting, not a city, nor with `home_recruiting` a home
    /// province), `away_cost` (2) for a city outside its home under city-only recruiting, else 1.
    pub fn recruit_factor(&self, p: PlayerId, t: TerritoryId) -> Option<u32> {
        if (t as usize) >= self.owner.len() || self.owner[t as usize] != p {
            return None;
        }
        if !self.city_recruiting() {
            return Some(1);
        }
        let home = self.is_home(p, t);
        if !self.is_city(t) && !(home && self.rules.scenario_rules.home_recruiting) {
            return None;
        }
        Some(if home { 1 } else { self.rules.scenario_rules.away_cost.max(1) })
    }

    /// The territories where `p` may place units (every owned territory unless city-only
    /// recruiting is on).
    pub fn recruit_sites(&self, p: PlayerId) -> Vec<TerritoryId> {
        self.owned_by(p).filter(|&t| self.recruit_factor(p, t).is_some()).collect()
    }

    /// Most infantry the current player can place on `t` from its pool (0 if it can't place
    /// there).
    pub fn place_cap(&self, t: TerritoryId) -> u32 {
        self.recruit_factor(self.current, t).map_or(0, |f| self.pool / f)
    }

    /// The recruiting site of `p` nearest to `t` by steps through `p`'s own territories,
    /// preferring the cheaper (home) site at equal distance, then the lower id; else the
    /// cheapest site anywhere. `None` if `p` has no site.
    pub fn nearest_recruit_site(&self, p: PlayerId, t: TerritoryId) -> Option<TerritoryId> {
        if self.recruit_factor(p, t).is_some() {
            return Some(t);
        }
        let n = self.map.num_territories();
        let mut seen = vec![false; n];
        let mut frontier = vec![t];
        seen[t as usize] = true;
        while !frontier.is_empty() {
            let mut next = Vec::new();
            for &u in &frontier {
                for &m in self.map.neighbours(u) {
                    if !seen[m as usize] && self.owner[m as usize] == p {
                        seen[m as usize] = true;
                        next.push(m);
                    }
                }
            }
            if let Some(best) = next.iter().copied().filter_map(|m| self.recruit_factor(p, m).map(|f| (f, m))).min() {
                return Some(best.1);
            }
            frontier = next;
        }
        self.recruit_sites(p).into_iter().min_by_key(|&m| (self.recruit_factor(p, m).unwrap_or(9), m))
    }

    /// The cost multiplier for `p` building a ship in sea `z` (`None` if it can't: no own
    /// coast, or under city-only recruiting no own city on that sea; 2 if only cities outside
    /// its home touch it).
    pub fn build_factor(&self, z: SeaId, p: PlayerId) -> Option<u32> {
        if self.enemy_fleets_in(z, p) {
            return None;
        }
        self.map.sea_coasts(z).iter().filter_map(|&t| self.recruit_factor(p, t)).min()
    }

    /// Reinforcement points a ship of `kind` costs the current player in sea `z` (the base
    /// cost times `build_factor`; the base cost if it can't build there).
    pub fn build_cost(&self, z: SeaId, kind: ShipKind) -> u32 {
        self.ship_cost(kind) * self.build_factor(z, self.current).unwrap_or(1)
    }

    /// Can the current player still spend its pool (under city-only recruiting a pool may
    /// buy nothing: no city held, or only a point left for a doubled cost)?
    fn can_spend_pool(&self) -> bool {
        let p = self.current;
        if self.pool == 0 {
            return false;
        }
        if !cards::valid_sets(&self.hands[p as usize]).is_empty() {
            return true;
        }
        if self.owned_by(p).any(|t| self.place_cap(t) > 0) {
            return true;
        }
        if self.map.has_seas()
            && (0..self.map.num_seas() as SeaId)
                .any(|z| self.build_factor(z, p).is_some_and(|f| self.buildable_kinds().iter().any(|&k| self.pool >= f * self.ship_cost(k))))
        {
            return true;
        }
        self.reform_open(p).is_some_and(|r| self.pool >= r.cost) || self.appease_max(p) > 0
    }

    /// City-only recruiting: if the pool can't be spent, it is lost and the turn moves on to
    /// attacking. A no-op otherwise (so other rules play exactly as before).
    fn settle_pool<S: EventSink>(&mut self, sink: &mut S) {
        if !self.city_recruiting() || !matches!(self.phase, Phase::Reinforce | Phase::PlaceAfterTrade) {
            return;
        }
        if self.pool > 0 && !self.can_spend_pool() {
            if self.rules.treasury.enabled {
                self.bank(sink);
                return;
            }
            let (p, count) = (self.current, self.pool);
            sink.emit(|| Event::ReinforcementsLost { player: p, count });
            self.pool = 0;
            self.phase = Phase::Attack;
        }
    }

    /// Treasury: keep the rest of the pool (up to the cap) and end placement.
    fn bank<S: EventSink>(&mut self, sink: &mut S) {
        let p = self.current;
        let amount = std::mem::take(&mut self.pool);
        let t = &mut self.treasury[p as usize];
        *t += amount;
        let cap = self.rules.treasury.cap;
        let lost = if cap > 0 && *t > cap { *t - cap } else { 0 };
        *t -= lost;
        let treasury = *t;
        sink.emit(|| Event::Banked { player: p, amount, treasury, lost });
        self.phase = Phase::Attack;
    }

    /// Scenario minor power (`crate::scenario`): no cards, its own income, not placed.
    #[inline]
    pub fn is_minor(&self, p: PlayerId) -> bool {
        self.scenario.as_ref().is_some_and(|sc| sc.minor[p as usize])
    }

    /// The player controlling sea `z`: it has a fleet there and no other player has one
    /// (transports don't count).
    pub fn zone_controller(&self, z: SeaId) -> Option<PlayerId> {
        let mut who = None;
        for sh in self.ships.iter().filter(|s| s.zone == z && s.kind == ShipKind::Fleet) {
            match who {
                None => who = Some(sh.owner),
                Some(o) if o != sh.owner => return None,
                _ => {}
            }
        }
        who
    }

    /// Trade zones `p` gains income from now: it controls the zone and owns a territory on
    /// its coast. (Income is computed at the start of the turn, so that's when it counts.)
    pub fn trade_zones_of(&self, p: PlayerId) -> impl Iterator<Item = (SeaId, u32)> + '_ {
        self.scenario
            .iter()
            .flat_map(|sc| sc.trade.iter().copied())
            .filter(move |&(z, _)| self.zone_controller(z) == Some(p) && self.trade_port(p, z))
    }

    /// Could `p` collect trade zone `z` if it controlled it (a coast on it)?
    pub fn trade_port(&self, p: PlayerId, z: SeaId) -> bool {
        self.map.sea_coasts(z).iter().any(|&t| self.owner[t as usize] == p)
    }

    /// Every trade zone of the scenario: (sea, income).
    pub fn trade_zones(&self) -> Vec<(SeaId, u32)> {
        self.scenario.as_ref().map(|sc| sc.trade.clone()).unwrap_or_default()
    }

    /// Victory cities in play (`scenario_rules.cities_on()`): the scenario's city territories.
    pub fn vp_cities(&self) -> &[TerritoryId] {
        match &self.scenario {
            Some(sc) if self.rules.scenario_rules.cities_on() => &sc.vp_cities,
            _ => &[],
        }
    }

    /// Victory points `p` holds: its victory cities, plus `trade_vp` per trade zone it gains
    /// income from. 0 when victory cities are off.
    pub fn vp(&self, p: PlayerId) -> u32 {
        let r = &self.rules.scenario_rules;
        if !r.cities_on() || self.scenario.is_none() {
            return 0;
        }
        let cities = self.vp_cities().iter().filter(|&&t| self.owner[t as usize] == p).count() as u32;
        let trade = if r.trade_vp > 0 { r.trade_vp * self.trade_zones_of(p).count() as u32 } else { 0 };
        cities + trade
    }

    /// All VP in play (cities plus trade zones times `trade_vp`).
    pub fn vp_total(&self) -> u32 {
        let r = &self.rules.scenario_rules;
        if !r.cities_on() || self.scenario.is_none() {
            return 0;
        }
        self.vp_cities().len() as u32 + r.trade_vp * self.trade_zones().len() as u32
    }

    pub fn trade_income(&self, p: PlayerId) -> u32 {
        self.trade_zones_of(p).map(|(_, v)| v).sum()
    }

    /// The reform `p` can still make (penalty, cost), if any.
    /// The cost is scaled by `scenario_rules.reform_cost_factor`.
    /// Also the nation mechanics' reforms (`reform_kind_open`: decay, reform after defeat).
    pub fn reform_open(&self, p: PlayerId) -> Option<crate::scenario::ReformDef> {
        let f = self.rules.scenario_rules.reform_cost_factor;
        self.reform_kind_open(p).map(|(_, r)| crate::scenario::ReformDef { cost: ((r.cost as f64 * f).round() as u32).max(1), ..r })
    }

    /// Scenario setup: marshals (marshal ruleset) and ships (maps with seas) from the scenario.
    fn init_scenario_forces(&mut self) {
        let sc = self.scenario.clone().expect("scenario");
        if self.marshals_on() {
            let cap = self.rules.marshals.army_cap;
            for (i, &(p, t, units)) in sc.marshals.iter().enumerate() {
                self.marshals.push(Marshal {
                    id: i as MarshalId,
                    owner: p,
                    territory: Some(t),
                    units: units.min(cap),
                    cavalry: 0,
                    artillery: 0,
                    moves_left: 0,
                    movement: 1,
                    supply: 0,
                    pending: 0,
                    wins: 0,
                    away: 0,
                    aboard: false,
                    earned: 0,
                    rookie: 0,
                    rookie_due: false,
                });
            }
        }
        if self.map.has_seas() {
            for &(p, kind, zone) in sc.ships.iter() {
                if kind == ShipKind::Transport && self.rules.naval.squadrons {
                    continue;
                }
                let id = self.next_ship_id;
                self.next_ship_id += 1;
                self.ships.push(Ship::new(id, p, kind, zone));
            }
        }
    }

    /// Armies `p` has on its territories and aboard its transports.
    pub fn army_total(&self, p: PlayerId) -> u32 {
        let land: u32 = (0..self.owner.len()).filter(|&t| self.owner[t] == p).map(|t| self.armies[t]).sum();
        // Standing access: guests count for their own nation, not their host.
        let (hosted, abroad) = if self.rules.nations.access_stay {
            let hosted: u32 = (0..self.owner.len()).filter(|&t| self.owner[t] == p).map(|t| self.guest_units_at(t as TerritoryId)).sum();
            let abroad: u32 = self.marshals.iter().filter(|m| m.owner == p && self.is_guest(m)).map(|m| m.units).sum();
            (hosted, abroad)
        } else {
            (0, 0)
        };
        land - hosted + abroad + self.ships.iter().filter(|s| s.owner == p).map(|s| s.cargo).sum::<u32>()
    }

    pub fn ship(&self, id: ShipId) -> Option<&Ship> {
        self.ships.iter().find(|s| s.id == id)
    }

    fn ship_mut(&mut self, id: ShipId) -> &mut Ship {
        self.ships.iter_mut().find(|s| s.id == id).expect("ship exists")
    }

    /// Does sea `z` hold fleets of a player other than `p`?
    pub fn enemy_fleets_in(&self, z: SeaId, p: PlayerId) -> bool {
        self.ships.iter().any(|s| s.zone == z && s.owner != p && s.kind == ShipKind::Fleet)
    }

    /// Can `p` build in sea `z`: next to a territory `p` owns, and free of enemy fleets?
    /// Under city-only recruiting, an own city must touch the sea (`build_factor`).
    pub fn can_build_in(&self, z: SeaId, p: PlayerId) -> bool {
        self.build_factor(z, p).is_some()
    }

    /// Does a ship of `kind` carry units? Transports, or fleets under `naval.squadrons`.
    pub fn carrier(&self, kind: ShipKind) -> bool {
        if self.rules.naval.squadrons { kind == ShipKind::Fleet } else { kind == ShipKind::Transport }
    }

    /// The kind of ship that carries units (`carrier`).
    pub fn carrier_kind(&self) -> ShipKind {
        if self.rules.naval.squadrons { ShipKind::Fleet } else { ShipKind::Transport }
    }

    /// Units a carrier holds: `naval.squadron_capacity` under squadrons, else
    /// `naval.transport_capacity`.
    pub fn cargo_cap(&self) -> u32 {
        if self.rules.naval.squadrons { self.rules.naval.squadron_capacity } else { self.rules.naval.transport_capacity }
    }

    /// Ship kinds that may be built (no transports under `naval.squadrons`).
    pub fn buildable_kinds(&self) -> &'static [ShipKind] {
        if self.rules.naval.squadrons { &[ShipKind::Fleet] } else { &[ShipKind::Fleet, ShipKind::Transport] }
    }

    pub fn ship_cost(&self, kind: ShipKind) -> u32 {
        match kind {
            ShipKind::Fleet => self.rules.naval.fleet_cost,
            ShipKind::Transport => self.rules.naval.transport_cost,
        }
    }

    pub fn stats(&self) -> PlayerStats {
        let np = self.num_players as usize;
        let mut armies = vec![0u32; np];
        for (t, &o) in self.owner.iter().enumerate() {
            armies[o as usize] += self.armies[t];
        }
        for sh in &self.ships {
            armies[sh.owner as usize] += sh.cargo;
        }
        PlayerStats {
            territories: self.territory_count.clone(),
            armies,
            cards: self.hands.iter().map(|h| h.len() as u32).collect(),
            income: (0..np as u8).map(|p| self.reinforcement(p)).collect(),
            alive: self.alive.clone(),
            treasury: if self.rules.treasury.enabled { self.treasury.clone() } else { Vec::new() },
            income_carry: if self.income_scale().is_some() { self.income_carry.clone() } else { Vec::new() },
        }
    }

    // ------------------------------------------------------------------ legal actions

    pub fn legal_actions(&self) -> Vec<Action> {
        let mut v = Vec::new();
        self.legal_actions_into(&mut v);
        v
    }

    /// Fill `out` with a canonical set of legal actions.
    ///
    /// Where a count can be any number in a range, only representative values are listed
    /// (e.g. 1 or all for placement; min, middle or max for occupying). `apply` still accepts
    /// any legal count, so agents can choose others.
    pub fn legal_actions_into(&self, out: &mut Vec<Action>) {
        out.clear();
        let p = self.current;
        match self.phase {
            Phase::GameOver => {}
            Phase::Respond => {
                if let Some(o) = self.pending_offer() {
                    let from = if o.countered { o.to } else { o.from };
                    out.push(Action::Respond { from, accept: true });
                    out.push(Action::Respond { from, accept: false });
                    self.push_counters(out);
                }
            }
            Phase::AccessEnd => {
                if let Some(marshal) = self.pending_access_end() {
                    out.push(Action::AccessEnd { marshal, stay: false });
                    if self.may_stay_regardless(marshal) {
                        out.push(Action::AccessEnd { marshal, stay: true });
                    }
                }
            }
            Phase::Battle => {
                out.push(Action::ContinueBattle);
                out.push(Action::RetreatBattle);
            }
            Phase::Join => {
                for m in self.join_candidates() {
                    out.push(Action::JoinBattle { marshal: m });
                }
                out.push(Action::ContinueBattle);
            }
            Phase::SetupPlace => {
                for t in self.owned_by(p) {
                    out.push(Action::Place { territory: t, count: 1 });
                }
            }
            Phase::Reinforce | Phase::PlaceAfterTrade | Phase::ForcedTrade => {
                let hand = &self.hands[p as usize];
                let must_trade = match self.phase {
                    Phase::Reinforce => hand.len() >= self.rules.forced_trade_hand,
                    Phase::ForcedTrade => true,
                    _ => false,
                };
                if self.phase != Phase::PlaceAfterTrade {
                    for set in cards::valid_sets(hand) {
                        out.push(Action::TradeCards { cards: set });
                    }
                }
                if !must_trade {
                    self.push_placements(out);
                    self.push_raises(out);
                    self.push_builds(out);
                    self.push_level_ups(out);
                    if self.reform_open(p).is_some_and(|r| self.pool >= r.cost) {
                        out.push(Action::Reform);
                    }
                    self.push_subsidies(out);
                    self.push_offers(out);
                    if self.rules.treasury.enabled && self.pool > 0 {
                        out.push(Action::Bank);
                    }
                    let most = self.appease_max(p);
                    if most > 0 {
                        // 1, enough to be safe this turn, and all that can be paid.
                        let safe = self.appease_needed(p).min(most);
                        out.push(Action::Appease { amount: 1 });
                        if safe > 1 {
                            out.push(Action::Appease { amount: safe });
                        }
                        if most > safe.max(1) {
                            out.push(Action::Appease { amount: most });
                        }
                    }
                }
            }
            Phase::Attack if self.marshals_on() => {
                for from in self.owned_by(p) {
                    let a = self.attack_units(from);
                    if a == 0 {
                        continue;
                    }
                    let battle = self.garrison_battles();
                    for &to in self.map.neighbours(from) {
                        if self.owner[to as usize] != p && !self.attack_blocked(p, to) {
                            // Garrison battles: one action opens the battle; `blitz` is listed
                            // (what every agent plays as its garrison attack), `attack` is the same.
                            if !battle {
                                out.push(Action::Attack { from, to, dice: a.min(3) as u8 });
                            }
                            out.push(Action::Blitz { from, to });
                        }
                    }
                }
                self.push_marches(out);
                self.push_marches_through(out);
                self.push_naval(out);
                self.push_level_ups(out);
                self.push_offers(out);
                for with in self.breakable_partners(p) {
                    out.push(Action::BreakTreaty { with });
                }
                out.push(Action::EndAttack);
            }
            Phase::Attack => {
                for from in self.owned_by(p) {
                    let a = self.armies[from as usize];
                    if a < 2 {
                        continue;
                    }
                    for &to in self.map.neighbours(from) {
                        if self.owner[to as usize] != p && !self.attack_blocked(p, to) {
                            out.push(Action::Attack { from, to, dice: (a - 1).min(3) as u8 });
                            out.push(Action::Blitz { from, to });
                        }
                    }
                }
                self.push_naval(out);
                self.push_offers(out);
                for with in self.breakable_partners(p) {
                    out.push(Action::BreakTreaty { with });
                }
                out.push(Action::EndAttack);
            }
            Phase::Occupy { from, min, .. } => {
                let max = self.occupy_max(from);
                let min = min.min(max);
                let mid = (min + max) / 2;
                out.push(Action::Occupy { count: max });
                if self.units_on() {
                    // Typed mixes of the maximum (the first is the default, `occupy`).
                    for k in units::candidate_mixes(&self.movable_kinds(from), max).into_iter().skip(1) {
                        out.push(Action::OccupyUnits { units: k });
                    }
                }
                if mid != max && mid != min {
                    out.push(Action::Occupy { count: mid });
                }
                if min != max {
                    out.push(Action::Occupy { count: min });
                }
            }
            Phase::Fortify if self.marshals_on() => {
                // Garrison units only, one step, up to the destination's garrison room.
                for from in self.owned_by(p) {
                    for &to in self.map.neighbours(from) {
                        if self.owner[to as usize] != p {
                            continue;
                        }
                        let all = self.fortify_max(from, to);
                        if all == 0 {
                            continue;
                        }
                        out.push(Action::Fortify { from, to, count: all });
                        if self.units_on() {
                            for k in units::candidate_mixes(&self.attack_kinds(from), all).into_iter().skip(1) {
                                out.push(Action::FortifyUnits { from, to, units: k });
                            }
                        }
                        let half = all.div_ceil(2);
                        if half != all {
                            out.push(Action::Fortify { from, to, count: half });
                        }
                    }
                }
                self.push_level_ups(out);
                out.push(Action::EndTurn);
            }
            Phase::Fortify => {
                let comp = match self.rules.fortify {
                    FortifyMode::Connected => Some(self.owned_components(p)),
                    FortifyMode::Adjacent => None,
                };
                for from in self.owned_by(p) {
                    let a = self.armies[from as usize];
                    if a < 2 {
                        continue;
                    }
                    let push = |out: &mut Vec<Action>, to: TerritoryId| {
                        let all = a - 1;
                        out.push(Action::Fortify { from, to, count: all });
                        let half = all.div_ceil(2);
                        if half != all {
                            out.push(Action::Fortify { from, to, count: half });
                        }
                    };
                    match &comp {
                        None => {
                            for &to in self.map.neighbours(from) {
                                if self.owner[to as usize] == p {
                                    push(out, to);
                                }
                            }
                        }
                        Some(c) => {
                            let cf = c[from as usize];
                            for to in self.owned_by(p) {
                                if to != from && c[to as usize] == cf {
                                    push(out, to);
                                }
                            }
                        }
                    }
                }
                out.push(Action::EndTurn);
            }
        }
    }

    fn push_placements(&self, out: &mut Vec<Action>) {
        let p = self.current;
        for t in self.owned_by(p) {
            // All that the pool buys there (the pool itself unless city-only recruiting
            // doubles the cost), and 1.
            let max = self.place_cap(t);
            if max == 0 {
                continue;
            }
            out.push(Action::Place { territory: t, count: max });
            if max > 1 {
                out.push(Action::Place { territory: t, count: 1 });
            }
        }
    }

    fn push_raises(&self, out: &mut Vec<Action>) {
        if !self.units_on() {
            return;
        }
        let p = self.current;
        for unit in [UnitKind::Cavalry, UnitKind::Artillery] {
            if self.pool < self.unit_cost(unit) {
                continue;
            }
            for t in self.owned_by(p) {
                if self.recruit_factor(p, t).is_some_and(|f| self.pool >= f * self.unit_cost(unit)) {
                    out.push(Action::Raise { territory: t, unit, count: 1 });
                }
            }
        }
    }

    fn push_level_ups(&self, out: &mut Vec<Action>) {
        let r = &self.rules.marshals;
        for m in self.marshals.iter().filter(|m| m.owner == self.current && m.pending > 0 && m.territory.is_some()) {
            if m.movement < r.movement_max {
                out.push(Action::LevelUp { marshal: m.id, skill: Skill::Movement });
            }
            if m.supply < r.supply_max {
                out.push(Action::LevelUp { marshal: m.id, skill: Skill::Supply });
            }
        }
    }

    fn push_marches(&self, out: &mut Vec<Action>) {
        for m in self.marshals.iter().filter(|m| m.owner == self.current && m.moves_left > 0) {
            let Some(from) = m.territory else { continue };
            for &to in self.map.neighbours(from) {
                let o = self.owner[to as usize];
                let stay = self.can_stay(self.current, to);
                if o == self.current || (self.march_attackers(m.id) > 0 && (stay || !self.attack_blocked(self.current, to))) {
                    out.push(Action::MarchArmy { marshal: m.id, to });
                }
            }
        }
    }

    fn push_builds(&self, out: &mut Vec<Action>) {
        let p = self.current;
        for z in 0..self.map.num_seas() as SeaId {
            if self.can_build_in(z, p) {
                for &kind in self.buildable_kinds() {
                    if self.pool >= self.build_cost(z, kind) {
                        out.push(Action::Build { zone: z, ship_kind: kind });
                    }
                }
            }
        }
    }

    /// Load (1 or as many as fit), move one zone, and unload, for the current player's ships;
    /// then the phase 4 actions (`push_sea`: groups, embarking).
    fn push_naval(&self, out: &mut Vec<Action>) {
        let p = self.current;
        let cap = self.cargo_cap();
        let marshals = self.marshals_on();
        for sh in self.ships.iter().filter(|s| s.owner == p) {
            if self.carrier(sh.kind) {
                if !sh.moved && sh.cargo < cap && sh.marshal.is_none() {
                    for &t in self.map.sea_coasts(sh.zone) {
                        if self.owner[t as usize] != p {
                            continue;
                        }
                        let free = if marshals { units::total(&self.load_kinds(t)) } else { self.armies[t as usize].saturating_sub(1) };
                        if free == 0 {
                            continue;
                        }
                        let k = (cap - sh.cargo).min(free);
                        out.push(Action::Load { ship: sh.id, from: t, count: k });
                        if self.units_on() {
                            for mix in units::candidate_mixes(&self.load_kinds(t), k).into_iter().skip(1) {
                                out.push(Action::LoadUnits { ship: sh.id, from: t, units: mix });
                            }
                        }
                        if k > 1 {
                            out.push(Action::Load { ship: sh.id, from: t, count: 1 });
                        }
                    }
                }
                // An army's landing is offered once, by its first transport.
                let army_rep = sh.marshal.is_none_or(|m| self.army_ships(m).first() == Some(&sh.id));
                if (sh.cargo > 0 || sh.marshal.is_some()) && sh.loaded_turn != self.turn && army_rep {
                    for &t in self.map.sea_coasts(sh.zone) {
                        if (!marshals && !self.at_peace(p, self.owner[t as usize])) || self.check_landing(&self.unload_set(sh.id), t).is_ok() {
                            out.push(Action::Unload { ship: sh.id, to: t });
                        }
                    }
                }
            }
            if sh.moves_left > 0 && !sh.marshal.is_some_and(|m| self.army_ships(m).len() > 1) {
                for &z in self.map.sea_neighbours(sh.zone) {
                    if sh.kind == ShipKind::Fleet || !self.enemy_fleets_in(z, p) {
                        out.push(Action::MoveShip { ship: sh.id, to: z });
                    }
                }
            }
        }
        self.push_sea(out);
    }

    /// Connected-component label for each territory owned by `p` (`u16::MAX` for others).
    pub fn owned_components(&self, p: PlayerId) -> Vec<u16> {
        let n = self.map.num_territories();
        let mut comp = vec![u16::MAX; n];
        let mut next = 0u16;
        let mut stack = Vec::new();
        for start in 0..n {
            if self.owner[start] != p || comp[start] != u16::MAX {
                continue;
            }
            comp[start] = next;
            stack.push(start as TerritoryId);
            while let Some(t) = stack.pop() {
                for &m in self.map.neighbours(t) {
                    let mi = m as usize;
                    if self.owner[mi] == p && comp[mi] == u16::MAX {
                        comp[mi] = next;
                        stack.push(m);
                    }
                }
            }
            next += 1;
        }
        comp
    }

    // ------------------------------------------------------------------ validation

    pub fn check(&self, action: &Action) -> Result<(), IllegalAction> {
        let err = |reason| Err(IllegalAction { action: *action, phase: self.phase.name(), reason });
        let p = self.current;
        let own = |t: TerritoryId| (t as usize) < self.owner.len() && self.owner[t as usize] == p;
        let valid_t = |t: TerritoryId| (t as usize) < self.owner.len();
        if let Some(r) = self.check_sea(action) {
            return r.or_else(|m| err(m));
        }
        match (self.phase, *action) {
            (Phase::GameOver, _) => err("game is over"),
            (Phase::Respond, Action::Respond { from, .. }) => match self.pending_offer() {
                Some(o) if !o.countered && o.from == from => Ok(()),
                Some(o) if o.countered && o.to == from => Ok(()),
                _ => err("no offer from that power is waiting"),
            },
            (Phase::Respond, Action::Counter { from, deal, rounds, payment }) => match self.pending_offer() {
                Some(o) if o.from == from => match self.counter_blocked(deal, rounds, payment) {
                    Some(m) => err(m),
                    None => Ok(()),
                },
                _ => err("no offer from that power is waiting"),
            },
            (Phase::Respond, _) => err("an offer waits for its answer (respond)"),
            (Phase::AccessEnd, Action::AccessEnd { marshal, stay }) => {
                if self.pending_access_end() != Some(marshal) {
                    err("that army has no access decision waiting")
                } else if stay && !self.may_stay_regardless(marshal) {
                    err("that army can't stay regardless (no units, or the host's last territory)")
                } else {
                    Ok(())
                }
            }
            (Phase::AccessEnd, _) => err("a guest army must choose to leave or stay (access_end)"),
            (Phase::Reinforce | Phase::PlaceAfterTrade | Phase::Attack, Action::Offer { to, deal, rounds, payment }) => {
                if self.phase == Phase::Reinforce && self.hands[p as usize].len() >= self.rules.forced_trade_hand {
                    err("must trade cards first")
                } else {
                    match self.offer_blocked(p, to, deal, rounds, payment) {
                        Some(m) => err(m),
                        None => Ok(()),
                    }
                }
            }
            (Phase::Attack, Action::BreakTreaty { with }) => {
                if self.breakable_partners(p).contains(&with) {
                    Ok(())
                } else {
                    err("no treaty to break with that power (or breaking is off)")
                }
            }
            (Phase::Attack, Action::MarchThrough { marshal, via, to }) => self.check_march_through(marshal, via, to).or_else(|m| err(m)),
            (Phase::SetupPlace, Action::Place { territory, count }) => {
                if !own(territory) {
                    err("not your territory")
                } else if count == 0 || count > self.setup_pool[p as usize] {
                    err("bad count")
                } else {
                    Ok(())
                }
            }
            (Phase::Reinforce | Phase::ForcedTrade, Action::TradeCards { cards }) => {
                let hand = &self.hands[p as usize];
                let [a, b, c] = cards;
                if a == b || b == c || a == c {
                    return err("duplicate card index");
                }
                if cards.iter().any(|&i| i as usize >= hand.len()) {
                    return err("card index out of range");
                }
                if !cards::is_set([hand[a as usize], hand[b as usize], hand[c as usize]]) {
                    return err("not a valid set");
                }
                Ok(())
            }
            (Phase::Reinforce | Phase::PlaceAfterTrade, Action::Place { territory, count }) => {
                if self.phase == Phase::Reinforce
                    && self.hands[p as usize].len() >= self.rules.forced_trade_hand
                {
                    err("must trade cards first")
                } else if !own(territory) {
                    err("not your territory")
                } else if self.recruit_factor(p, territory).is_none() {
                    err("units are recruited only in cities")
                } else if count == 0 || count > self.place_cap(territory) {
                    err("bad count")
                } else {
                    Ok(())
                }
            }
            (Phase::Reinforce | Phase::PlaceAfterTrade, Action::Raise { territory, unit, count }) => {
                if !self.units_on() {
                    err("unit types are off")
                } else if self.phase == Phase::Reinforce
                    && self.hands[p as usize].len() >= self.rules.forced_trade_hand
                {
                    err("must trade cards first")
                } else if !own(territory) {
                    err("not your territory")
                } else if self.recruit_factor(p, territory).is_none() {
                    err("units are recruited only in cities")
                } else if count == 0
                    || count.saturating_mul(self.unit_cost(unit)).saturating_mul(self.recruit_factor(p, territory).unwrap_or(1)) > self.pool
                {
                    err("bad count (not enough reinforcements)")
                } else {
                    Ok(())
                }
            }
            (Phase::Occupy { from, min, .. }, Action::OccupyUnits { units: k }) => {
                let n = units::total(&k);
                if !self.units_on() {
                    err("unit types are off")
                } else if !units::within(&k, &self.movable_kinds(from)) {
                    err("those units aren't in the attacking garrison (one stays behind)")
                } else if n == 0 || n > self.rules.marshals.garrison_cap || n < min.min(self.occupy_max(from)) {
                    err("bad occupy count (at least the dice used, at most the garrison cap)")
                } else {
                    Ok(())
                }
            }
            (Phase::Fortify, Action::FortifyUnits { from, to, units: k }) => {
                if !self.units_on() {
                    err("unit types are off")
                } else if !own(from) || !own(to) || !self.map.adjacent(from, to) {
                    err("garrisons fortify one step, between your own territories")
                } else if units::total(&k) == 0 || !units::within(&k, &self.attack_kinds(from)) || units::total(&k) > self.garrison_room(to) {
                    err("bad fortify mix (free garrison units, destination garrison room)")
                } else {
                    Ok(())
                }
            }
            (Phase::Attack, Action::Attack { from, to, .. } | Action::Blitz { from, to }) => {
                if !own(from) {
                    return err("attack from territory you don't own");
                }
                if !valid_t(to) || self.owner[to as usize] == p {
                    return err("target is own territory");
                }
                if !self.map.adjacent(from, to) {
                    return err("not adjacent");
                }
                if self.attack_blocked(p, to) {
                    return err("at peace with its owner (a treaty)");
                }
                let a = self.attack_units(from);
                if a == 0 {
                    return err(if self.marshals_on() {
                        "no garrison units free to attack (an army attacks with march_army)"
                    } else {
                        "need at least 2 armies to attack"
                    });
                }
                if let Action::Attack { dice, .. } = action {
                    if *dice == 0 || *dice as u32 > a.min(3) {
                        return err("bad dice count");
                    }
                }
                Ok(())
            }
            (Phase::Attack, Action::EndAttack) => Ok(()),
            (Phase::Reinforce | Phase::PlaceAfterTrade, Action::Appease { amount }) => {
                if self.phase == Phase::Reinforce && self.hands[p as usize].len() >= self.rules.forced_trade_hand {
                    err("must trade cards first")
                } else if amount == 0 || amount > self.appease_max(p) {
                    err("bad appease amount")
                } else {
                    Ok(())
                }
            }
            (Phase::Reinforce | Phase::PlaceAfterTrade, Action::Subsidy { to, amount }) => {
                if self.phase == Phase::Reinforce && self.hands[p as usize].len() >= self.rules.forced_trade_hand {
                    err("must trade cards first")
                } else {
                    self.check_subsidy(to, amount).or_else(|m| err(m))
                }
            }
            (Phase::Reinforce | Phase::PlaceAfterTrade, Action::Reform) => {
                if self.phase == Phase::Reinforce && self.hands[p as usize].len() >= self.rules.forced_trade_hand {
                    err("must trade cards first")
                } else {
                    match self.reform_open(p) {
                        None => err("no reform to make"),
                        Some(r) if self.pool < r.cost => err("not enough reinforcements"),
                        Some(_) => Ok(()),
                    }
                }
            }
            (Phase::Reinforce | Phase::PlaceAfterTrade, Action::Build { zone, ship_kind: kind }) => {
                if self.phase == Phase::Reinforce
                    && self.hands[p as usize].len() >= self.rules.forced_trade_hand
                {
                    err("must trade cards first")
                } else if zone as usize >= self.map.num_seas() {
                    err("no such sea")
                } else if !self.buildable_kinds().contains(&kind) {
                    err("squadrons: only fleets are built (they carry troops)")
                } else if !self.can_build_in(zone, p) {
                    err("build next to your own coast, away from enemy fleets")
                } else if self.pool < self.build_cost(zone, kind) {
                    err("not enough reinforcements")
                } else {
                    Ok(())
                }
            }
            (Phase::Attack, Action::Load { ship, from, count }) => {
                let Some(sh) = self.ship(ship).filter(|s| s.owner == p) else { return err("not your ship") };
                if !self.carrier(sh.kind) {
                    err("only transports (or squadrons) carry armies")
                } else if sh.moved {
                    err("transport has already moved")
                } else if !own(from) || !self.map.is_coast(from, sh.zone) {
                    err("load from your own territory on the transport's coast")
                } else if sh.marshal.is_some() {
                    err("an army is aboard")
                } else if count == 0 || sh.cargo + count > self.cargo_cap() {
                    err("bad load count")
                } else if count >= self.armies[from as usize] {
                    err("must leave one army behind")
                } else if self.marshals_on() && count > units::total(&self.load_kinds(from)) {
                    err("only free garrison units board (an army boards with embark)")
                } else {
                    Ok(())
                }
            }
            (Phase::Attack, Action::MoveShip { ship, to }) => {
                let Some(sh) = self.ship(ship).filter(|s| s.owner == p) else { return err("not your ship") };
                if sh.moves_left == 0 {
                    err("ship has no moves left")
                } else if sh.marshal.is_some_and(|m| self.army_ships(m).len() > 1) {
                    err("an army's transports move together (move_group)")
                } else if to as usize >= self.map.num_seas() || !self.map.sea_neighbours(sh.zone).contains(&to) {
                    err("not an adjacent sea")
                } else if sh.kind == ShipKind::Transport && self.enemy_fleets_in(to, p) {
                    err("transports can't enter a sea with enemy fleets")
                } else {
                    Ok(())
                }
            }
            (Phase::Attack, Action::Unload { ship, to }) if self.marshals_on() => {
                if self.ship(ship).filter(|s| s.owner == p).is_none() {
                    return err("not your ship");
                }
                self.check_landing(&self.unload_set(ship), to).or_else(|m| err(m))
            }
            (Phase::Attack, Action::Unload { ship, to }) => {
                let Some(sh) = self.ship(ship).filter(|s| s.owner == p) else { return err("not your ship") };
                if sh.cargo == 0 {
                    err("nothing to unload")
                } else if sh.loaded_turn == self.turn {
                    err("can't unload in the turn of loading")
                } else if !valid_t(to) || !self.map.is_coast(to, sh.zone) {
                    err("not a coast of the transport's sea")
                } else if self.attack_blocked(p, to) {
                    err("at peace with its owner (a treaty)")
                } else {
                    Ok(())
                }
            }
            (Phase::Occupy { from, min, .. }, Action::Occupy { count }) if self.marshals_on() => {
                // Counts above the garrison room are clamped (so agents unaware of the caps stay
                // legal); below the dice used is not allowed.
                if count == 0 || count < min.min(self.occupy_max(from)) {
                    err("bad occupy count")
                } else {
                    Ok(())
                }
            }
            (Phase::Occupy { from, min, .. }, Action::Occupy { count }) => {
                if count < min || count > self.armies[from as usize] - 1 {
                    err("bad occupy count")
                } else {
                    Ok(())
                }
            }
            (Phase::Fortify, Action::Fortify { from, to, count }) if self.marshals_on() => {
                if !own(from) || !own(to) || !self.map.adjacent(from, to) {
                    err("garrisons fortify one step, between your own territories")
                } else if count == 0 || count > self.fortify_max(from, to) {
                    err("bad fortify count (free garrison units, destination garrison room)")
                } else {
                    Ok(())
                }
            }
            (Phase::Fortify, Action::Fortify { from, to, count }) => {
                if !own(from) || !own(to) || from == to {
                    return err("fortify between your own distinct territories");
                }
                if count == 0 || count >= self.armies[from as usize] {
                    return err("bad fortify count");
                }
                let ok = match self.rules.fortify {
                    FortifyMode::Adjacent => self.map.adjacent(from, to),
                    FortifyMode::Connected => {
                        let c = self.owned_components(p);
                        c[from as usize] == c[to as usize]
                    }
                };
                if ok { Ok(()) } else { err("territories not connected") }
            }
            (Phase::Fortify, Action::EndTurn) => Ok(()),
            (Phase::Battle, Action::RetreatBattle) if self.battle.as_ref().is_some_and(|b| b.landing.is_some()) => {
                err("a landing can't retreat")
            }
            (Phase::Battle, Action::ContinueBattle | Action::RetreatBattle) if self.battle.is_some() => Ok(()),
            (Phase::Join, Action::ContinueBattle) if self.battle.is_some() => Ok(()),
            (Phase::Join, Action::JoinBattle { marshal }) if self.battle.is_some() => {
                if self.join_candidates().contains(&marshal) {
                    Ok(())
                } else {
                    err("that army can't join: not yours, already in, out of reach or no units to spare")
                }
            }
            (Phase::Attack, Action::MarchArmy { marshal, to }) if self.marshals_on() => {
                let Some(m) = self.marshals.get(marshal as usize).filter(|m| m.owner == p) else {
                    return err("not your marshal");
                };
                let Some(from) = m.territory else { return err("marshal is away") };
                if m.moves_left == 0 {
                    err("army has no marches left")
                } else if !valid_t(to) || !self.map.adjacent(from, to) {
                    err("not adjacent")
                } else if !own(to) && self.march_attackers(marshal) == 0 {
                    err("army has no units to attack with (one stays behind to hold its territory)")
                } else if self.can_stay(p, to) {
                    Ok(())
                } else if self.attack_blocked(p, to) {
                    err("at peace with its owner or with an army there (a treaty)")
                } else {
                    Ok(())
                }
            }
            (
                Phase::Reinforce | Phase::PlaceAfterTrade | Phase::Attack | Phase::Fortify,
                Action::LevelUp { marshal, skill },
            ) if self.marshals_on() => {
                let Some(m) = self.marshals.get(marshal as usize).filter(|m| m.owner == p) else {
                    return err("not your marshal");
                };
                let r = &self.rules.marshals;
                if self.phase == Phase::Reinforce && self.hands[p as usize].len() >= self.rules.forced_trade_hand {
                    err("must trade cards first")
                } else if m.pending == 0 || m.territory.is_none() {
                    err("no level to spend")
                } else if (skill == Skill::Movement && m.movement >= r.movement_max)
                    || (skill == Skill::Supply && m.supply >= r.supply_max)
                {
                    err("skill already at its maximum")
                } else {
                    Ok(())
                }
            }
            _ => err("action not allowed in this phase"),
        }
    }

    // ------------------------------------------------------------------ apply

    /// Check and apply an action. Consequences are reported to `sink`.
    pub fn apply<D: Dice + ?Sized, S: EventSink>(
        &mut self,
        action: Action,
        dice: &mut D,
        sink: &mut S,
    ) -> Result<(), IllegalAction> {
        self.check(&action)?;
        // Replays: armies whose size changed (musters, losses, attrition, boarding, ...) are
        // reported after the action as `army_size`, when someone listens.
        let before: Option<Vec<(u32, u32, u32)>> = (sink.enabled() && !self.marshals.is_empty())
            .then(|| self.marshals.iter().map(|m| (m.units, m.cavalry, m.artillery)).collect());
        self.apply_checked(action, dice, sink);
        if let Some(before) = before {
            let typed = self.units_on();
            for (i, m) in self.marshals.iter().enumerate() {
                let now = (m.units, m.cavalry, m.artillery);
                if before.get(i).is_some_and(|&b| b != now) && m.territory.is_some() {
                    let (player, marshal, units) = (m.owner, m.id, m.units);
                    let kinds = typed.then(|| [m.units - m.cavalry - m.artillery, m.cavalry, m.artillery]);
                    sink.emit(|| Event::ArmySize { player, marshal, units, kinds });
                }
            }
        }
        Ok(())
    }

    fn apply_checked<D: Dice + ?Sized, S: EventSink>(&mut self, action: Action, dice: &mut D, sink: &mut S) {
        let p = self.current;
        self.note_opposition(&action);
        // Uprisings (phase 5b): walking into rebels who side with you is no fight.
        if let Some(t) = self.liberation_target(&action) {
            if self.liberate(t, sink) {
                self.finish(EndReason::Conquest, sink);
                return;
            }
            if matches!(action, Action::Attack { .. } | Action::Blitz { .. }) {
                return;
            }
        }
        match (self.phase, action) {
            (Phase::SetupPlace, Action::Place { territory, count }) => {
                self.armies[territory as usize] += count;
                self.setup_pool[p as usize] -= count;
                sink.emit(|| Event::Placed { player: p, territory, count, source: PlaceSource::Pool, unit: None });
                match self.next_setup_player(p) {
                    Some(n) => self.current = n,
                    None => {
                        self.round = 1;
                        self.init_marshals(sink);
                        self.start_turn(0, sink);
                    }
                }
            }
            (_, Action::TradeCards { cards }) => {
                self.trade(cards, sink);
                if self.phase == Phase::ForcedTrade
                    && self.hands[p as usize].len() < self.rules.forced_trade_hand
                {
                    self.phase = if self.pool > 0 { Phase::PlaceAfterTrade } else { Phase::Attack };
                }
                self.settle_pool(sink);
            }
            (_, Action::Place { territory, count }) => {
                let cost = count * self.recruit_factor(p, territory).expect("checked");
                if self.marshals_on() {
                    self.muster(territory, INF, count, PlaceSource::Pool, true, sink);
                } else {
                    self.armies[territory as usize] += count;
                    sink.emit(|| Event::Placed { player: p, territory, count, source: PlaceSource::Pool, unit: None });
                }
                self.pool -= cost;
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
                self.settle_pool(sink);
            }
            (_, Action::Raise { territory, unit, count }) => {
                let cost = count * self.unit_cost(unit) * self.recruit_factor(p, territory).expect("checked");
                self.muster(territory, unit.index(), count, PlaceSource::Pool, true, sink);
                self.pool -= cost;
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
                self.settle_pool(sink);
            }
            (_, Action::Attack { from, to, .. } | Action::Blitz { from, to }) if self.garrison_battles() => {
                self.start_garrison_battle(from, to, dice, sink)
            }
            (_, Action::Attack { from, to, .. }) if self.units_on() => self.skirmish(from, to, false, dice, sink),
            (_, Action::Blitz { from, to }) if self.units_on() => self.skirmish(from, to, true, dice, sink),
            (_, Action::Attack { from, to, dice: n }) => {
                let def = self.armies[to as usize].min(2) as u8;
                let defender = self.defending_marshal(to);
                let (al, dl) = dice.roll(n, def);
                self.armies[from as usize] -= al as u32;
                self.armies[to as usize] -= dl as u32;
                self.fix_units(to);
                sink.emit(|| Event::Battle {
                    from,
                    to,
                    attacker_losses: al as u32,
                    defender_losses: dl as u32,
                    rolls: 1,
                    by_unit: None,
                    landing: false,
                    phases: Vec::new(),
                });
                if defender.is_some() {
                    let won = self.armies[to as usize] == 0;
                    sink.emit(|| Event::ArmyBattle { attacker: None, defender, attacker_won: won });
                }
                if self.armies[to as usize] == 0 {
                    let min = (n as u32).min(self.attack_units(from));
                    self.conquer(from, to, min, sink);
                }
            }
            (_, Action::Blitz { from, to }) => {
                let defender = self.defending_marshal(to);
                let (al, dl, rolls) = dice.blitz(self.attack_units(from), self.armies[to as usize]);
                self.armies[from as usize] -= al;
                self.armies[to as usize] -= dl;
                self.fix_units(to);
                sink.emit(|| Event::Battle { from, to, attacker_losses: al, defender_losses: dl, rolls, by_unit: None, landing: false, phases: Vec::new() });
                let won = self.armies[to as usize] == 0;
                if let Some(d) = defender {
                    sink.emit(|| Event::ArmyBattle { attacker: None, defender, attacker_won: won });
                    if !won {
                        self.award_win(d, sink);
                    }
                }
                if won {
                    let min = 3.min(self.attack_units(from));
                    self.conquer(from, to, min, sink);
                }
            }
            (_, Action::EndAttack) => self.phase = Phase::Fortify,
            (Phase::Occupy { from, to, .. }, Action::Occupy { count }) => {
                let count = if self.marshals_on() { count.min(self.occupy_max(from)) } else { count };
                self.finish_occupy(from, to, count, sink);
            }
            (Phase::Occupy { from, to, .. }, Action::OccupyUnits { units: k }) => self.finish_occupy_kinds(from, to, k, sink),
            (_, Action::Fortify { from, to, count }) if self.units_on() => {
                let k = units::pick_moving(&self.attack_kinds(from), count);
                self.fortify_kinds(from, to, k, dice, sink);
            }
            (_, Action::FortifyUnits { from, to, units: k }) => self.fortify_kinds(from, to, k, dice, sink),
            (_, Action::Fortify { from, to, count }) => {
                self.armies[from as usize] -= count;
                self.armies[to as usize] += count;
                sink.emit(|| Event::Moved { player: p, from, to, count, units: None });
                self.end_turn(dice, sink);
            }
            (_, Action::EndTurn) => self.end_turn(dice, sink),
            (_, Action::Reform) => {
                let cost = self.reform_open(p).expect("checked").cost;
                let (kind, _) = self.reform_kind_open(p).expect("checked");
                self.pool -= cost;
                let chance = self.rules.scenario_rules.reform_success;
                // Risky reform: a roll on the dice (no roll at all when certain, so default
                // games draw the same dice as before).
                let failed = chance < 1.0 && (dice.below(1_000_000) as f64) >= chance * 1_000_000.0;
                let militia = if failed { 0 } else { self.reform_done(p, kind) };
                self.pool += militia;
                let kind = (kind != crate::politics::ReformKind::Standard).then_some(kind);
                sink.emit(|| Event::Reformed { player: p, cost, failed, reform: kind, militia });
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
            }
            (_, Action::Subsidy { to, amount }) => {
                self.pay_subsidy(to, amount, sink);
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
                self.settle_pool(sink);
            }
            (_, Action::Appease { amount }) => {
                self.pool -= amount;
                self.unrest[p as usize] -= amount;
                let level = self.unrest[p as usize];
                sink.emit(|| Event::Appeased { player: p, amount, level });
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
                self.settle_pool(sink);
            }
            (_, Action::Build { zone, ship_kind: kind }) => {
                self.pool -= self.build_cost(zone, kind);
                let id = self.next_ship_id;
                self.next_ship_id += 1;
                self.ships.push(Ship::new(id, p, kind, zone));
                sink.emit(|| Event::ShipBuilt { player: p, ship: id, ship_kind: kind, zone });
                if kind == ShipKind::Fleet {
                    // No enemy fleets can be here, but unescorted enemy transports are sunk.
                    self.naval_combat(zone, dice, sink);
                }
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
                self.settle_pool(sink);
            }
            (_, Action::Load { ship, from, count }) if self.marshals_on() => {
                let k = units::pick_moving(&self.load_kinds(from), count);
                self.load_units(ship, from, k, sink);
            }
            (_, Action::LoadUnits { ship, from, units: k }) => self.load_units(ship, from, k, sink),
            (_, Action::Embark { marshal, ship }) => self.embark(marshal, ship, sink),
            (_, Action::MoveGroup { ship, to }) => self.move_group(ship, to, dice, sink),
            (_, Action::JoinGroup { ship, into }) => self.join_group(ship, into, sink),
            (_, Action::SplitShip { ship }) => self.detach(ship, sink),
            (_, Action::UnloadGroup { ship, to }) => {
                let set = self.unload_group_set(ship);
                self.land(set, to, dice, sink);
            }
            (_, Action::Unload { ship, to }) if self.marshals_on() => {
                let set = self.unload_set(ship);
                self.land(set, to, dice, sink);
            }
            (_, Action::Bank) => self.bank(sink),
            (_, Action::Offer { to, deal, rounds, payment }) => self.make_offer(to, deal, rounds, payment, sink),
            (_, Action::Respond { accept, .. }) => {
                self.answer_offer(accept, sink);
                self.settle_pool(sink);
            }
            (_, Action::Counter { deal, rounds, payment, .. }) => self.counter_offer(deal, rounds, payment, sink),
            (_, Action::AccessEnd { marshal, stay }) => {
                self.access_choice(marshal, stay, dice, sink);
                if self.phase != Phase::AccessEnd && self.phase != Phase::GameOver {
                    self.settle_pool(sink);
                }
            }
            (_, Action::BreakTreaty { with }) => self.break_treaty(with, sink),
            (_, Action::MarchThrough { marshal, to, .. }) => {
                // Two marches: the step through `via`, then the march into `to` as usual.
                self.marshals[marshal as usize].moves_left -= 1;
                self.march(marshal, to, dice, sink);
            }
            (_, Action::Load { ship, from, count }) => {
                let k0 = self.kinds_at(from);
                self.armies[from as usize] -= count;
                self.fix_units(from);
                let units = self.units_on().then(|| {
                    let mut k = k0;
                    units::sub(&mut k, &self.kinds_at(from));
                    k
                });
                let turn = self.turn;
                let sh = self.ship_mut(ship);
                sh.cargo += count;
                sh.units[0] += count;
                sh.loaded_turn = turn;
                sink.emit(|| Event::Loaded { player: p, ship, from, count, units });
            }
            (_, Action::MoveShip { ship, to }) => {
                self.detach(ship, sink);
                let sh = self.ship_mut(ship);
                let (from, kind) = (sh.zone, sh.kind);
                sh.zone = to;
                sh.moves_left -= 1;
                sh.moved = true;
                sink.emit(|| Event::ShipMoved { player: p, ship, from, to });
                if kind == ShipKind::Fleet {
                    if self.enemy_fleets_in(to, p) {
                        self.ship_mut(ship).moves_left = 0;
                    }
                    self.naval_combat(to, dice, sink);
                }
            }
            (_, Action::Unload { ship, to }) => self.unload(ship, to, dice, sink),
            (_, Action::MarchArmy { marshal, to }) => self.march(marshal, to, dice, sink),
            (Phase::Join, Action::ContinueBattle) => self.begin_fighting(dice, sink),
            (_, Action::ContinueBattle) => self.fight_round(dice, sink),
            (_, Action::JoinBattle { marshal }) => {
                let b = self.battle.as_ref().expect("in battle");
                let to = b.to;
                let t = self.marshals[marshal as usize].territory.expect("checked");
                let count = self.spare_units(marshal);
                let k = self.commit_kinds(marshal, count);
                let typed = self.units_on();
                self.marshals[marshal as usize].moves_left = 0;
                let bm = self.battle.as_mut().unwrap();
                bm.attackers.push((marshal, t, count));
                if typed {
                    bm.attacker_units.push(k);
                }
                sink.emit(|| Event::ArmyJoined { player: p, marshal, from: t, to, count });
                if self.join_candidates().is_empty() {
                    self.begin_fighting(dice, sink);
                }
            }
            (_, Action::RetreatBattle) => self.attacker_retreats(dice, sink),
            (_, Action::LevelUp { marshal, skill }) => {
                let m = &mut self.marshals[marshal as usize];
                m.pending -= 1;
                let level = match skill {
                    Skill::Movement => {
                        m.movement += 1;
                        // A new march point is usable at once.
                        m.moves_left += 1;
                        m.movement
                    }
                    Skill::Supply => {
                        m.supply += 1;
                        m.supply
                    }
                };
                sink.emit(|| Event::MarshalLevel { player: p, marshal, skill, level });
            }
            _ => unreachable!("check() accepted {action:?} in {:?}", self.phase),
        }
    }

    fn trade<S: EventSink>(&mut self, idx: [u8; 3], sink: &mut S) {
        let p = self.current as usize;
        let mut sorted = idx;
        sorted.sort_unstable();
        let traded: Vec<Card> = sorted.iter().rev().map(|&i| self.hands[p].remove(i as usize)).collect();
        let armies = match self.rules.card_bonus {
            CardBonus::Escalating => cards::escalating_value(self.trades),
            CardBonus::Fixed => cards::set_value_fixed([traded[0], traded[1], traded[2]]).unwrap(),
            CardBonus::None => 0,
        };
        self.trades += 1;
        self.pool += armies;
        sink.emit(|| Event::CardsTraded { player: p as PlayerId, cards: traded.clone(), armies });
        if self.rules.card_territory_bonus > 0 {
            if let Some(t) = traded
                .iter()
                .filter_map(|c| c.territory)
                .find(|&t| self.owner[t as usize] == p as PlayerId)
            {
                let count = self.rules.card_territory_bonus;
                if self.marshals_on() {
                    // Only into the territory itself, as far as it has room.
                    self.muster(t, INF, count, PlaceSource::CardBonus, false, sink);
                } else {
                    self.armies[t as usize] += count;
                    sink.emit(|| Event::Placed {
                        player: p as PlayerId,
                        territory: t,
                        count,
                        source: PlaceSource::CardBonus,
                        unit: None,
                    });
                }
            }
        }
        self.discard.extend(traded);
    }

    /// The current player attacks every enemy in sea `z` with its fleets there: a battle to
    /// the end against each enemy with fleets (in seat order), then whichever side is left
    /// without fleets loses its transports.
    fn naval_combat<D: Dice + ?Sized, S: EventSink>(&mut self, z: SeaId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let hit = self.rules.naval.fleet_hit;
        let fleets = |s: &Self, q: PlayerId| {
            s.ships.iter().filter(|sh| sh.zone == z && sh.owner == q && sh.kind == ShipKind::Fleet).count() as u32
        };
        for q in 0..self.num_players {
            let d0 = fleets(self, q);
            let a0 = fleets(self, p);
            if q == p || d0 == 0 || a0 == 0 {
                continue;
            }
            let (mut a, mut d, mut rounds) = (a0, d0, 0);
            while a > 0 && d > 0 {
                let ha = dice.fleet_hits(a, hit);
                let hd = dice.fleet_hits(d, hit);
                a -= hd.min(a);
                d -= ha.min(d);
                rounds += 1;
            }
            sink.emit(|| Event::NavalBattle {
                zone: z,
                attacker: p,
                defender: q,
                attacker_losses: a0 - a,
                defender_losses: d0 - d,
                rounds,
            });
            // The attacker loses the fleets with the fewest moves left first, the defender
            // its lowest ids first.
            let mut mine: Vec<(u8, ShipId)> = self
                .ships
                .iter()
                .filter(|sh| sh.zone == z && sh.owner == p && sh.kind == ShipKind::Fleet)
                .map(|sh| (sh.moves_left, sh.id))
                .collect();
            mine.sort_unstable();
            let theirs: Vec<ShipId> = self
                .ships
                .iter()
                .filter(|sh| sh.zone == z && sh.owner == q && sh.kind == ShipKind::Fleet)
                .map(|sh| sh.id)
                .collect();
            let lost: Vec<ShipId> =
                mine.iter().take((a0 - a) as usize).map(|x| x.1).chain(theirs.into_iter().take((d0 - d) as usize)).collect();
            self.sink_ships(|sh| lost.contains(&sh.id), sink);
        }
        let (mine, enemy) = (fleets(self, p) > 0, self.enemy_fleets_in(z, p));
        if mine {
            self.sink_ships(|sh| sh.zone == z && sh.owner != p, sink);
        } else if enemy {
            self.sink_ships(|sh| sh.zone == z && sh.owner == p, sink);
        }
    }

    fn sink_ships<S: EventSink>(&mut self, which: impl Fn(&Ship) -> bool, sink: &mut S) {
        let mut armies = Vec::new();
        self.ships.retain(|sh| {
            if which(sh) {
                sink.emit(|| Event::ShipSunk { ship: sh.id, owner: sh.owner, zone: sh.zone, cargo: sh.cargo });
                if sh.marshal.is_some() {
                    armies.push((sh.marshal, sh.units, sh.zone));
                }
                false
            } else {
                true
            }
        });
        if !armies.is_empty() {
            self.armies_sunk(&armies, sink);
        }
    }

    fn unload<D: Dice + ?Sized, S: EventSink>(&mut self, ship: ShipId, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let sh = self.ship_mut(ship);
        let count = std::mem::take(&mut sh.cargo);
        sh.units = [0; 3];
        sh.moves_left = 0;
        sh.moved = true;
        let prev = self.owner[to as usize];
        if prev == p {
            self.armies[to as usize] += count;
            sink.emit(|| Event::Unloaded { player: p, ship, to, count, units: None });
            return;
        }
        // Amphibious assault: every landed army fights, there is no retreat to the ship, and
        // the survivors of a successful landing all move in.
        let (al, dl, rolls) = if self.units_on() {
            // Typed combat (cargo lands as infantry), so the defender's unit types and its
            // armies' rows lose what it lost; a plain count would leave them stale.
            let def0 = self.kinds_at(to);
            let (mut a, mut d) = ([count, 0, 0], def0);
            let rolls = units::fight_to_end(&mut a, &mut d, false, &self.combat(), dice);
            let mut lost = def0;
            units::sub(&mut lost, &d);
            self.take_home_losses(to, &lost);
            (count - units::total(&a), units::total(&lost), rolls)
        } else {
            let (al, dl, rolls) = dice.blitz(count, self.armies[to as usize]);
            self.armies[to as usize] -= dl;
            // Marshal armies on the coast take their share of the losses.
            self.fix_units(to);
            (al, dl, rolls)
        };
        let conquered = self.armies[to as usize] == 0;
        sink.emit(|| Event::Landed {
            player: p,
            ship,
            to,
            count,
            attacker_losses: al,
            defender_losses: dl,
            rolls,
            conquered,
            previous_owner: prev,
        });
        if conquered {
            self.armies[to as usize] = count - al;
            if self.take_territory(to, sink) {
                self.finish(EndReason::Conquest, sink);
            } else if self.hands[p as usize].len() >= self.rules.elimination_trade_hand {
                self.phase = Phase::ForcedTrade;
            }
        }
    }

    /// The current player takes `to` (its armies are set by the caller). Handles elimination.
    /// Returns true if the current player is now the only one left.
    fn take_territory<S: EventSink>(&mut self, to: TerritoryId, sink: &mut S) -> bool {
        let p = self.current;
        let prev = self.owner[to as usize];
        self.owner[to as usize] = p;
        self.territory_count[p as usize] += 1;
        self.territory_count[prev as usize] -= 1;
        self.conquered_this_turn = true;
        // Marshals of the previous owner (and its guests) caught on the territory are lost.
        let caught: Vec<MarshalId> =
            self.marshals.iter().filter(|m| m.owner != p && m.territory == Some(to)).map(|m| m.id).collect();
        for m in caught {
            self.lose_marshal(m, sink);
        }
        if self.territory_count[prev as usize] == 0 {
            return self.eliminate(prev, p, sink);
        }
        false
    }

    /// `prev` has lost its last territory to `by`. Returns true if one major power is left.
    fn eliminate<S: EventSink>(&mut self, prev: PlayerId, by: PlayerId, sink: &mut S) -> bool {
        self.alive[prev as usize] = false;
        self.elimination_order.push(prev);
        let taken = std::mem::take(&mut self.hands[prev as usize]);
        let n = if self.is_minor(by) { 0 } else { taken.len() as u32 };
        if self.is_minor(by) {
            // Minor powers hold no cards: an eliminated player's go to the discard pile
            // (`cards_taken` is 0).
            self.discard.extend(taken);
        } else {
            self.hands[by as usize].extend(taken);
        }
        sink.emit(|| Event::Eliminated { player: prev, by, cards_taken: n });
        self.sink_ships(|sh| sh.owner == prev, sink);
        // Standing access: its guest armies abroad disband.
        let guests: Vec<MarshalId> = self.marshals.iter().filter(|m| m.owner == prev && self.is_guest(m)).map(|m| m.id).collect();
        for id in guests {
            self.expel(id, sink);
        }
        for m in self.marshals.iter_mut().filter(|m| m.owner == prev) {
            m.territory = None;
            m.aboard = false;
            m.set_kinds(&[0; 3]);
            m.away = u8::MAX;
        }
        // The game is won when one major power is left (minor powers don't count).
        (0..self.num_players).filter(|&q| self.alive[q as usize] && !self.is_minor(q)).count() == 1
    }

    // ------------------------------------------------------------------ domestic unrest

    /// `p`'s unrest rule and rebel seat, when `scenario_rules.unrest` is on and `p` has one.
    /// With generic uprisings (`nations.uprisings`) the track comes from the politics block
    /// instead (and `scenario_rules.unrest` is ignored).
    pub fn unrest_rule(&self, p: PlayerId) -> Option<&(crate::scenario::UnrestDef, PlayerId)> {
        let sc = self.scenario.as_ref()?;
        let own = if self.rules.nations.uprisings {
            sc.politics.unrest[p as usize].as_ref()
        } else if self.rules.scenario_rules.unrest {
            sc.unrest[p as usize].as_ref()
        } else {
            None
        };
        // Breakable treaties: every major power has a track (a quiet one if none of its own).
        own.or_else(|| if self.rules.nations.breakable { sc.politics.generic_unrest[p as usize].as_ref() } else { None })
    }

    /// The parts of `p`'s unrest rise now: (total, income leader, not all home held, the
    /// rebels' sympathy nation holding home). The leader and home rises count the larger one,
    /// or both with `nations.unrest_add`.
    pub fn unrest_parts(&self, p: PlayerId) -> (u32, bool, bool, bool) {
        let Some((u, rebels)) = self.unrest_rule(p) else { return (0, false, false, false) };
        let leader = self.income_leader(p);
        let sc = self.scenario.as_ref().unwrap();
        let home = &sc.home[p as usize];
        let missing = u.home_rise > 0 && home.iter().any(|&t| self.owner[t as usize] != p);
        let sym = sc.politics.rebel_sympathy.get(*rebels as usize).copied().flatten();
        let invaded = u.invader_rise > 0 && sym.is_some_and(|s| home.iter().any(|&t| self.owner[t as usize] == s));
        let (l, h) = (if leader { u.leader_rise } else { 0 }, if missing { u.home_rise } else { 0 });
        let both = if self.rules.nations.unrest_add { l + h } else { l.max(h) };
        (u.rise + both + if invaded { u.invader_rise } else { 0 }, leader, missing, invaded)
    }

    /// Does `p` have the highest income of the living major powers (ties count)?
    pub fn income_leader(&self, p: PlayerId) -> bool {
        let mine = self.reinforcement(p);
        (0..self.num_players)
            .filter(|&q| q != p && self.alive[q as usize] && !self.is_minor(q))
            .all(|q| self.reinforcement(q) <= mine)
    }

    /// How much `p`'s unrest would rise at the start of a turn now (0 without the rule).
    pub fn unrest_rise(&self, p: PlayerId) -> u32 {
        self.unrest_parts(p).0
    }

    /// Points `p` must pay this turn so its unrest is below the threshold at the end of it.
    pub fn appease_needed(&self, p: PlayerId) -> u32 {
        match self.unrest_rule(p) {
            Some((u, _)) => (self.unrest[p as usize] + 1).saturating_sub(u.threshold),
            None => 0,
        }
    }

    /// The most `p` can pay now (`Action::Appease`): its unrest, at most its pool.
    pub fn appease_max(&self, p: PlayerId) -> u32 {
        if self.unrest_rule(p).is_none() {
            return 0;
        }
        self.unrest[p as usize].min(self.pool)
    }

    /// Home territories of `p` that can revolt: held by `p`, with no marshal of `p` there.
    pub fn revolt_candidates(&self, p: PlayerId) -> Vec<TerritoryId> {
        let Some(sc) = &self.scenario else { return Vec::new() };
        sc.home[p as usize]
            .iter()
            .copied()
            .filter(|&t| self.owner[t as usize] == p && !self.marshals.iter().any(|m| m.territory == Some(t)))
            .collect()
    }

    /// Start of `p`'s turn: unrest rises (by more for the income leader), so the turn knows
    /// exactly what it must pay before the end-of-turn check.
    fn unrest_rise_now<S: EventSink>(&mut self, p: PlayerId, sink: &mut S) {
        if self.unrest_rule(p).is_none() {
            return;
        }
        let (rise, leader, home, invaded) = self.unrest_parts(p);
        let passive_rise = self.passive_rise(p);
        let passive = passive_rise > 0;
        let rise = rise + passive_rise;
        self.nations.passive_due[p as usize] = false;
        if rise == 0 {
            // A quiet track (breakable treaties) with nothing to add: no event.
            return;
        }
        self.unrest[p as usize] += rise;
        let level = self.unrest[p as usize];
        sink.emit(|| Event::Unrest { player: p, rise, level, leader, home, invaded, passive });
    }

    /// End of `p`'s turn: at the threshold a home territory without a marshal of `p` revolts
    /// (picked on the dice). Returns true if the game is decided (a revolt took `p`'s last
    /// territory and one major power is left).
    fn unrest_step<D: Dice + ?Sized, S: EventSink>(&mut self, p: PlayerId, dice: &mut D, sink: &mut S) -> bool {
        let Some((u, rebels)) = self.unrest_rule(p).cloned() else { return false };
        if self.unrest[p as usize] < u.threshold {
            return false;
        }
        let cands = self.revolt_candidates(p);
        if cands.is_empty() {
            // Every home territory still held has a marshal keeping order: no revolt yet.
            return false;
        }
        let (t, rebels) = self.pick_revolt(p, &cands, rebels, dice);
        let lost = self.armies[t as usize];
        self.owner[t as usize] = rebels;
        self.territory_count[p as usize] -= 1;
        self.territory_count[rebels as usize] += 1;
        self.armies[t as usize] = u.armies;
        if self.units_on() {
            self.cavalry[t as usize] = 0;
            self.artillery[t as usize] = 0;
        }
        self.alive[rebels as usize] = true;
        self.unrest[p as usize] = 0;
        sink.emit(|| Event::Revolt { player: p, rebels, territory: t, armies: u.armies, lost });
        self.territory_count[p as usize] == 0 && self.eliminate(p, rebels, sink)
    }

    fn conquer<S: EventSink>(&mut self, from: TerritoryId, to: TerritoryId, min: u32, sink: &mut S) {
        let p = self.current;
        let prev = self.owner[to as usize];
        sink.emit(|| Event::Conquered { player: p, from, to, previous_owner: prev });
        if self.take_territory(to, sink) {
            // Move in so every territory still has an army, then end the game.
            let count = self.occupy_max(from);
            let k = units::pick_moving(&self.movable_kinds(from), count);
            self.move_kinds(from, to, &k);
            let units = self.units_on().then_some(k);
            sink.emit(|| Event::Moved { player: p, from, to, count, units });
            self.finish(EndReason::Conquest, sink);
            return;
        }
        let max = self.occupy_max(from);
        if min >= max {
            self.finish_occupy(from, to, max, sink);
        } else {
            self.phase = Phase::Occupy { from, to, min };
        }
    }

    fn finish_occupy<S: EventSink>(&mut self, from: TerritoryId, to: TerritoryId, count: u32, sink: &mut S) {
        let k = units::pick_moving(&self.movable_kinds(from), count);
        self.finish_occupy_kinds(from, to, k, sink);
    }

    /// Occupy `to` with the units `k` from `from` (all infantry when unit types are off).
    fn finish_occupy_kinds<S: EventSink>(&mut self, from: TerritoryId, to: TerritoryId, k: Kinds, sink: &mut S) {
        let p = self.current;
        let count = units::total(&k);
        self.move_kinds(from, to, &k);
        if self.marshals_on() {
            // These garrison units made their one step this turn.
            self.fresh[to as usize] = true;
        }
        let units = self.units_on().then_some(k);
        sink.emit(|| Event::Moved { player: p, from, to, count, units });
        self.phase = if self.hands[p as usize].len() >= self.rules.elimination_trade_hand {
            Phase::ForcedTrade
        } else {
            Phase::Attack
        };
    }

    fn next_setup_player(&self, from: PlayerId) -> Option<PlayerId> {
        let np = self.num_players;
        (1..=np).map(|i| (from + i) % np).find(|&q| self.setup_pool[q as usize] > 0)
    }

    fn start_turn<S: EventSink>(&mut self, p: PlayerId, sink: &mut S) {
        if self.rules.forage.enabled && self.rules.forage.attrition_timing == AttritionTiming::StartOfTurn {
            // Before income: the round the new turn belongs to is already set.
            self.apply_attrition(p, sink);
        }
        self.current = p;
        self.turn += 1;
        self.conquered_this_turn = false;
        if !self.nations.betrayals.is_empty() {
            self.nations.opposed = false;
            self.nations.offered = 0;
            let r = self.round.max(1);
            self.nations.treaties.retain(|t| t.until >= r);
            // Standing access: guests whose access lapsed go home.
            self.expel_guests(sink);
        }
        let drawn = std::mem::take(&mut self.treasury[p as usize]);
        self.pool = self.reinforcement(p) + drawn;
        if let Some(scale) = self.income_scale() {
            if self.alive[p as usize] {
                let points = self.province_points(p) + self.income_carry[p as usize];
                self.income_carry[p as usize] = points % scale;
            }
        }
        // Only a scenario's minor power can start a turn with nothing to place (its income
        // counts home territories alone): it goes straight to attacking.
        self.phase = if self.pool == 0 && self.hands[p as usize].is_empty() { Phase::Attack } else { Phase::Reinforce };
        if self.marshals_on() {
            self.fresh.iter_mut().for_each(|f| *f = false);
            self.refresh_marshals(p, sink);
        }
        let moves = self.rules.naval.ship_moves;
        for sh in self.ships.iter_mut().filter(|s| s.owner == p) {
            sh.moves_left = moves;
            sh.moved = false;
        }
        let (turn, round, pool) = (self.turn, self.round, self.pool);
        sink.emit(|| Event::TurnStarted { player: p, turn, round, reinforcements: pool, treasury: drawn });
        self.unrest_rise_now(p, sink);
        self.nations_turn_start(p, sink);
        if self.scenario.is_some() {
            for (zone, amount) in self.trade_zones_of(p) {
                sink.emit(|| Event::TradeIncome { player: p, zone, amount });
            }
        }
        self.settle_pool(sink);
        // Access ends with a choice: guests whose access lapsed decide before the turn goes on.
        self.enter_access_end();
    }

    /// Armies territory `t` can feed this round (forage ruleset; `u32::MAX` when off).
    pub fn forage_limit(&self, t: TerritoryId) -> u32 {
        let f = &self.rules.forage;
        if !f.enabled {
            return u32::MAX;
        }
        let limit = match self.map.def.territories[t as usize].forage {
            Some(v) => v,
            None => {
                let r = self.map.region_of(t);
                let share = self.map.region_bonus(r) as f64 / self.map.region_members(r).len().max(1) as f64;
                f.base + (f.bonus_scale * share).floor() as u32
            }
        };
        let limit = if f.winter_every > 0 && self.round > 0 && self.round % f.winter_every == 0 {
            ((limit as f64 * f.winter_factor).floor() as u32).max(1)
        } else {
            limit
        };
        // Marshals' forage trains (marshal ruleset), and a minor's fortress capital.
        limit + self.fortress_bonus(t) + self.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| self.train(m)).sum::<u32>()
    }

    /// Armies `count` armies on `t` would lose to attrition at the end of a turn.
    pub fn attrition_for(&self, t: TerritoryId, count: u32) -> u32 {
        let limit = self.forage_limit(t);
        if count <= limit {
            return 0;
        }
        (count - limit).div_ceil(self.rules.forage.divisor.max(1)).min(count.saturating_sub(1))
    }

    fn apply_attrition<S: EventSink>(&mut self, p: PlayerId, sink: &mut S) {
        for t in 0..self.map.num_territories() {
            if self.owner[t] != p {
                continue;
            }
            let loss = self.attrition_for(t as TerritoryId, self.armies[t]);
            if loss == 0 {
                continue;
            }
            if self.units_on() {
                // Infantry first, across the garrison and the armies there.
                let by_unit = self.take_losses_infantry_first(t as TerritoryId, loss);
                sink.emit(|| Event::Attrition { player: p, territory: t as TerritoryId, count: loss, by_unit: Some(by_unit) });
            } else {
                self.armies[t] -= loss;
                self.fix_units(t as TerritoryId);
                sink.emit(|| Event::Attrition { player: p, territory: t as TerritoryId, count: loss, by_unit: None });
            }
        }
    }

    fn end_turn<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let p = self.current;
        // Levels won this turn take effect now (`marshals.level_after_turn`).
        for m in self.marshals.iter_mut().filter(|m| m.earned > 0) {
            m.pending += std::mem::take(&mut m.earned);
        }
        let timing = self.rules.forage.enabled.then_some(self.rules.forage.attrition_timing);
        if timing == Some(AttritionTiming::EndOfTurn) {
            self.apply_attrition(p, sink);
        }
        if self.conquered_this_turn && !self.is_minor(p) && self.rules.card_bonus != CardBonus::None {
            if self.deck.is_empty() {
                self.deck.append(&mut self.discard);
            }
            if !self.deck.is_empty() {
                let i = dice.below(self.deck.len() as u32) as usize;
                let card = self.deck.swap_remove(i);
                self.hands[p as usize].push(card);
                sink.emit(|| Event::CardDrawn { player: p, card });
            }
        }
        // Unrest for passivity: judged now, the rise comes at the next turn start.
        self.passive_check(p);
        // Domestic unrest: after the card, so an eliminated player's hand includes it.
        if self.unrest_step(p, dice, sink) {
            self.finish(EndReason::Conquest, sink);
            return;
        }
        // Uprisings against occupiers (phase 5b).
        if self.uprising_step(p, dice, sink) {
            self.finish(EndReason::Conquest, sink);
            return;
        }
        // Standing access: guests overstaying raise unrest (felt from the next turn).
        self.guest_overstay(p, sink);
        let np = self.num_players;
        let next = (1..=np).map(|i| (p + i) % np).find(|&q| self.alive[q as usize]).unwrap();
        if next <= p {
            if timing == Some(AttritionTiming::EndOfRound) {
                // Supply phase: every living player pays, in seat order.
                for q in 0..np {
                    if self.alive[q as usize] {
                        self.apply_attrition(q, sink);
                    }
                }
            }
            self.round += 1;
            if let Some(w) = self.sudden_death() {
                self.finish_victory(w, sink);
                return;
            }
        }
        if self.round > self.rules.max_rounds {
            self.finish(EndReason::TurnLimit, sink);
        } else {
            self.start_turn(next, sink);
        }
    }

    // ------------------------------------------------------------------ marshals

    pub fn marshals_on(&self) -> bool {
        self.rules.marshals.enabled
    }

    /// Units of armies standing on `t`.
    pub fn army_units_at(&self, t: TerritoryId) -> u32 {
        self.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| m.units).sum()
    }

    /// Units on `t` not in an army (all of them when marshals are off).
    pub fn garrison(&self, t: TerritoryId) -> u32 {
        self.armies[t as usize] - self.army_units_at(t)
    }

    /// Does an army of its holder with at least one unit stand on `t` (and so hold it without a
    /// garrison)? Guests don't hold it.
    fn has_army_at(&self, t: TerritoryId) -> bool {
        let o = self.owner[t as usize];
        self.marshals.iter().any(|m| m.territory == Some(t) && m.owner == o && m.units > 0)
    }

    /// Units that can attack out of `t` with `Attack`/`Blitz` (or fortify from it): all but one
    /// when marshals are off; with marshals, the garrison (keeping one back unless an army holds
    /// the territory), and none from a territory a garrison took this turn.
    pub fn attack_units(&self, t: TerritoryId) -> u32 {
        if !self.marshals_on() {
            return self.armies[t as usize].saturating_sub(1);
        }
        if self.fresh[t as usize] {
            return 0;
        }
        let keep = if self.has_army_at(t) { 0 } else { 1 };
        self.garrison(t).saturating_sub(keep)
    }

    /// Most armies that may move into a territory conquered from `from`.
    pub fn occupy_max(&self, from: TerritoryId) -> u32 {
        if !self.marshals_on() {
            return self.armies[from as usize] - 1;
        }
        let keep = if self.has_army_at(from) { 0 } else { 1 };
        self.garrison(from).saturating_sub(keep).min(self.rules.marshals.garrison_cap)
    }

    /// Garrison room on `t`, and room for new units on `t` (garrison room plus army room).
    fn garrison_room(&self, t: TerritoryId) -> u32 {
        (self.rules.marshals.garrison_cap + self.fortress_bonus(t)).saturating_sub(self.garrison(t))
    }

    pub fn muster_room(&self, t: TerritoryId) -> u32 {
        if !self.marshals_on() {
            return u32::MAX;
        }
        let cap = self.rules.marshals.army_cap;
        let o = self.owner[t as usize];
        self.garrison_room(t)
            + self.marshals.iter().filter(|m| m.territory == Some(t) && m.owner == o).map(|m| cap.saturating_sub(m.units)).sum::<u32>()
    }

    /// Garrison units that may fortify from `from` to `to` (marshal ruleset).
    pub fn fortify_max(&self, from: TerritoryId, to: TerritoryId) -> u32 {
        if !self.marshals_on() {
            return self.armies[from as usize].saturating_sub(1);
        }
        self.attack_units(from).min(self.garrison_room(to))
    }

    // ------------------------------------------------------------------ unit types

    /// Unit types are on (they need marshals and battles).
    pub fn units_on(&self) -> bool {
        self.rules.units.enabled && self.battles_on()
    }

    /// Reinforcement points per unit of `unit`.
    pub fn unit_cost(&self, unit: UnitKind) -> u32 {
        match unit {
            UnitKind::Infantry => 1,
            UnitKind::Cavalry => self.rules.units.cavalry_cost,
            UnitKind::Artillery => self.rules.units.artillery_cost,
        }
    }

    /// Units on `t` by type (all infantry when unit types are off).
    pub fn kinds_at(&self, t: TerritoryId) -> Kinds {
        let a = self.armies[t as usize];
        if self.cavalry.is_empty() {
            return [a, 0, 0];
        }
        let (c, r) = (self.cavalry[t as usize], self.artillery[t as usize]);
        [a - c - r, c, r]
    }

    /// Garrison units on `t` by type.
    pub fn garrison_kinds(&self, t: TerritoryId) -> Kinds {
        let mut k = self.kinds_at(t);
        for m in self.marshals.iter().filter(|m| m.territory == Some(t)) {
            let mk = m.kinds();
            for i in 0..3 {
                k[i] = k[i].saturating_sub(mk[i]);
            }
        }
        k
    }

    /// Garrison units that may attack out of `t` or fortify from it, by type (`attack_units`;
    /// the unit kept back is the cheapest, an infantry if there is one).
    pub fn attack_kinds(&self, t: TerritoryId) -> Kinds {
        if !self.marshals_on() {
            return units::without_keeper(&self.kinds_at(t));
        }
        if self.fresh[t as usize] {
            return [0; 3];
        }
        let g = self.garrison_kinds(t);
        if self.has_army_at(t) { g } else { units::without_keeper(&g) }
    }

    /// Garrison units that may occupy a territory conquered from `from`, by type (before the
    /// garrison cap).
    pub fn movable_kinds(&self, from: TerritoryId) -> Kinds {
        if !self.marshals_on() {
            return units::without_keeper(&self.kinds_at(from));
        }
        let g = self.garrison_kinds(from);
        if self.has_army_at(from) { g } else { units::without_keeper(&g) }
    }

    /// Army `id`'s units by type.
    pub fn army_kinds(&self, id: MarshalId) -> Kinds {
        self.marshals[id as usize].kinds()
    }

    /// The `n` best units of army `id` (it keeps its cheapest back): what it commits to a
    /// battle when only `n` may go.
    pub fn commit_kinds(&self, id: MarshalId, n: u32) -> Kinds {
        units::keep_best(&self.army_kinds(id), n)
    }

    fn add_kinds(&mut self, t: TerritoryId, k: &Kinds) {
        self.armies[t as usize] += units::total(k);
        if !self.cavalry.is_empty() {
            self.cavalry[t as usize] += k[CAV];
            self.artillery[t as usize] += k[ART];
        }
    }

    fn remove_kinds(&mut self, t: TerritoryId, k: &Kinds) {
        self.armies[t as usize] -= units::total(k);
        if !self.cavalry.is_empty() {
            self.cavalry[t as usize] -= k[CAV];
            self.artillery[t as usize] -= k[ART];
        }
    }

    /// Move garrison units `k` from `from` to `to`.
    fn move_kinds(&mut self, from: TerritoryId, to: TerritoryId, k: &Kinds) {
        self.remove_kinds(from, k);
        self.add_kinds(to, k);
    }

    fn army_remove(&mut self, id: MarshalId, k: &Kinds) {
        let mut mk = self.marshals[id as usize].kinds();
        units::sub(&mut mk, k);
        self.marshals[id as usize].set_kinds(&mk);
    }

    /// Losses `k` on territory `t`: each type out of any guest armies first (standing access),
    /// then the garrison, then the holder's armies there (lowest id first).
    fn take_home_losses(&mut self, t: TerritoryId, k: &Kinds) {
        let g = self.garrison_kinds(t);
        self.remove_kinds(t, k);
        let mut left = *k;
        let o = self.owner[t as usize];
        let guests: Vec<MarshalId> = self.marshals.iter().filter(|m| m.territory == Some(t) && m.owner != o).map(|m| m.id).collect();
        for id in guests {
            let mk = self.army_kinds(id);
            let mut cut = [0u32; 3];
            for i in 0..3 {
                cut[i] = left[i].min(mk[i]);
                left[i] -= cut[i];
            }
            self.army_remove(id, &cut);
        }
        let mut excess = [0u32; 3];
        for i in 0..3 {
            excess[i] = left[i].saturating_sub(g[i]);
        }
        if units::total(&excess) == 0 {
            self.keep_host_unit(t);
            return;
        }
        let ids: Vec<MarshalId> = self.marshals.iter().filter(|m| m.territory == Some(t) && m.owner == o).map(|m| m.id).collect();
        for id in ids {
            let mk = self.army_kinds(id);
            let mut cut = [0u32; 3];
            for i in 0..3 {
                cut[i] = excess[i].min(mk[i]);
                excess[i] -= cut[i];
            }
            self.army_remove(id, &cut);
        }
        self.keep_host_unit(t);
    }

    /// Standing access: a territory whose holder has no unit of its own left there while guests
    /// stand on it keeps one guest unit as its garrison (the cheapest type of the largest guest
    /// army), so the holder always holds it with a unit of its own.
    fn keep_host_unit(&mut self, t: TerritoryId) {
        if !self.rules.nations.access_stay || self.armies[t as usize] == 0 || self.own_units_at(t) > 0 {
            return;
        }
        let o = self.owner[t as usize];
        let Some(id) = self.marshals.iter().filter(|m| m.territory == Some(t) && m.owner != o && m.units > 0).max_by_key(|m| (m.units, std::cmp::Reverse(m.id))).map(|m| m.id)
        else {
            return;
        };
        let mk = self.army_kinds(id);
        let i = (0..3).find(|&i| mk[i] > 0).expect("units");
        let mut one = [0u32; 3];
        one[i] = 1;
        self.army_remove(id, &one);
    }

    /// `n` losses on `t`, infantry first across the garrison and the armies there (from the
    /// largest holder of each type); guest armies (standing access) lose first. Returns the
    /// losses by type.
    fn take_losses_infantry_first(&mut self, t: TerritoryId, n: u32) -> Kinds {
        let o = self.owner[t as usize];
        let guests: Vec<MarshalId> = self.marshals.iter().filter(|m| m.territory == Some(t) && m.owner != o).map(|m| m.id).collect();
        let mut all = [0u32; 3];
        let mut n = n;
        if !guests.is_empty() {
            let parts: Vec<Kinds> = guests.iter().map(|&id| self.army_kinds(id)).collect();
            let g: u32 = parts.iter().map(units::total).sum();
            let loss = units::allocate(&parts, n.min(g));
            for (i, l) in loss.iter().enumerate() {
                units::add(&mut all, l);
                self.army_remove(guests[i], l);
                n -= units::total(l);
            }
        }
        let ids: Vec<MarshalId> = self.marshals.iter().filter(|m| m.territory == Some(t) && m.owner == o).map(|m| m.id).collect();
        let mut parts = vec![self.garrison_kinds_excluding(t, &all)];
        parts.extend(ids.iter().map(|&id| self.army_kinds(id)));
        let loss = units::allocate(&parts, n);
        for (i, l) in loss.iter().enumerate() {
            units::add(&mut all, l);
            if i > 0 {
                self.army_remove(ids[i - 1], l);
            }
        }
        self.remove_kinds(t, &all);
        self.keep_host_unit(t);
        all
    }

    /// `garrison_kinds(t)` while `taken` units (already off the guest armies) are still counted
    /// on the territory.
    fn garrison_kinds_excluding(&self, t: TerritoryId, taken: &Kinds) -> Kinds {
        let mut g = self.garrison_kinds(t);
        units::sub(&mut g, taken);
        g
    }

    /// After an untyped change to `armies[t]` (naval loads and landings): keep the types
    /// consistent, cheapest first (an army's or garrison's extra cavalry and artillery beyond
    /// its units are dropped, artillery first).
    fn fix_kinds(&mut self, t: TerritoryId) {
        if self.cavalry.is_empty() {
            return;
        }
        let ti = t as usize;
        for m in self.marshals.iter_mut().filter(|m| m.territory == Some(t)) {
            while m.cavalry + m.artillery > m.units {
                if m.artillery > 0 {
                    m.artillery -= 1;
                    self.artillery[ti] -= 1;
                } else {
                    m.cavalry -= 1;
                    self.cavalry[ti] -= 1;
                }
            }
        }
        let army_units = self.army_units_at(t);
        let (ac, aa): (u32, u32) = self
            .marshals
            .iter()
            .filter(|m| m.territory == Some(t))
            .fold((0, 0), |(c, a), m| (c + m.cavalry, a + m.artillery));
        let g_total = self.armies[ti].saturating_sub(army_units);
        while (self.cavalry[ti] - ac) + (self.artillery[ti] - aa) > g_total {
            if self.artillery[ti] > aa {
                self.artillery[ti] -= 1;
            } else {
                self.cavalry[ti] -= 1;
            }
        }
    }

    /// `FortifyUnits` (and `Fortify` with unit types): move garrison units `k` one step.
    fn fortify_kinds<D: Dice + ?Sized, S: EventSink>(&mut self, from: TerritoryId, to: TerritoryId, k: Kinds, dice: &mut D, sink: &mut S) {
        let p = self.current;
        self.move_kinds(from, to, &k);
        let count = units::total(&k);
        sink.emit(|| Event::Moved { player: p, from, to, count, units: Some(k) });
        self.end_turn(dice, sink);
    }

    /// A garrison attack with unit types: `Attack` fights one round (a ranged and a melee
    /// phase), `Blitz` fights to the end after an opening salvo. Every free garrison unit of
    /// `from` fights; defenders are everything on `to`.
    fn skirmish<D: Dice + ?Sized, S: EventSink>(&mut self, from: TerritoryId, to: TerritoryId, blitz: bool, dice: &mut D, sink: &mut S) {
        let defender = self.defending_marshal(to);
        let att0 = self.attack_kinds(from);
        let def0 = self.kinds_at(to);
        // Walls (`scenario_rules.fortresses`) fight as extra infantry and take hits first.
        let walls = self.walls(to);
        let (mut a, mut d) = (att0, self.defence_kinds(to));
        let rolls = if blitz {
            units::fight_to_end(&mut a, &mut d, true, &self.combat(), dice)
        } else {
            units::exchange(&mut a, &mut d, true, &self.combat(), dice);
            if units::total(&a) > 0 && units::total(&d) > 0 {
                units::exchange(&mut a, &mut d, false, &self.combat(), dice);
            }
            1
        };
        let mut al = att0;
        units::sub(&mut al, &a);
        let mut dl = self.defence_kinds(to);
        units::sub(&mut dl, &d);
        dl[INF] -= dl[INF].min(walls);
        debug_assert!(units::within(&dl, &def0));
        self.take_home_losses(from, &al);
        self.take_home_losses(to, &dl);
        let by_unit = Some(crate::action::UnitLosses { attacker: al, defender: dl });
        let (alt, dlt) = (units::total(&al), units::total(&dl));
        sink.emit(|| Event::Battle { from, to, attacker_losses: alt, defender_losses: dlt, rolls, by_unit, landing: false, phases: Vec::new() });
        let won = self.armies[to as usize] == 0;
        if let Some(dm) = defender {
            sink.emit(|| Event::ArmyBattle { attacker: None, defender, attacker_won: won });
            if blitz && !won && self.marshals[dm as usize].territory.is_some() {
                self.award_win(dm, sink);
            }
        }
        if won {
            let min = if blitz { 3 } else { units::total(&a).min(3) }.min(self.attack_units(from));
            self.conquer(from, to, min, sink);
        }
    }

    pub fn train(&self, m: &Marshal) -> u32 {
        let r = &self.rules.marshals;
        r.train_base + r.train_step * m.supply as u32
    }

    /// Units an army attacks with: all of them, except one left to hold its territory when
    /// nothing else would.
    pub fn march_attackers(&self, id: MarshalId) -> u32 {
        let m = &self.marshals[id as usize];
        let Some(from) = m.territory else { return 0 };
        // The last unit of its holder stays to hold the territory (a guest leaves whole).
        let detach = (self.owner[from as usize] == m.owner && self.own_units_at(from) == m.units) as u32;
        m.units.saturating_sub(detach)
    }

    /// The defending marshal on `t` (most units, then lowest id), if any.
    fn defending_marshal(&self, t: TerritoryId) -> Option<MarshalId> {
        self.marshals
            .iter()
            .filter(|m| m.territory == Some(t))
            .max_by_key(|m| (m.units, std::cmp::Reverse(m.id)))
            .map(|m| m.id)
    }

    /// After `armies[t]` fell: losses come out of the garrison first, then out of the armies
    /// there (lowest id first).
    fn fix_units(&mut self, t: TerritoryId) {
        if self.marshals.is_empty() {
            return;
        }
        let mut excess = self.army_units_at(t).saturating_sub(self.armies[t as usize]);
        for m in self.marshals.iter_mut().filter(|m| m.territory == Some(t)) {
            let cut = excess.min(m.units);
            m.units -= cut;
            excess -= cut;
        }
        self.fix_kinds(t);
    }

    /// Room for a new unit of type `kind` in army `m`: the army cap, and for cavalry and
    /// artillery their row of 6.
    fn army_room(&self, m: &Marshal, kind: usize) -> u32 {
        let room = self.rules.marshals.army_cap.saturating_sub(m.units);
        let u = &self.rules.units;
        match kind {
            CAV if self.units_on() => room.min(u.cavalry_row.saturating_sub(m.cavalry)),
            ART if self.units_on() => room.min(u.artillery_row.saturating_sub(m.artillery)),
            _ => room,
        }
    }

    /// Room for new units of type `kind` on `t` (garrison room plus the armies' room).
    pub fn muster_room_kind(&self, t: TerritoryId, kind: usize) -> u32 {
        if !self.marshals_on() {
            return u32::MAX;
        }
        let o = self.owner[t as usize];
        self.garrison_room(t)
            + self.marshals.iter().filter(|m| m.territory == Some(t) && m.owner == o).map(|m| self.army_room(m, kind)).sum::<u32>()
    }

    /// Add `count` new units of type `kind` for the current player on `t`: infantry fills the
    /// garrison first (up to its cap), then the armies there (up to theirs); cavalry and
    /// artillery fill the armies' rows first, then the garrison.
    /// With `spill`, what doesn't fit goes to the nearest own territories with room (breadth
    /// first over the map), and what fits nowhere is lost.
    fn muster<S: EventSink>(&mut self, t: TerritoryId, kind: usize, count: u32, source: PlaceSource, spill: bool, sink: &mut S) {
        let p = self.current;
        let mut left = count;
        let mut order = vec![t];
        if spill {
            let n = self.map.num_territories();
            let mut seen = vec![false; n];
            seen[t as usize] = true;
            let mut i = 0;
            while i < order.len() {
                for &m in self.map.neighbours(order[i]) {
                    if !seen[m as usize] {
                        seen[m as usize] = true;
                        order.push(m);
                    }
                }
                i += 1;
            }
            // Own territories the map graph doesn't reach (islands), in id order.
            order.extend((0..n as TerritoryId).filter(|&u| !seen[u as usize]));
        }
        let unit = [UnitKind::Infantry, UnitKind::Cavalry, UnitKind::Artillery][kind];
        let typed = (kind != INF).then_some(unit);
        for u in order {
            if left == 0 {
                break;
            }
            if self.owner[u as usize] != p {
                continue;
            }
            let put = left.min(self.muster_room_kind(u, kind));
            if put == 0 {
                continue;
            }
            // Infantry fills the garrison first; cavalry and artillery fill the armies' rows
            // first (they are raised for the armies), the garrison with what is left.
            let army_room: u32 =
                self.marshals.iter().filter(|m| m.territory == Some(u) && m.owner == p).map(|m| self.army_room(m, kind)).sum();
            let mut to_armies = if kind == INF { put - put.min(self.garrison_room(u)) } else { put.min(army_room) };
            for i in 0..self.marshals.len() {
                if self.marshals[i].territory != Some(u) || self.marshals[i].owner != p {
                    continue;
                }
                let add = to_armies.min(self.army_room(&self.marshals[i], kind));
                let m = &mut self.marshals[i];
                m.units += add;
                match kind {
                    CAV => m.cavalry += add,
                    ART => m.artillery += add,
                    _ => {}
                }
                to_armies -= add;
            }
            let mut k = [0u32; 3];
            k[kind] = put;
            self.add_kinds(u, &k);
            left -= put;
            sink.emit(|| Event::Placed { player: p, territory: u, count: put, source, unit: typed });
        }
        if left > 0 && spill {
            sink.emit(|| Event::ReinforcementsLost { player: p, count: left });
        }
    }

    /// Each player's marshals start on their largest territories, leading all but one unit
    /// there (up to the army cap).
    fn init_marshals<S: EventSink>(&mut self, sink: &mut S) {
        if !self.marshals_on() {
            return;
        }
        let r = self.rules.marshals.clone();
        for p in 0..self.num_players {
            let mut mine: Vec<TerritoryId> = self.owned_by(p).collect();
            mine.sort_by_key(|&t| (std::cmp::Reverse(self.armies[t as usize]), t));
            for k in 0..r.per_player as usize {
                let t = mine[k % mine.len()];
                let units = self.armies[t as usize].saturating_sub(1 + self.army_units_at(t)).min(r.army_cap);
                let id = self.marshals.len() as MarshalId;
                self.marshals.push(Marshal {
                    id,
                    owner: p,
                    territory: Some(t),
                    units,
                    cavalry: 0,
                    artillery: 0,
                    moves_left: 0,
                    movement: 1,
                    supply: 0,
                    pending: 0,
                    wins: 0,
                    away: 0,
                    aboard: false,
                    earned: 0,
                    rookie: 0,
                    rookie_due: false,
                });
                sink.emit(|| Event::MarshalPlaced { player: p, marshal: id, territory: t, units });
            }
        }
    }

    /// Start of `p`'s turn: marches reset; lost marshals count down and return.
    fn refresh_marshals<S: EventSink>(&mut self, p: PlayerId, sink: &mut S) {
        let home = self.owned_by(p).max_by_key(|&t| (self.armies[t as usize], std::cmp::Reverse(t)));
        for i in 0..self.marshals.len() {
            let m = &mut self.marshals[i];
            if m.owner != p {
                continue;
            }
            if m.territory.is_some() {
                m.moves_left = m.movement;
                continue;
            }
            if m.away == u8::MAX || m.aboard {
                continue;
            }
            m.away = m.away.saturating_sub(1);
            if m.away == 0 {
                if let Some(t) = home {
                    let id = m.id;
                    if m.rookie_due {
                        // A new commander with no levels takes the killed marshal's place.
                        let next = self.marshals.iter().filter(|x| x.owner == p).map(|x| x.rookie).max().unwrap_or(0).saturating_add(1);
                        let m = &mut self.marshals[i];
                        m.rookie_due = false;
                        m.rookie = next;
                        m.movement = 1;
                        m.supply = 0;
                        m.pending = 0;
                        m.earned = 0;
                        m.wins = 0;
                        let name = self.marshal_name(id);
                        sink.emit(|| Event::MarshalRookie { player: p, marshal: id, name });
                    }
                    let m = &mut self.marshals[i];
                    m.territory = Some(t);
                    m.set_kinds(&[0; 3]);
                    m.moves_left = m.movement;
                    sink.emit(|| Event::MarshalPlaced { player: p, marshal: id, territory: t, units: 0 });
                }
            }
        }
    }

    /// The name of marshal `id`: the scenario's commander, or the rookie who replaced him
    /// (`marshals.rookies`; the nation's list cycles with a numeral when it runs out), else
    /// "marshal N" without a scenario.
    pub fn marshal_name(&self, id: MarshalId) -> String {
        let Some(m) = self.marshals.get(id as usize) else { return format!("marshal {id}") };
        let sc = self.scenario.as_ref();
        if m.rookie == 0 {
            return sc.and_then(|sc| sc.marshal_names.get(id as usize).cloned()).unwrap_or_else(|| format!("marshal {id}"));
        }
        let names = sc.and_then(|sc| sc.def.nations.get(m.owner as usize)).map(|n| n.rookies.as_slice()).unwrap_or(&[]);
        if names.is_empty() {
            return format!("rookie {}", m.rookie);
        }
        let k = (m.rookie - 1) as usize;
        let name = &names[k % names.len()];
        match k / names.len() {
            0 => name.clone(),
            r => format!("{name} {}", ["II", "III", "IV", "V"].get(r - 1).copied().unwrap_or("VI")),
        }
    }

    fn lose_marshal<S: EventSink>(&mut self, id: MarshalId, sink: &mut S) {
        self.lose_marshal_as(id, None, sink);
    }

    fn lose_marshal_as<S: EventSink>(&mut self, id: MarshalId, fate: Option<Fate>, sink: &mut S) {
        let base = self.rules.marshals.return_turns.max(1);
        let rookie = fate == Some(Fate::Killed) && self.rules.marshals.rookies;
        let away = match fate {
            Some(Fate::Killed) if rookie => self.rules.marshals.rookie_turns.max(1),
            Some(Fate::Killed) if self.rules.marshals.dead_stay_dead => u8::MAX,
            Some(Fate::Killed) => base.saturating_mul(2),
            _ => base,
        };
        let m = &mut self.marshals[id as usize];
        let Some(t) = m.territory.take() else { return };
        m.set_kinds(&[0; 3]);
        m.pending = 0;
        m.earned = 0;
        m.moves_left = 0;
        m.away = away;
        m.rookie_due = rookie;
        let (player, marshal) = (m.owner, m.id);
        sink.emit(|| Event::MarshalLost { player, marshal, territory: t, fate });
    }

    /// Battle ruleset: a marshal whose army was destroyed is killed or captured on a roll.
    fn lose_in_battle<D: Dice + ?Sized, S: EventSink>(&mut self, id: MarshalId, dice: &mut D, sink: &mut S) {
        if self.marshals[id as usize].territory.is_none() {
            return;
        }
        let roll = dice.below(6) as u8 + 1;
        let fate = if roll <= self.rules.battles.killed_on { Fate::Killed } else { Fate::Captured };
        self.lose_marshal_as(id, Some(fate), sink);
    }

    fn award_win<S: EventSink>(&mut self, id: MarshalId, sink: &mut S) {
        let r = &self.rules.marshals;
        let (mmax, smax) = (r.movement_max, r.supply_max);
        let m = &mut self.marshals[id as usize];
        m.wins += 1;
        let room = (mmax - m.movement.min(mmax)) + (smax - m.supply.min(smax));
        let level = m.wins % r.level_wins.max(1) == 0 && ((m.pending + m.earned) as u32) < room as u32;
        if level {
            if r.level_after_turn {
                m.earned += 1;
            } else {
                m.pending += 1;
            }
        }
        let no_level = !level;
        let (player, marshal) = (m.owner, m.id);
        sink.emit(|| Event::MarshalVictory { player, marshal, no_level });
    }

    /// `MarchArmy`: a move into an own territory, or an attack to the end into an enemy one.
    fn march<D: Dice + ?Sized, S: EventSink>(&mut self, id: MarshalId, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let from = self.marshals[id as usize].territory.expect("checked");
        let movers = self.march_attackers(id);
        if self.owner[to as usize] == p || self.can_stay(p, to) {
            let k = self.commit_kinds(id, movers);
            self.move_kinds(from, to, &k);
            let m = &mut self.marshals[id as usize];
            m.set_kinds(&k);
            m.territory = Some(to);
            m.moves_left -= 1;
            let units = self.units_on().then_some(k);
            sink.emit(|| Event::ArmyMoved { player: p, marshal: id, from, to, count: movers, units });
            return;
        }
        if self.battles_on() {
            self.start_battle(id, to, dice, sink);
            return;
        }
        let defender = self.defending_marshal(to);
        let (al, dl, rolls) = dice.blitz(movers, self.armies[to as usize]);
        self.armies[from as usize] -= al;
        self.armies[to as usize] -= dl;
        self.fix_units(to);
        {
            let m = &mut self.marshals[id as usize];
            m.units = movers - al;
            m.moves_left = 0;
        }
        sink.emit(|| Event::Battle { from, to, attacker_losses: al, defender_losses: dl, rolls, by_unit: None, landing: false, phases: Vec::new() });
        let won = self.armies[to as usize] == 0;
        sink.emit(|| Event::ArmyBattle { attacker: Some(id), defender, attacker_won: won });
        if !won {
            self.lose_marshal(id, sink);
            if let Some(d) = defender {
                self.award_win(d, sink);
            }
            return;
        }
        let prev = self.owner[to as usize];
        sink.emit(|| Event::Conquered { player: p, from, to, previous_owner: prev });
        let over = self.take_territory(to, sink);
        let survivors = movers - al;
        self.armies[from as usize] -= survivors;
        self.armies[to as usize] += survivors;
        self.marshals[id as usize].territory = Some(to);
        sink.emit(|| Event::ArmyMoved { player: p, marshal: id, from, to, count: survivors, units: None });
        self.award_win(id, sink);
        if over {
            self.finish(EndReason::Conquest, sink);
        } else if self.hands[p as usize].len() >= self.rules.elimination_trade_hand {
            self.phase = Phase::ForcedTrade;
        }
    }

    // ------------------------------------------------------------------ battles

    pub fn battles_on(&self) -> bool {
        self.rules.battles.enabled && self.marshals_on()
    }

    /// Units still fighting on each side of the current battle: (attackers, defenders).
    pub fn battle_strength(&self) -> (u32, u32) {
        let Some(b) = &self.battle else { return (0, 0) };
        let a = b.attackers.iter().map(|x| x.2).sum::<u32>()
            + b.landing.as_ref().map_or(0, |l| units::total(&l.total()))
            + b.garrison.as_ref().map_or(0, units::total);
        let d = self.armies[b.to as usize] + b.defenders.iter().map(|x| x.2).sum::<u32>();
        (a, d)
    }

    /// Start an army battle: army `id` attacks `to`; with joining on, the attacker's other
    /// armies next to `to` and the defender's armies next to `to` join (each keeping one unit
    /// at home if nothing else holds it). The first round is fought at once.
    /// Marches army `id` would need to reach `to` (through its owner's territories, the last
    /// step into `to`), if within `limit`.
    fn reach(&self, id: MarshalId, to: TerritoryId, limit: u32) -> bool {
        let m = &self.marshals[id as usize];
        let Some(start) = m.territory else { return false };
        if start == to || limit == 0 {
            return false;
        }
        let mut frontier = vec![start];
        let mut seen = vec![false; self.map.num_territories()];
        seen[start as usize] = true;
        for _ in 0..limit {
            let mut next = Vec::new();
            for &t in &frontier {
                for &n in self.map.neighbours(t) {
                    if n == to {
                        return true;
                    }
                    if !seen[n as usize] && self.owner[n as usize] == m.owner {
                        seen[n as usize] = true;
                        next.push(n);
                    }
                }
            }
            frontier = next;
        }
        false
    }

    /// Units army `id` can commit to the current battle: its units, keeping the last unit of
    /// its territory at home after what other armies from there already committed.
    pub fn spare_units(&self, id: MarshalId) -> u32 {
        let m = &self.marshals[id as usize];
        let Some(t) = m.territory else { return 0 };
        if self.owner[t as usize] != m.owner {
            // A guest: all of its army (its host holds the territory).
            return m.units;
        }
        let mine = |id: MarshalId| self.marshals[id as usize].owner == m.owner;
        let committed: u32 = self
            .battle
            .iter()
            .flat_map(|b| b.attackers.iter().chain(b.defenders.iter()))
            .filter(|x| x.1 == t && mine(x.0))
            .map(|x| x.2)
            .sum::<u32>()
            + self.battle.iter().filter(|b| b.from == t && m.owner == self.current).map(|b| b.garrison.as_ref().map_or(0, units::total)).sum::<u32>();
        m.units.min(self.own_units_at(t).saturating_sub(1).saturating_sub(committed))
    }

    /// The attacker's armies that may still join the declared battle (`join` phase): marches
    /// left this turn enough to reach it, units to spare, not already in.
    pub fn join_candidates(&self) -> Vec<MarshalId> {
        let Some(b) = &self.battle else { return Vec::new() };
        if !self.rules.battles.join {
            return Vec::new();
        }
        self.marshals
            .iter()
            .filter(|m| m.owner == self.current && m.territory.is_some() && m.territory != Some(b.to))
            .filter(|m| !b.attackers.iter().any(|x| x.0 == m.id))
            .filter(|m| self.reach(m.id, b.to, m.moves_left as u32) && self.spare_units(m.id) > 0)
            .map(|m| m.id)
            .collect()
    }

    /// The defender's armies that join the battle under the standing rule: armies of the
    /// defender within their movement skill of the battle join, largest first, while its chance
    /// of holding is below `defender_join_p`. Returns (marshal, territory, units).
    pub fn defender_joiners(&self) -> Vec<(MarshalId, TerritoryId, u32)> {
        let Some(b) = &self.battle else { return Vec::new() };
        self.defender_joiners_in(b)
    }

    /// `defender_joiners` for battle `b` (the current one, or one an agent previews).
    fn defender_joiners_in(&self, b: &ArmyBattle) -> Vec<(MarshalId, TerritoryId, u32)> {
        if !self.rules.battles.join {
            return Vec::new();
        }
        let mut cands: Vec<(MarshalId, TerritoryId, u32)> = self
            .marshals
            .iter()
            .filter(|m| m.owner == b.defender && m.territory.is_some() && m.territory != Some(b.to))
            .filter(|m| self.reach(m.id, b.to, m.movement as u32))
            .map(|m| (m.id, m.territory.unwrap(), self.spare_units(m.id)))
            .filter(|x| x.2 > 0)
            .collect();
        cands.sort_by_key(|x| (std::cmp::Reverse(x.2), x.0));
        let a: u32 = b.attackers.iter().map(|x| x.2).sum::<u32>()
            + b.landing.as_ref().map_or(0, |l| units::total(&l.total()))
            + b.garrison.as_ref().map_or(0, units::total);
        let mut d = self.armies[b.to as usize];
        let typed = self.units_on();
        let a_k = Self::attacker_side(b);
        let mut d_k = self.kinds_at(b.to);
        let mut out = Vec::new();
        let mut used: std::collections::HashMap<TerritoryId, u32> = std::collections::HashMap::new();
        let combat = self.combat_with(b.lead().is_some(), b.defending_marshal.is_some() || self.defending_marshal(b.to).is_some());
        for (id, t, units) in cands {
            let p_att = if typed { units::p_win_with(&a_k, &d_k, b.rounds == 0, &combat) } else { battle_odds().p_win(a, d) };
            if 1.0 - p_att >= self.rules.battles.defender_join_p {
                break;
            }
            // Armies sharing a territory share its spare units.
            let u = used.entry(t).or_insert(0);
            let c = units.min(self.armies[t as usize].saturating_sub(1).saturating_sub(*u));
            if c == 0 {
                continue;
            }
            *u += c;
            d += c;
            if typed {
                units::add(&mut d_k, &self.commit_kinds(id, c));
            }
            out.push((id, t, c));
        }
        out
    }

    /// Sides of the battle army `id` would fight attacking `to` if every attacker army within
    /// reach joined, and the defender's standing rule then added its armies: (attackers,
    /// defenders). For agents' estimates.
    pub fn preview_battle(&self, id: MarshalId, to: TerritoryId) -> (u32, u32) {
        let (a, d) = self.preview_battle_kinds(id, to);
        (units::total(&a), units::total(&d))
    }

    /// `preview_battle` by unit type (all infantry when unit types are off).
    pub fn preview_battle_kinds(&self, id: MarshalId, to: TerritoryId) -> (Kinds, Kinds) {
        let mut s = self.clone();
        let Some(from) = s.marshals[id as usize].territory else { return ([0; 3], self.kinds_at(to)) };
        let lead = s.march_attackers(id);
        let lead_k = s.commit_kinds(id, lead);
        s.marshals[id as usize].moves_left = 0;
        let typed = s.units_on();
        s.battle = Some(ArmyBattle {
            from,
            to,
            defender: s.owner[to as usize],
            attackers: vec![(id, from, lead)],
            defenders: Vec::new(),
            attacker_units: if typed { vec![lead_k] } else { Vec::new() },
            defender_units: Vec::new(),
            defending_marshal: None,
            rounds: 0,
            landing: None,
            walls: self.walls(to),
            garrison: None,
        });
        let mut a_k = lead_k;
        while let Some(&m) = s.join_candidates().first() {
            let t = s.marshals[m as usize].territory.unwrap();
            let c = s.spare_units(m);
            let k = s.commit_kinds(m, c);
            units::add(&mut a_k, &k);
            s.marshals[m as usize].moves_left = 0;
            let bm = s.battle.as_mut().unwrap();
            bm.attackers.push((m, t, c));
            if typed {
                bm.attacker_units.push(k);
            }
        }
        let mut d_k = s.defence_kinds(to);
        for (m, _, c) in s.defender_joiners() {
            units::add(&mut d_k, &s.commit_kinds(m, c));
        }
        (a_k, d_k)
    }

    fn sum_kinds(v: &[Kinds]) -> Kinds {
        let mut k = [0; 3];
        for x in v {
            units::add(&mut k, x);
        }
        k
    }

    /// Unit types: both sides of the current battle by type (attackers, defenders with the
    /// target's units).
    pub fn battle_kinds(&self) -> (Kinds, Kinds) {
        let Some(b) = &self.battle else { return ([0; 3], [0; 3]) };
        let mut d = Self::sum_kinds(&b.defender_units);
        units::add(&mut d, &self.kinds_at(b.to));
        d[INF] += b.walls;
        (Self::attacker_side(b), d)
    }

    /// A marshal's level for `marshals.battle_dice`: skill levels gained (spent or pending).
    pub fn marshal_level(&self, id: MarshalId) -> u32 {
        let m = &self.marshals[id as usize];
        m.movement.saturating_sub(1) as u32 + m.supply as u32 + m.pending as u32 + m.earned as u32
    }

    /// Extra melee dice of the current battle's sides (`marshals.battle_dice` per level of the
    /// attacking lead marshal and of the defending marshal).
    pub fn battle_bonus_dice(&self) -> (u32, u32) {
        let k = self.rules.marshals.battle_dice;
        let Some(b) = self.battle.as_ref().filter(|_| k > 0) else { return (0, 0) };
        let a = b.lead().map_or(0, |m| self.marshal_level(m));
        let d = b.defending_marshal.map_or(0, |m| self.marshal_level(m));
        (k * a, k * d)
    }

    /// Combat values under the rules (`UnitRules::infantry_attack`, `supported_attack`), no
    /// marshal dice: skirmishes and agents' estimates of garrison attacks.
    pub fn combat(&self) -> units::Combat {
        units::Combat::from_rules(&self.rules.units)
    }

    /// Combat values with marshal dice (`UnitRules::marshal_die`) for a battle where the
    /// attacking side has a lead marshal (`att`) and the defending side a marshal (`def`).
    pub fn combat_with(&self, att: bool, def: bool) -> units::Combat {
        self.combat().with_marshals(&self.rules.units, att, def)
    }

    /// Combat values of an army attack on `to` (its lead marshal, and the marshal standing on
    /// `to` if any): for agents' estimates.
    pub fn march_combat(&self, to: TerritoryId) -> units::Combat {
        self.combat_with(true, self.defending_marshal(to).is_some())
    }

    /// Combat values of the current battle: the marshal dice of its lead attacking marshal and
    /// its defending marshal, if the rule is on.
    pub fn battle_combat(&self) -> units::Combat {
        let Some(b) = &self.battle else { return self.combat() };
        self.combat_with(b.lead().is_some(), b.defending_marshal.is_some() || self.defending_marshal(b.to).is_some())
    }

    /// The attacker's chance of winning the current battle fought to the end (typed estimate
    /// with unit types, the Risk odds table otherwise). Marshal bonus dice count as that many
    /// extra infantry (an estimate).
    pub fn battle_p_win(&self) -> f64 {
        if self.units_on() {
            let (mut a, mut d) = self.battle_kinds();
            let (ba, bd) = self.battle_bonus_dice();
            a[0] += ba;
            d[0] += bd;
            let salvo = self.battle.as_ref().is_some_and(|b| b.rounds == 0);
            units::p_win_with(&a, &d, salvo, &self.battle_combat())
        } else {
            let (a, d) = self.battle_strength();
            battle_odds().p_win(a, d)
        }
    }

    /// Declare an army battle: army `id` attacks `to`. If the attacker has armies that can join,
    /// it chooses them in the `join` phase; otherwise the battle starts at once.
    fn start_battle<D: Dice + ?Sized, S: EventSink>(&mut self, id: MarshalId, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let from = self.marshals[id as usize].territory.expect("checked");
        let defender = self.owner[to as usize];
        let lead = self.march_attackers(id);
        let lead_k = self.commit_kinds(id, lead);
        self.marshals[id as usize].moves_left = 0;
        let typed = self.units_on();
        self.battle = Some(ArmyBattle {
            from,
            to,
            defender,
            attackers: vec![(id, from, lead)],
            defenders: Vec::new(),
            attacker_units: if typed { vec![lead_k] } else { Vec::new() },
            defender_units: Vec::new(),
            defending_marshal: None,
            rounds: 0,
            landing: None,
            walls: self.walls(to),
            garrison: None,
        });
        if self.join_candidates().is_empty() {
            self.begin_fighting(dice, sink);
        } else {
            self.phase = Phase::Join;
        }
    }

    /// Garrison battles (`battles.garrison`): garrison attack from `from` on `to` with every
    /// free garrison unit, opened like an army attack (a `join` phase if the attacker has
    /// armies within reach, else the first round at once).
    fn start_garrison_battle<D: Dice + ?Sized, S: EventSink>(&mut self, from: TerritoryId, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let k = self.attack_kinds(from);
        self.battle = Some(ArmyBattle {
            from,
            to,
            defender: self.owner[to as usize],
            attackers: Vec::new(),
            defenders: Vec::new(),
            attacker_units: Vec::new(),
            defender_units: Vec::new(),
            defending_marshal: None,
            rounds: 0,
            landing: None,
            walls: self.walls(to),
            garrison: Some(k),
        });
        if self.join_candidates().is_empty() {
            self.begin_fighting(dice, sink);
        } else {
            self.phase = Phase::Join;
        }
    }

    /// Garrison battles: the sides of a garrison attack from `from` on `to` before any army
    /// joins (the attacker chooses those), with the defender's standing joiners: (attackers,
    /// defenders with walls), and whether the defence has a marshal. For agents' estimates.
    pub fn preview_garrison_battle(&self, from: TerritoryId, to: TerritoryId) -> (Kinds, Kinds, bool) {
        let a = self.attack_kinds(from);
        let mut d = self.defence_kinds(to);
        let b = ArmyBattle {
            from,
            to,
            defender: self.owner[to as usize],
            attackers: Vec::new(),
            defenders: Vec::new(),
            attacker_units: Vec::new(),
            defender_units: Vec::new(),
            defending_marshal: None,
            rounds: 0,
            landing: None,
            walls: self.walls(to),
            garrison: Some(a),
        };
        // No battle is in progress when an agent previews one, so spare units are as now.
        let joiners = self.defender_joiners_in(&b);
        for &(m, _, c) in &joiners {
            units::add(&mut d, &self.commit_kinds(m, c));
        }
        (a, d, self.defending_marshal(to).is_some() || !joiners.is_empty())
    }

    /// Garrison attacks are army battles (`battles.garrison`, with unit types and battles).
    pub fn garrison_battles(&self) -> bool {
        self.rules.battles.garrison && self.battles_on() && self.units_on()
    }

    /// The defender's armies join by its standing rule, then the first round is fought.
    fn begin_fighting<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let joiners = self.defender_joiners();
        let def_units: Vec<Kinds> =
            if self.units_on() { joiners.iter().map(|&(m, _, c)| self.commit_kinds(m, c)).collect() } else { Vec::new() };
        let b = self.battle.as_mut().expect("in battle");
        let (to, owner) = (b.to, b.defender);
        b.defenders = joiners.clone();
        b.defender_units = def_units;
        for &(marshal, from, count) in &joiners {
            sink.emit(|| Event::ArmyJoined { player: owner, marshal, from, to, count });
        }
        let dm = self.defending_marshal(to).or_else(|| joiners.iter().max_by_key(|x| (x.2, std::cmp::Reverse(x.0))).map(|x| x.0));
        self.battle.as_mut().unwrap().defending_marshal = dm;
        self.phase = Phase::Battle;
        let landing = self.battle.as_ref().is_some_and(|b| b.landing.is_some());
        if landing && self.rules.naval.landing_first_round {
            self.landing_first_round(dice, sink);
            if self.battle_strength().0 == 0 {
                self.attacker_loses(dice, sink);
                return;
            }
        }
        self.fight_round(dice, sink);
        // A landing can't retreat, so it is fought to the end at once.
        while landing && self.phase == Phase::Battle && self.battle.is_some() {
            self.fight_round(dice, sink);
        }
    }

    /// Take `n` losses off a list of contributions, one at a time from the largest.
    fn allocate(counts: &[u32], n: u32) -> Vec<u32> {
        let mut left = counts.to_vec();
        let mut loss = vec![0u32; counts.len()];
        for _ in 0..n {
            let Some(i) = (0..left.len()).filter(|&i| left[i] > 0).max_by_key(|&i| (left[i], std::cmp::Reverse(i))) else { break };
            left[i] -= 1;
            loss[i] += 1;
        }
        loss
    }

    /// Apply losses to the attacking armies (`loss[i]` for `attackers[i]`), emitting `battle`
    /// for the lead army's territory and `army_losses` for joined ones. Returns the lead's.
    fn hit_attackers<S: EventSink>(&mut self, loss: &[u32], sink: &mut S) -> u32 {
        let p = self.current;
        let b = self.battle.as_mut().expect("in battle");
        let mut lead = 0;
        for (i, x) in b.attackers.iter_mut().enumerate() {
            let l = loss[i];
            if l == 0 {
                continue;
            }
            x.2 -= l;
            self.armies[x.1 as usize] -= l;
            self.marshals[x.0 as usize].units -= l;
            if i == 0 {
                lead = l;
            } else {
                let (marshal, territory) = (x.0, x.1);
                sink.emit(|| Event::ArmyLosses { player: p, marshal, territory, count: l, by_unit: None });
            }
        }
        lead
    }

    /// Apply defender losses: `home` on the target territory (garrison first, then its armies),
    /// `loss[i]` on joined `defenders[i]`.
    fn hit_defenders<S: EventSink>(&mut self, home: u32, loss: &[u32], sink: &mut S) {
        let b = self.battle.as_mut().expect("in battle");
        let to = b.to;
        let owner = b.defender;
        for (i, x) in b.defenders.iter_mut().enumerate() {
            let l = loss[i];
            if l == 0 {
                continue;
            }
            x.2 -= l;
            self.armies[x.1 as usize] -= l;
            self.marshals[x.0 as usize].units -= l;
            let (marshal, territory) = (x.0, x.1);
            sink.emit(|| Event::ArmyLosses { player: owner, marshal, territory, count: l, by_unit: None });
        }
        self.armies[to as usize] -= home;
        self.fix_units(to);
    }

    /// One round of the current battle (up to `rolls_per_round` rolls), then the outcome: a
    /// side is gone, or the defenders may retreat, or the attacker decides next.
    fn fight_round<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        if self.units_on() {
            return self.fight_round_typed(dice, sink);
        }
        let (from, to) = {
            let b = self.battle.as_mut().expect("in battle");
            b.rounds += 1;
            (b.from, b.to)
        };
        let (mut lead_loss, mut home_loss, mut rolls) = (0, 0, 0);
        for _ in 0..self.rules.battles.rolls_per_round.max(1) {
            let (a, d) = self.battle_strength();
            if a == 0 || d == 0 {
                break;
            }
            let (al, dl) = dice.roll(a.min(3) as u8, d.min(2) as u8);
            rolls += 1;
            let b = self.battle.as_ref().unwrap();
            let att: Vec<u32> = b.attackers.iter().map(|x| x.2).collect();
            lead_loss += self.hit_attackers(&Self::allocate(&att, al as u32), sink);
            // Defender losses fall on the joined armies first (the field army covering the
            // territory), and on the territory itself only once they are gone: the target
            // empties only when every defender has fallen.
            let b = self.battle.as_ref().unwrap();
            let joined: Vec<u32> = b.defenders.iter().map(|x| x.2).collect();
            let on_joined = (dl as u32).min(joined.iter().sum());
            let loss = Self::allocate(&joined, on_joined);
            let home = dl as u32 - on_joined;
            home_loss += home;
            self.hit_defenders(home, &loss, sink);
        }
        let landing = self.battle.as_ref().is_some_and(|b| b.landing.is_some());
        sink.emit(|| Event::Battle { from, to, attacker_losses: lead_loss, defender_losses: home_loss, rolls, by_unit: None, landing, phases: Vec::new() });
        self.after_round(dice, sink);
    }

    /// Unit types: one round of the current battle, Shogun-style. Before round 1 both sides'
    /// artillery fire an opening salvo; each round is a ranged phase (artillery) then a melee
    /// phase (infantry and cavalry), both sides firing at once, casualties removed after each
    /// phase. `rolls` in the `battle` event counts the phases fought.
    fn fight_round_typed<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let (from, to, first) = {
            let b = self.battle.as_mut().expect("in battle");
            b.rounds += 1;
            (b.from, b.to, b.rounds == 1)
        };
        let (mut lead, mut home, mut phases) = ([0u32; 3], [0u32; 3], 0);
        let mut steps = vec![true, true, false];
        if !first {
            steps.remove(0);
        }
        // Each phase's dice, hits and losses, for the event's `phases` (only when logging).
        let mut log: Vec<crate::action::BattlePhase> = Vec::new();
        for ranged in steps {
            let (a, d) = self.battle_kinds();
            if units::total(&a) == 0 || units::total(&d) == 0 {
                break;
            }
            phases += 1;
            // The same dice in the same order as `ranged_hits` / `melee_hits` (attacker with
            // its marshal die, then its marshal's bonus dice in melee, then the defender's), by
            // firing type. The marshal slot of the logged phase holds the die and bonus dice.
            let (ba, bd) = if ranged { (0, 0) } else { self.battle_bonus_dice() };
            let c = self.battle_combat();
            let (mut xa, mut ya) = units::fire_by_type(&a, true, ranged, &c, dice);
            let ka = units::roll(dice, ba, 2);
            let (mut xd, mut yd) = units::fire_by_type(&d, false, ranged, &c, dice);
            let kd = units::roll(dice, bd, 2);
            (xa[3], ya[3], xd[3], yd[3]) = (xa[3] + ba, ya[3] + ka, xd[3] + bd, yd[3] + kd);
            let (ha, hd) = if ranged {
                (ya.iter().sum::<u32>(), yd.iter().sum::<u32>())
            } else {
                let ha: u32 = ya.iter().sum();
                let hd: u32 = yd.iter().sum();
                (ha.min(units::total(&d)), hd.min(units::total(&a)))
            };
            let ha = units::cap_mutual(ha, hd, units::total(&a), units::total(&d));
            let att_loss = units::allocate(&self.attacker_contribs(), hd);
            units::add(&mut lead, &self.hit_attackers_typed(&att_loss, sink));
            // Joined defenders first (the field army covering the territory), then the target.
            let b = self.battle.as_ref().unwrap();
            let joined: u32 = b.defender_units.iter().map(units::total).sum();
            let on_joined = ha.min(joined);
            let def_loss = units::allocate(&b.defender_units, on_joined);
            // Then the walls, then the target's own units.
            let on_walls = (ha - on_joined).min(b.walls);
            let h = units::pick_casualties(&self.kinds_at(to), ha - on_joined - on_walls);
            self.battle.as_mut().unwrap().walls -= on_walls;
            units::add(&mut home, &h);
            self.hit_defenders_typed(&h, &def_loss, sink);
            if sink.enabled() {
                let (mut la, mut ld) = ([0u32; 3], h);
                att_loss.iter().for_each(|x| units::add(&mut la, x));
                def_loss.iter().for_each(|x| units::add(&mut ld, x));
                let phase = match (ranged, phases == 1 && first) {
                    (true, true) => crate::action::CombatPhase::Salvo,
                    (true, false) => crate::action::CombatPhase::Ranged,
                    _ => crate::action::CombatPhase::Melee,
                };
                log.push(crate::action::BattlePhase {
                    phase,
                    attacker: crate::action::PhaseFire { dice: xa, hits: ya, lost: la, walls: 0 },
                    defender: crate::action::PhaseFire { dice: xd, hits: yd, lost: ld, walls: on_walls },
                });
            }
        }
        let by_unit = Some(crate::action::UnitLosses { attacker: lead, defender: home });
        let (al, dl) = (units::total(&lead), units::total(&home));
        let landing = self.battle.as_ref().is_some_and(|b| b.landing.is_some());
        sink.emit(|| Event::Battle { from, to, attacker_losses: al, defender_losses: dl, rolls: phases, by_unit, landing, phases: log });
        self.after_round(dice, sink);
    }

    /// Unit types: losses on the attacking side, parallel to `attacker_contribs` (a landing
    /// party's garrison units and armies, then `attackers`); `army_losses` for joined armies.
    /// Returns the lead's (the whole landing party's in a landing, else the first army's).
    fn hit_attackers_typed<S: EventSink>(&mut self, loss: &[Kinds], sink: &mut S) -> Kinds {
        let p = self.current;
        let mut lead = [0; 3];
        let b = self.battle.clone().expect("in battle");
        let mut off = 0;
        if let Some(l) = &b.landing {
            off = 1 + l.armies.len();
            let bm = self.battle.as_mut().unwrap();
            let lm = bm.landing.as_mut().unwrap();
            units::sub(&mut lm.units, &loss[0]);
            units::add(&mut lead, &loss[0]);
            for (j, &(m, _)) in l.armies.iter().enumerate() {
                let x = loss[1 + j];
                units::sub(&mut lm.armies[j].1, &x);
                units::add(&mut lead, &x);
                let _ = m;
            }
            for (j, &(m, _)) in l.armies.iter().enumerate() {
                self.army_remove(m, &loss[1 + j]);
            }
        }
        if b.garrison.is_some() {
            // A garrison battle: the garrison's losses fall on its territory.
            let l = loss[off];
            off += 1;
            let bm = self.battle.as_mut().unwrap();
            units::sub(bm.garrison.as_mut().unwrap(), &l);
            self.remove_kinds(b.from, &l);
            lead = l;
        }
        for (i, &(id, t, _)) in b.attackers.iter().enumerate() {
            let l = loss[off + i];
            let n = units::total(&l);
            if n == 0 {
                continue;
            }
            let bm = self.battle.as_mut().unwrap();
            bm.attackers[i].2 -= n;
            units::sub(&mut bm.attacker_units[i], &l);
            self.remove_kinds(t, &l);
            self.army_remove(id, &l);
            if i == 0 && b.landing.is_none() && b.garrison.is_none() {
                lead = l;
            } else {
                sink.emit(|| Event::ArmyLosses { player: p, marshal: id, territory: t, count: n, by_unit: Some(l) });
            }
        }
        lead
    }

    /// Unit types: losses `home` on the target (garrison first), `loss[i]` on joined
    /// `defenders[i]`.
    fn hit_defenders_typed<S: EventSink>(&mut self, home: &Kinds, loss: &[Kinds], sink: &mut S) {
        let b = self.battle.clone().expect("in battle");
        for (i, &(id, t, _)) in b.defenders.iter().enumerate() {
            let l = loss[i];
            let n = units::total(&l);
            if n == 0 {
                continue;
            }
            let bm = self.battle.as_mut().unwrap();
            bm.defenders[i].2 -= n;
            units::sub(&mut bm.defender_units[i], &l);
            self.remove_kinds(t, &l);
            self.army_remove(id, &l);
            let owner = b.defender;
            sink.emit(|| Event::ArmyLosses { player: owner, marshal: id, territory: t, count: n, by_unit: Some(l) });
        }
        self.take_home_losses(b.to, home);
    }

    fn after_round<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let (a, d) = self.battle_strength();
        if d == 0 {
            self.attacker_wins(dice, sink);
        } else if a == 0 {
            self.attacker_loses(dice, sink);
        } else {
            self.maybe_defender_retreats(dice, sink);
        }
    }

    /// Hits on a retreating side: a free round (up to 3 dice hitting on `free_hit`) plus
    /// pursuit dice for `pursuit_share` of the winner's army units (hitting on `pursuit_hit`).
    fn retreat_hits<D: Dice + ?Sized>(&self, winner_units: u32, winner_army_units: u32, dice: &mut D) -> (u32, u32) {
        let r = &self.rules.battles;
        let roll = |dice: &mut D, n: u32, hit: u8| (0..n).filter(|_| dice.below(6) as u8 + 1 >= hit).count() as u32;
        let free = roll(dice, winner_units.min(3), r.free_hit);
        let pursuers = (winner_army_units as f64 * r.pursuit_share).ceil() as u32;
        let pursuit = roll(dice, pursuers, r.pursuit_hit);
        (free, pursuit)
    }

    /// Defending armies (on the target and joined) withdraw when their chance of holding drops
    /// below `defender_retreat_p`. A garrison on the target fights on alone.
    fn maybe_defender_retreats<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        if self.units_on() {
            return self.maybe_defender_retreats_typed(dice, sink);
        }
        let b = self.battle.clone().expect("in battle");
        let (a, d) = self.battle_strength();
        let home_army = self.army_units_at(b.to);
        let joined: u32 = b.defenders.iter().map(|x| x.2).sum();
        if home_army + joined == 0 || 1.0 - battle_odds().p_win(a, d) >= self.rules.battles.defender_retreat_p {
            return;
        }
        // Where the armies on the target go: the defender's adjacent territory with most units.
        let refuge = self
            .map
            .neighbours(b.to)
            .iter()
            .copied()
            .filter(|&t| self.owner[t as usize] == b.defender)
            .max_by_key(|&t| (self.armies[t as usize], std::cmp::Reverse(t)));
        let leaving_home = if refuge.is_some() { home_army } else { 0 };
        if leaving_home + joined == 0 {
            return;
        }
        let attacker_army_units = a;
        let (free, pursuit) = self.retreat_hits(a, attacker_army_units, dice);
        // Spread the hits over the retreating armies (home armies as one, joined ones).
        let mut parts = vec![leaving_home];
        parts.extend(b.defenders.iter().map(|x| x.2));
        let loss = Self::allocate(&parts, free + pursuit);
        let total: u32 = loss.iter().sum();
        let pursuit_part = pursuit.min(total);
        // Home armies: losses come out of the armies there (not the garrison).
        if loss[0] > 0 {
            let mut left = loss[0];
            for m in self.marshals.iter_mut().filter(|m| m.territory == Some(b.to)) {
                let cut = left.min(m.units);
                m.units -= cut;
                left -= cut;
            }
            self.armies[b.to as usize] -= loss[0];
            let (player, territory, count) = (b.defender, b.to, loss[0]);
            sink.emit(|| Event::Pursuit { player, territory, count, pursuit: pursuit_part.min(count), by_unit: None });
        }
        for (i, x) in b.defenders.iter().enumerate() {
            let l = loss[i + 1];
            if l > 0 {
                self.armies[x.1 as usize] -= l;
                self.marshals[x.0 as usize].units -= l;
                let (player, territory) = (b.defender, x.1);
                sink.emit(|| Event::Pursuit { player, territory, count: l, pursuit: 0, by_unit: None });
            }
        }
        // Armies on the target move to the refuge; joined armies just withdraw.
        let home_ids: Vec<MarshalId> = self.marshals.iter().filter(|m| m.territory == Some(b.to)).map(|m| m.id).collect();
        for id in home_ids {
            let units = self.marshals[id as usize].units;
            match refuge {
                Some(r) => {
                    self.armies[b.to as usize] -= units;
                    self.armies[r as usize] += units;
                    self.marshals[id as usize].territory = Some(r);
                    let player = b.defender;
                    sink.emit(|| Event::ArmyMoved { player, marshal: id, from: b.to, to: r, count: units, units: None });
                }
                None if units == 0 => self.lose_in_battle(id, dice, sink),
                None => {}
            }
        }
        for x in &b.defenders {
            if self.marshals[x.0 as usize].units == 0 {
                self.lose_in_battle(x.0, dice, sink);
            }
        }
        let (player, territory) = (b.defender, b.to);
        sink.emit(|| Event::Retreat { player, territory, attacker: false, to: refuge });
        if let Some(bb) = self.battle.as_mut() {
            bb.defenders.clear();
        }
        if self.armies[b.to as usize] == 0 {
            self.attacker_wins(dice, sink);
        }
    }

    /// Unit types: `maybe_defender_retreats` with typed odds, a typed free round (every
    /// attacking unit fires once at its attack value) and pursuit by the attackers' cavalry.
    fn maybe_defender_retreats_typed<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let b = self.battle.clone().expect("in battle");
        let home_ids: Vec<MarshalId> = self.marshals.iter().filter(|m| m.territory == Some(b.to)).map(|m| m.id).collect();
        let mut home_army = [0u32; 3];
        for &id in &home_ids {
            units::add(&mut home_army, &self.army_kinds(id));
        }
        let joined: u32 = b.defenders.iter().map(|x| x.2).sum();
        if units::total(&home_army) + joined == 0 || 1.0 - self.battle_p_win() >= self.rules.battles.defender_retreat_p {
            return;
        }
        let refuge = self
            .map
            .neighbours(b.to)
            .iter()
            .copied()
            .filter(|&t| self.owner[t as usize] == b.defender)
            .max_by_key(|&t| (self.armies[t as usize], std::cmp::Reverse(t)));
        let leaving_home = if refuge.is_some() { home_army } else { [0; 3] };
        if units::total(&leaving_home) + joined == 0 {
            return;
        }
        let (winner, _) = self.battle_kinds();
        let mut parts = vec![leaving_home];
        parts.extend(b.defender_units.iter().copied());
        let mut fleeing = [0u32; 3];
        for k in &parts {
            units::add(&mut fleeing, k);
        }
        let (free, pursuit) = units::retreat_hits(&winner, true, &fleeing, &self.rules.units, dice);
        let loss = units::allocate(&parts, free + pursuit);
        let total: u32 = loss.iter().map(units::total).sum();
        let mut pursuit_left = pursuit.min(total);
        if units::total(&loss[0]) > 0 {
            // Home armies: losses come out of the armies there (not the garrison), each type
            // from the armies in id order.
            let mut left = loss[0];
            for &id in &home_ids {
                let mk = self.army_kinds(id);
                let mut cut = [0u32; 3];
                for i in 0..3 {
                    cut[i] = left[i].min(mk[i]);
                    left[i] -= cut[i];
                }
                self.army_remove(id, &cut);
            }
            self.remove_kinds(b.to, &loss[0]);
            let count = units::total(&loss[0]);
            let pu = pursuit_left.min(count);
            pursuit_left -= pu;
            let (player, territory, by_unit) = (b.defender, b.to, Some(loss[0]));
            sink.emit(|| Event::Pursuit { player, territory, count, pursuit: pu, by_unit });
        }
        for (i, x) in b.defenders.iter().enumerate() {
            let l = loss[i + 1];
            let count = units::total(&l);
            if count > 0 {
                self.remove_kinds(x.1, &l);
                self.army_remove(x.0, &l);
                let pu = pursuit_left.min(count);
                pursuit_left -= pu;
                let (player, territory) = (b.defender, x.1);
                sink.emit(|| Event::Pursuit { player, territory, count, pursuit: pu, by_unit: Some(l) });
            }
        }
        for id in home_ids {
            let k = self.army_kinds(id);
            let units = units::total(&k);
            match refuge {
                Some(r) => {
                    self.move_kinds(b.to, r, &k);
                    self.marshals[id as usize].territory = Some(r);
                    let player = b.defender;
                    sink.emit(|| Event::ArmyMoved { player, marshal: id, from: b.to, to: r, count: units, units: Some(k) });
                }
                None if units == 0 => self.lose_in_battle(id, dice, sink),
                None => {}
            }
        }
        for x in &b.defenders {
            if self.marshals[x.0 as usize].units == 0 {
                self.lose_in_battle(x.0, dice, sink);
            }
        }
        let (player, territory) = (b.defender, b.to);
        sink.emit(|| Event::Retreat { player, territory, attacker: false, to: refuge });
        if let Some(bb) = self.battle.as_mut() {
            bb.defenders.clear();
            bb.defender_units.clear();
        }
        if self.armies[b.to as usize] == 0 {
            self.attacker_wins(dice, sink);
        }
    }

    fn attacker_wins<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let b = self.battle.take().expect("in battle");
        let lead = b.lead();
        sink.emit(|| Event::ArmyBattle { attacker: lead, defender: b.defending_marshal, attacker_won: true });
        for x in &b.defenders {
            if self.marshals[x.0 as usize].units == 0 {
                self.lose_in_battle(x.0, dice, sink);
            }
        }
        // Defending marshals on the target lost their armies there.
        let caught: Vec<MarshalId> = self.marshals.iter().filter(|m| m.territory == Some(b.to)).map(|m| m.id).collect();
        for id in caught {
            self.lose_in_battle(id, dice, sink);
        }
        sink.emit(|| Event::Conquered { player: p, from: b.from, to: b.to, previous_owner: b.defender });
        let over = self.take_territory(b.to, sink);
        if let Some(party) = &b.landing {
            // Landed armies whose units all fell are lost on the beach.
            for &(m, k) in &party.armies {
                if units::total(&k) == 0 {
                    let mm = &mut self.marshals[m as usize];
                    mm.aboard = false;
                    mm.territory = Some(b.to);
                    self.lose_in_battle(m, dice, sink);
                }
            }
            self.landing_won(party, b.to, sink);
        }
        // Only the lead army advances (the largest surviving attacker if the lead fell; in a
        // landing, the landing party).
        // Joined armies stay where they fought from; under forage limits they follow only as
        // far as the conquered territory can feed them (their trains included).
        let garrison_left = b.garrison.as_ref().map_or(0, units::total);
        let advancing = if b.landing.is_some() || garrison_left > 0 {
            None
        } else if b.garrison.is_none() && b.attackers[0].2 > 0 {
            Some(0)
        } else {
            (b.garrison.is_none() as usize..b.attackers.len()).filter(|&i| b.attackers[i].2 > 0).max_by_key(|&i| (b.attackers[i].2, std::cmp::Reverse(i)))
        };
        for (i, &(id, t, n)) in b.attackers.iter().enumerate() {
            if n == 0 {
                if self.marshals[id as usize].units == 0 {
                    self.lose_in_battle(id, dice, sink);
                }
                continue;
            }
            let follows = Some(i) == advancing || {
                self.map.adjacent(t, b.to)
                    && self.rules.forage.enabled
                    && self.armies[b.to as usize] + n <= self.forage_limit(b.to) + self.train(&self.marshals[id as usize])
            };
            if !follows {
                continue;
            }
            let k = if b.attacker_units.is_empty() { [n, 0, 0] } else { b.attacker_units[i] };
            self.move_kinds(t, b.to, &k);
            let m = &mut self.marshals[id as usize];
            m.set_kinds(&k);
            m.territory = Some(b.to);
            m.moves_left = 0;
            let units = (!b.attacker_units.is_empty()).then_some(k);
            sink.emit(|| Event::ArmyMoved { player: p, marshal: id, from: t, to: b.to, count: n, units });
        }
        if let Some(lead) = lead.filter(|&m| self.marshals[m as usize].territory.is_some()) {
            self.award_win(lead, sink);
        }
        if garrison_left > 0 && !over {
            // A garrison battle won: the garrison occupies as after a skirmish (at least its
            // survivors, up to three).
            let max = self.occupy_max(b.from);
            let min = garrison_left.min(3).min(max);
            if min >= max {
                self.finish_occupy(b.from, b.to, max, sink);
            } else {
                self.phase = Phase::Occupy { from: b.from, to: b.to, min };
            }
            return;
        }
        if over {
            if garrison_left > 0 {
                let count = self.occupy_max(b.from);
                let k = units::pick_moving(&self.movable_kinds(b.from), count);
                self.move_kinds(b.from, b.to, &k);
                sink.emit(|| Event::Moved { player: p, from: b.from, to: b.to, count, units: Some(k) });
            }
            self.finish(EndReason::Conquest, sink);
        } else {
            self.phase = if self.hands[p as usize].len() >= self.rules.elimination_trade_hand { Phase::ForcedTrade } else { Phase::Attack };
        }
    }

    fn end_battle_defended<D: Dice + ?Sized, S: EventSink>(&mut self, b: ArmyBattle, dice: &mut D, sink: &mut S) {
        sink.emit(|| Event::ArmyBattle { attacker: b.lead(), defender: b.defending_marshal, attacker_won: false });
        if b.garrison.is_some() {
            // The garrison fought its battle this turn: no new attack or move from there.
            self.fresh[b.from as usize] = true;
        }
        for &(id, _, _) in &b.attackers {
            if self.marshals[id as usize].units == 0 {
                self.lose_in_battle(id, dice, sink);
            }
        }
        if let Some(d) = b.defending_marshal {
            if self.marshals[d as usize].territory.is_some() {
                self.award_win(d, sink);
            }
        }
        self.phase = Phase::Attack;
    }

    fn attacker_loses<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let b = self.battle.take().expect("in battle");
        if let Some(party) = &b.landing {
            self.landing_lost(party, b.to, dice, sink);
        }
        self.end_battle_defended(b, dice, sink);
    }

    /// `RetreatBattle`: the attacking armies stay where they attacked from, after a free round
    /// of hits and pursuit by the defending armies.
    fn attacker_retreats<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        if self.units_on() {
            return self.attacker_retreats_typed(dice, sink);
        }
        let p = self.current;
        let (_, d) = self.battle_strength();
        let b = self.battle.clone().expect("in battle");
        let defender_armies = self.army_units_at(b.to) + b.defenders.iter().map(|x| x.2).sum::<u32>();
        let (free, pursuit) = self.retreat_hits(d, defender_armies, dice);
        let att: Vec<u32> = b.attackers.iter().map(|x| x.2).collect();
        let loss = Self::allocate(&att, free + pursuit);
        let mut pursuit_left = pursuit.min(loss.iter().sum());
        for (i, &(id, t, _)) in b.attackers.iter().enumerate() {
            let l = loss[i];
            if l == 0 {
                continue;
            }
            self.armies[t as usize] -= l;
            self.marshals[id as usize].units -= l;
            let pu = pursuit_left.min(l);
            pursuit_left -= pu;
            sink.emit(|| Event::Pursuit { player: p, territory: t, count: l, pursuit: pu, by_unit: None });
        }
        sink.emit(|| Event::Retreat { player: p, territory: b.to, attacker: true, to: None });
        self.battle = None;
        self.end_battle_defended(b, dice, sink);
    }

    /// Unit types: the attackers retreat after a free round of the whole defending side's
    /// fire (defence values) and pursuit by its cavalry.
    fn attacker_retreats_typed<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let (_, winner) = self.battle_kinds();
        let b = self.battle.clone().expect("in battle");
        let fleeing = Self::attacker_side(&b);
        let (free, pursuit) = units::retreat_hits(&winner, false, &fleeing, &self.rules.units, dice);
        let parts = self.attacker_contribs();
        let loss = units::allocate(&parts, free + pursuit);
        let mut pursuit_left = pursuit.min(loss.iter().map(units::total).sum());
        let off = b.garrison.is_some() as usize;
        if b.garrison.is_some() {
            let l = loss[0];
            let count = units::total(&l);
            if count > 0 {
                self.remove_kinds(b.from, &l);
                let pu = pursuit_left.min(count);
                pursuit_left -= pu;
                sink.emit(|| Event::Pursuit { player: p, territory: b.from, count, pursuit: pu, by_unit: Some(l) });
            }
        }
        for (i, &(id, t, _)) in b.attackers.iter().enumerate() {
            let l = loss[off + i];
            let count = units::total(&l);
            if count == 0 {
                continue;
            }
            self.remove_kinds(t, &l);
            self.army_remove(id, &l);
            let pu = pursuit_left.min(count);
            pursuit_left -= pu;
            sink.emit(|| Event::Pursuit { player: p, territory: t, count, pursuit: pu, by_unit: Some(l) });
        }
        sink.emit(|| Event::Retreat { player: p, territory: b.to, attacker: true, to: None });
        self.battle = None;
        self.end_battle_defended(b, dice, sink);
    }

    /// Victory cities: the major power with the most VP among those holding at least
    /// the sudden-death VP (ties by territories, armies, seat), if any.
    fn sudden_death(&self) -> Option<PlayerId> {
        let need = self.rules.scenario_rules.sudden_death_vp()?;
        if self.scenario.is_none() {
            return None;
        }
        let stats = self.stats();
        (0..self.num_players)
            .filter(|&q| self.alive[q as usize] && !self.is_minor(q) && self.vp(q) >= need)
            .min_by_key(|&q| {
                (std::cmp::Reverse(self.vp(q)), std::cmp::Reverse(stats.territories[q as usize]), std::cmp::Reverse(stats.armies[q as usize]), q)
            })
    }

    fn finish_victory<S: EventSink>(&mut self, w: PlayerId, sink: &mut S) {
        self.finish(EndReason::Victory, sink);
        let r = self.result.as_mut().unwrap();
        // `finish` orders by VP first, so the winner leads unless a tie broke differently.
        r.placements.retain(|&q| q != w);
        r.placements.insert(0, w);
        r.winner = Some(w);
    }

    fn finish<S: EventSink>(&mut self, reason: EndReason, sink: &mut S) {
        let stats = self.stats();
        // Minor powers are left out of the placements. With victory cities, VP come first.
        let mut alive: Vec<PlayerId> =
            (0..self.num_players).filter(|&q| self.alive[q as usize] && !self.is_minor(q)).collect();
        alive.sort_by_key(|&q| {
            (
                std::cmp::Reverse(self.vp(q)),
                std::cmp::Reverse(stats.territories[q as usize]),
                std::cmp::Reverse(stats.armies[q as usize]),
                q,
            )
        });
        let winner = if reason == EndReason::Conquest { Some(alive[0]) } else { None };
        let mut placements = alive;
        placements.extend(self.elimination_order.iter().rev().filter(|&&q| !self.is_minor(q)));
        self.result = Some(GameResult { reason, winner, placements, turns: self.turn, rounds: self.round });
        self.phase = Phase::GameOver;
        sink.emit(|| Event::GameOver { reason });
    }
}
