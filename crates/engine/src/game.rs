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
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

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
}

impl GameState {
    /// Deal a new game. `seed` drives only the setup (the deal, and random placement if that
    /// rule is on). Dice during play come from the `Dice` passed to `apply`.
    pub fn new(map: Arc<Map>, rules: Arc<RulesConfig>, num_players: u8, seed: u64) -> GameState {
        assert!((2..=8).contains(&num_players), "2..=8 players supported");
        let n = map.num_territories();
        assert!(n >= num_players as usize, "map has fewer territories than players");
        let mut rng = Rng::stream(seed, streams::SETUP);
        let np = num_players as usize;

        let mut owner = vec![0; n];
        let mut territory_count = vec![0u32; np];
        // Dealing whole regions needs a region for every player; otherwise deal at random.
        if rules.setup == SetupMode::DealRegions && map.num_regions() >= np {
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
        let setup_pool: Vec<u32> = territory_count.iter().map(|&c| start.saturating_sub(c)).collect();
        let deck = cards::build_deck(&map, rules.wild_cards);

        let mut s = GameState {
            map,
            rules,
            num_players,
            owner,
            armies: vec![1; n],
            territory_count,
            alive: vec![true; np],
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
        };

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
        let bonus: u32 = (0..self.map.num_regions() as u16)
            .filter(|&r| self.owns_region(p, r))
            .map(|r| self.map.region_bonus(r))
            .sum();
        base + bonus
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
    pub fn can_build_in(&self, z: SeaId, p: PlayerId) -> bool {
        self.map.sea_coasts(z).iter().any(|&t| self.owner[t as usize] == p) && !self.enemy_fleets_in(z, p)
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
                    self.push_builds(out);
                    self.push_level_ups(out);
                }
            }
            Phase::Attack if self.marshals_on() => {
                for from in self.owned_by(p) {
                    let a = self.attack_units(from);
                    if a == 0 {
                        continue;
                    }
                    for &to in self.map.neighbours(from) {
                        if self.owner[to as usize] != p {
                            out.push(Action::Attack { from, to, dice: a.min(3) as u8 });
                            out.push(Action::Blitz { from, to });
                        }
                    }
                }
                self.push_marches(out);
                self.push_naval(out);
                self.push_level_ups(out);
                out.push(Action::EndAttack);
            }
            Phase::Attack => {
                for from in self.owned_by(p) {
                    let a = self.armies[from as usize];
                    if a < 2 {
                        continue;
                    }
                    for &to in self.map.neighbours(from) {
                        if self.owner[to as usize] != p {
                            out.push(Action::Attack { from, to, dice: (a - 1).min(3) as u8 });
                            out.push(Action::Blitz { from, to });
                        }
                    }
                }
                self.push_naval(out);
                out.push(Action::EndAttack);
            }
            Phase::Occupy { from, min, .. } => {
                let max = self.occupy_max(from);
                let min = min.min(max);
                let mid = (min + max) / 2;
                out.push(Action::Occupy { count: max });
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
            out.push(Action::Place { territory: t, count: self.pool });
            if self.pool > 1 {
                out.push(Action::Place { territory: t, count: 1 });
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
                if self.owner[to as usize] == self.current || self.march_attackers(m.id) > 0 {
                    out.push(Action::MarchArmy { marshal: m.id, to });
                }
            }
        }
    }

    fn push_builds(&self, out: &mut Vec<Action>) {
        let p = self.current;
        for z in 0..self.map.num_seas() as SeaId {
            if self.can_build_in(z, p) {
                for kind in [ShipKind::Fleet, ShipKind::Transport] {
                    if self.pool >= self.ship_cost(kind) {
                        out.push(Action::Build { zone: z, ship_kind: kind });
                    }
                }
            }
        }
    }

    /// Load (1 or as many as fit), move one zone, and unload, for the current player's ships.
    fn push_naval(&self, out: &mut Vec<Action>) {
        let p = self.current;
        let cap = self.rules.naval.transport_capacity;
        for sh in self.ships.iter().filter(|s| s.owner == p) {
            if sh.kind == ShipKind::Transport {
                if !sh.moved && sh.cargo < cap {
                    for &t in self.map.sea_coasts(sh.zone) {
                        let a = self.armies[t as usize];
                        if self.owner[t as usize] == p && a >= 2 {
                            let k = (cap - sh.cargo).min(a - 1);
                            out.push(Action::Load { ship: sh.id, from: t, count: k });
                            if k > 1 {
                                out.push(Action::Load { ship: sh.id, from: t, count: 1 });
                            }
                        }
                    }
                }
                if sh.cargo > 0 && sh.loaded_turn != self.turn {
                    for &t in self.map.sea_coasts(sh.zone) {
                        out.push(Action::Unload { ship: sh.id, to: t });
                    }
                }
            }
            if sh.moves_left > 0 {
                for &z in self.map.sea_neighbours(sh.zone) {
                    if sh.kind == ShipKind::Fleet || !self.enemy_fleets_in(z, p) {
                        out.push(Action::MoveShip { ship: sh.id, to: z });
                    }
                }
            }
        }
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
        match (self.phase, *action) {
            (Phase::GameOver, _) => err("game is over"),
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
                } else if count == 0 || count > self.pool {
                    err("bad count")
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
            (Phase::Reinforce | Phase::PlaceAfterTrade, Action::Build { zone, ship_kind: kind }) => {
                if self.phase == Phase::Reinforce
                    && self.hands[p as usize].len() >= self.rules.forced_trade_hand
                {
                    err("must trade cards first")
                } else if zone as usize >= self.map.num_seas() {
                    err("no such sea")
                } else if !self.can_build_in(zone, p) {
                    err("build next to your own coast, away from enemy fleets")
                } else if self.pool < self.ship_cost(kind) {
                    err("not enough reinforcements")
                } else {
                    Ok(())
                }
            }
            (Phase::Attack, Action::Load { ship, from, count }) => {
                let Some(sh) = self.ship(ship).filter(|s| s.owner == p) else { return err("not your ship") };
                if sh.kind != ShipKind::Transport {
                    err("only transports carry armies")
                } else if sh.moved {
                    err("transport has already moved")
                } else if !own(from) || !self.map.is_coast(from, sh.zone) {
                    err("load from your own territory on the transport's coast")
                } else if count == 0 || sh.cargo + count > self.rules.naval.transport_capacity {
                    err("bad load count")
                } else if count >= self.armies[from as usize] {
                    err("must leave one army behind")
                } else {
                    Ok(())
                }
            }
            (Phase::Attack, Action::MoveShip { ship, to }) => {
                let Some(sh) = self.ship(ship).filter(|s| s.owner == p) else { return err("not your ship") };
                if sh.moves_left == 0 {
                    err("ship has no moves left")
                } else if to as usize >= self.map.num_seas() || !self.map.sea_neighbours(sh.zone).contains(&to) {
                    err("not an adjacent sea")
                } else if sh.kind == ShipKind::Transport && self.enemy_fleets_in(to, p) {
                    err("transports can't enter a sea with enemy fleets")
                } else {
                    Ok(())
                }
            }
            (Phase::Attack, Action::Unload { ship, to }) => {
                let Some(sh) = self.ship(ship).filter(|s| s.owner == p) else { return err("not your ship") };
                if sh.cargo == 0 {
                    err("nothing to unload")
                } else if sh.loaded_turn == self.turn {
                    err("can't unload in the turn of loading")
                } else if !valid_t(to) || !self.map.is_coast(to, sh.zone) {
                    err("not a coast of the transport's sea")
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
        let p = self.current;
        match (self.phase, action) {
            (Phase::SetupPlace, Action::Place { territory, count }) => {
                self.armies[territory as usize] += count;
                self.setup_pool[p as usize] -= count;
                sink.emit(|| Event::Placed { player: p, territory, count, source: PlaceSource::Pool });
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
            }
            (_, Action::Place { territory, count }) => {
                if self.marshals_on() {
                    self.muster(territory, count, PlaceSource::Pool, true, sink);
                } else {
                    self.armies[territory as usize] += count;
                    sink.emit(|| Event::Placed { player: p, territory, count, source: PlaceSource::Pool });
                }
                self.pool -= count;
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
            }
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
                sink.emit(|| Event::Battle { from, to, attacker_losses: al, defender_losses: dl, rolls });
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
            (_, Action::Fortify { from, to, count }) => {
                self.armies[from as usize] -= count;
                self.armies[to as usize] += count;
                sink.emit(|| Event::Moved { player: p, from, to, count });
                self.end_turn(dice, sink);
            }
            (_, Action::EndTurn) => self.end_turn(dice, sink),
            (_, Action::Build { zone, ship_kind: kind }) => {
                self.pool -= self.ship_cost(kind);
                let id = self.next_ship_id;
                self.next_ship_id += 1;
                self.ships.push(Ship { id, owner: p, kind, zone, cargo: 0, moves_left: 0, moved: false, loaded_turn: 0 });
                sink.emit(|| Event::ShipBuilt { player: p, ship: id, ship_kind: kind, zone });
                if kind == ShipKind::Fleet {
                    // No enemy fleets can be here, but unescorted enemy transports are sunk.
                    self.naval_combat(zone, dice, sink);
                }
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
            }
            (_, Action::Load { ship, from, count }) => {
                self.armies[from as usize] -= count;
                self.fix_units(from);
                let turn = self.turn;
                let sh = self.ship_mut(ship);
                sh.cargo += count;
                sh.loaded_turn = turn;
                sink.emit(|| Event::Loaded { player: p, ship, from, count });
            }
            (_, Action::MoveShip { ship, to }) => {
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
                self.marshals[marshal as usize].moves_left = 0;
                self.battle.as_mut().unwrap().attackers.push((marshal, t, count));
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
        Ok(())
    }

    fn trade<S: EventSink>(&mut self, idx: [u8; 3], sink: &mut S) {
        let p = self.current as usize;
        let mut sorted = idx;
        sorted.sort_unstable();
        let traded: Vec<Card> = sorted.iter().rev().map(|&i| self.hands[p].remove(i as usize)).collect();
        let armies = match self.rules.card_bonus {
            CardBonus::Escalating => cards::escalating_value(self.trades),
            CardBonus::Fixed => cards::set_value_fixed([traded[0], traded[1], traded[2]]).unwrap(),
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
                    self.muster(t, count, PlaceSource::CardBonus, false, sink);
                } else {
                    self.armies[t as usize] += count;
                    sink.emit(|| Event::Placed {
                        player: p as PlayerId,
                        territory: t,
                        count,
                        source: PlaceSource::CardBonus,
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
        self.ships.retain(|sh| {
            if which(sh) {
                sink.emit(|| Event::ShipSunk { ship: sh.id, owner: sh.owner, zone: sh.zone, cargo: sh.cargo });
                false
            } else {
                true
            }
        });
    }

    fn unload<D: Dice + ?Sized, S: EventSink>(&mut self, ship: ShipId, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let sh = self.ship_mut(ship);
        let count = std::mem::take(&mut sh.cargo);
        sh.moves_left = 0;
        sh.moved = true;
        let prev = self.owner[to as usize];
        if prev == p {
            self.armies[to as usize] += count;
            sink.emit(|| Event::Unloaded { player: p, ship, to, count });
            return;
        }
        // Amphibious assault: every landed army fights, there is no retreat to the ship, and
        // the survivors of a successful landing all move in.
        let (al, dl, rolls) = dice.blitz(count, self.armies[to as usize]);
        self.armies[to as usize] -= dl;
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
        // Marshals of the previous owner caught on the territory are lost.
        let caught: Vec<MarshalId> =
            self.marshals.iter().filter(|m| m.owner == prev && m.territory == Some(to)).map(|m| m.id).collect();
        for m in caught {
            self.lose_marshal(m, sink);
        }
        if self.territory_count[prev as usize] == 0 {
            self.alive[prev as usize] = false;
            self.elimination_order.push(prev);
            let taken = std::mem::take(&mut self.hands[prev as usize]);
            let n = taken.len() as u32;
            self.hands[p as usize].extend(taken);
            sink.emit(|| Event::Eliminated { player: prev, by: p, cards_taken: n });
            self.sink_ships(|sh| sh.owner == prev, sink);
            for m in self.marshals.iter_mut().filter(|m| m.owner == prev) {
                m.territory = None;
                m.units = 0;
                m.away = u8::MAX;
            }
            return self.alive.iter().filter(|&&a| a).count() == 1;
        }
        false
    }

    fn conquer<S: EventSink>(&mut self, from: TerritoryId, to: TerritoryId, min: u32, sink: &mut S) {
        let p = self.current;
        let prev = self.owner[to as usize];
        sink.emit(|| Event::Conquered { player: p, from, to, previous_owner: prev });
        if self.take_territory(to, sink) {
            // Move in so every territory still has an army, then end the game.
            let count = self.occupy_max(from);
            self.armies[from as usize] -= count;
            self.armies[to as usize] += count;
            sink.emit(|| Event::Moved { player: p, from, to, count });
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
        let p = self.current;
        self.armies[from as usize] -= count;
        self.armies[to as usize] += count;
        if self.marshals_on() {
            // These garrison units made their one step this turn.
            self.fresh[to as usize] = true;
        }
        sink.emit(|| Event::Moved { player: p, from, to, count });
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
        self.pool = self.reinforcement(p);
        self.phase = Phase::Reinforce;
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
        sink.emit(|| Event::TurnStarted { player: p, turn, round, reinforcements: pool });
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
        // Marshals' forage trains (marshal ruleset).
        limit + self.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| self.train(m)).sum::<u32>()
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
            if loss > 0 {
                self.armies[t] -= loss;
                self.fix_units(t as TerritoryId);
                sink.emit(|| Event::Attrition { player: p, territory: t as TerritoryId, count: loss });
            }
        }
    }

    fn end_turn<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let timing = self.rules.forage.enabled.then_some(self.rules.forage.attrition_timing);
        if timing == Some(AttritionTiming::EndOfTurn) {
            self.apply_attrition(p, sink);
        }
        if self.conquered_this_turn {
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

    /// Does an army with at least one unit stand on `t` (and so hold it without a garrison)?
    fn has_army_at(&self, t: TerritoryId) -> bool {
        self.marshals.iter().any(|m| m.territory == Some(t) && m.units > 0)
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
        self.rules.marshals.garrison_cap.saturating_sub(self.garrison(t))
    }

    pub fn muster_room(&self, t: TerritoryId) -> u32 {
        if !self.marshals_on() {
            return u32::MAX;
        }
        let cap = self.rules.marshals.army_cap;
        self.garrison_room(t)
            + self.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| cap.saturating_sub(m.units)).sum::<u32>()
    }

    /// Garrison units that may fortify from `from` to `to` (marshal ruleset).
    pub fn fortify_max(&self, from: TerritoryId, to: TerritoryId) -> u32 {
        if !self.marshals_on() {
            return self.armies[from as usize].saturating_sub(1);
        }
        self.attack_units(from).min(self.garrison_room(to))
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
        let detach = (self.armies[from as usize] == m.units) as u32;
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
    }

    /// Add `count` new units for the current player on `t`: garrison first (up to its cap),
    /// then armies there (up to theirs). With `spill`, what doesn't fit goes to the nearest own
    /// territories with room (breadth first over the map), and what fits nowhere is lost.
    fn muster<S: EventSink>(&mut self, t: TerritoryId, count: u32, source: PlaceSource, spill: bool, sink: &mut S) {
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
        let cap = self.rules.marshals.army_cap;
        for u in order {
            if left == 0 {
                break;
            }
            if self.owner[u as usize] != p {
                continue;
            }
            let put = left.min(self.muster_room(u));
            if put == 0 {
                continue;
            }
            let mut to_armies = put - put.min(self.garrison_room(u));
            for m in self.marshals.iter_mut().filter(|m| m.territory == Some(u)) {
                let add = to_armies.min(cap.saturating_sub(m.units));
                m.units += add;
                to_armies -= add;
            }
            self.armies[u as usize] += put;
            left -= put;
            sink.emit(|| Event::Placed { player: p, territory: u, count: put, source });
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
                    moves_left: 0,
                    movement: 1,
                    supply: 0,
                    pending: 0,
                    wins: 0,
                    away: 0,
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
            if m.away == u8::MAX {
                continue;
            }
            m.away = m.away.saturating_sub(1);
            if m.away == 0 {
                if let Some(t) = home {
                    m.territory = Some(t);
                    m.units = 0;
                    m.moves_left = m.movement;
                    let id = m.id;
                    sink.emit(|| Event::MarshalPlaced { player: p, marshal: id, territory: t, units: 0 });
                }
            }
        }
    }

    fn lose_marshal<S: EventSink>(&mut self, id: MarshalId, sink: &mut S) {
        self.lose_marshal_as(id, None, sink);
    }

    fn lose_marshal_as<S: EventSink>(&mut self, id: MarshalId, fate: Option<Fate>, sink: &mut S) {
        let base = self.rules.marshals.return_turns.max(1);
        let away = if fate == Some(Fate::Killed) { base.saturating_mul(2) } else { base };
        let m = &mut self.marshals[id as usize];
        let Some(t) = m.territory.take() else { return };
        m.units = 0;
        m.pending = 0;
        m.moves_left = 0;
        m.away = away;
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
        if (m.pending as u32) < room as u32 {
            m.pending += 1;
        }
        let (player, marshal) = (m.owner, m.id);
        sink.emit(|| Event::MarshalVictory { player, marshal });
    }

    /// `MarchArmy`: a move into an own territory, or an attack to the end into an enemy one.
    fn march<D: Dice + ?Sized, S: EventSink>(&mut self, id: MarshalId, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let from = self.marshals[id as usize].territory.expect("checked");
        let movers = self.march_attackers(id);
        if self.owner[to as usize] == p {
            self.armies[from as usize] -= movers;
            self.armies[to as usize] += movers;
            let m = &mut self.marshals[id as usize];
            m.units = movers;
            m.territory = Some(to);
            m.moves_left -= 1;
            sink.emit(|| Event::ArmyMoved { player: p, marshal: id, from, to, count: movers });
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
        sink.emit(|| Event::Battle { from, to, attacker_losses: al, defender_losses: dl, rolls });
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
        sink.emit(|| Event::ArmyMoved { player: p, marshal: id, from, to, count: survivors });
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
        let a = b.attackers.iter().map(|x| x.2).sum();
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
    fn spare_units(&self, id: MarshalId) -> u32 {
        let m = &self.marshals[id as usize];
        let Some(t) = m.territory else { return 0 };
        let committed: u32 = self
            .battle
            .iter()
            .flat_map(|b| b.attackers.iter().chain(b.defenders.iter()))
            .filter(|x| x.1 == t)
            .map(|x| x.2)
            .sum();
        m.units.min(self.armies[t as usize].saturating_sub(1).saturating_sub(committed))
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
        let a: u32 = b.attackers.iter().map(|x| x.2).sum();
        let mut d = self.armies[b.to as usize];
        let mut out = Vec::new();
        let mut used: std::collections::HashMap<TerritoryId, u32> = std::collections::HashMap::new();
        for (id, t, units) in cands {
            if 1.0 - battle_odds().p_win(a, d) >= self.rules.battles.defender_join_p {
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
            out.push((id, t, c));
        }
        out
    }

    /// Sides of the battle army `id` would fight attacking `to` if every attacker army within
    /// reach joined, and the defender's standing rule then added its armies: (attackers,
    /// defenders). For agents' estimates.
    pub fn preview_battle(&self, id: MarshalId, to: TerritoryId) -> (u32, u32) {
        let mut s = self.clone();
        let Some(from) = s.marshals[id as usize].territory else { return (0, self.armies[to as usize]) };
        let lead = s.march_attackers(id);
        s.marshals[id as usize].moves_left = 0;
        s.battle = Some(ArmyBattle { from, to, defender: s.owner[to as usize], attackers: vec![(id, from, lead)], defenders: Vec::new(), defending_marshal: None, rounds: 0 });
        while let Some(&m) = s.join_candidates().first() {
            let t = s.marshals[m as usize].territory.unwrap();
            let c = s.spare_units(m);
            s.marshals[m as usize].moves_left = 0;
            s.battle.as_mut().unwrap().attackers.push((m, t, c));
        }
        let d = s.defender_joiners().iter().map(|x| x.2).sum::<u32>() + s.armies[to as usize];
        (s.battle.as_ref().unwrap().attackers.iter().map(|x| x.2).sum(), d)
    }

    /// Declare an army battle: army `id` attacks `to`. If the attacker has armies that can join,
    /// it chooses them in the `join` phase; otherwise the battle starts at once.
    fn start_battle<D: Dice + ?Sized, S: EventSink>(&mut self, id: MarshalId, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let from = self.marshals[id as usize].territory.expect("checked");
        let defender = self.owner[to as usize];
        let lead = self.march_attackers(id);
        self.marshals[id as usize].moves_left = 0;
        self.battle = Some(ArmyBattle { from, to, defender, attackers: vec![(id, from, lead)], defenders: Vec::new(), defending_marshal: None, rounds: 0 });
        if self.join_candidates().is_empty() {
            self.begin_fighting(dice, sink);
        } else {
            self.phase = Phase::Join;
        }
    }

    /// The defender's armies join by its standing rule, then the first round is fought.
    fn begin_fighting<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let joiners = self.defender_joiners();
        let b = self.battle.as_mut().expect("in battle");
        let (to, owner) = (b.to, b.defender);
        b.defenders = joiners.clone();
        for &(marshal, from, count) in &joiners {
            sink.emit(|| Event::ArmyJoined { player: owner, marshal, from, to, count });
        }
        let dm = self.defending_marshal(to).or_else(|| joiners.iter().max_by_key(|x| (x.2, std::cmp::Reverse(x.0))).map(|x| x.0));
        self.battle.as_mut().unwrap().defending_marshal = dm;
        self.phase = Phase::Battle;
        self.fight_round(dice, sink);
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
                sink.emit(|| Event::ArmyLosses { player: p, marshal, territory, count: l });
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
            sink.emit(|| Event::ArmyLosses { player: owner, marshal, territory, count: l });
        }
        self.armies[to as usize] -= home;
        self.fix_units(to);
    }

    /// One round of the current battle (up to `rolls_per_round` rolls), then the outcome: a
    /// side is gone, or the defenders may retreat, or the attacker decides next.
    fn fight_round<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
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
        sink.emit(|| Event::Battle { from, to, attacker_losses: lead_loss, defender_losses: home_loss, rolls });
        self.after_round(dice, sink);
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
            sink.emit(|| Event::Pursuit { player, territory, count, pursuit: pursuit_part.min(count) });
        }
        for (i, x) in b.defenders.iter().enumerate() {
            let l = loss[i + 1];
            if l > 0 {
                self.armies[x.1 as usize] -= l;
                self.marshals[x.0 as usize].units -= l;
                let (player, territory) = (b.defender, x.1);
                sink.emit(|| Event::Pursuit { player, territory, count: l, pursuit: 0 });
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
                    sink.emit(|| Event::ArmyMoved { player, marshal: id, from: b.to, to: r, count: units });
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

    fn attacker_wins<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let b = self.battle.take().expect("in battle");
        let lead = b.attackers[0].0;
        sink.emit(|| Event::ArmyBattle { attacker: Some(lead), defender: b.defending_marshal, attacker_won: true });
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
        // Only the lead army advances (the largest surviving attacker if the lead fell).
        // Joined armies stay where they fought from; under forage limits they follow only as
        // far as the conquered territory can feed them (their trains included).
        let advancing = if b.attackers[0].2 > 0 {
            Some(0)
        } else {
            (1..b.attackers.len()).filter(|&i| b.attackers[i].2 > 0).max_by_key(|&i| (b.attackers[i].2, std::cmp::Reverse(i)))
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
            self.armies[t as usize] -= n;
            self.armies[b.to as usize] += n;
            let m = &mut self.marshals[id as usize];
            m.units = n;
            m.territory = Some(b.to);
            m.moves_left = 0;
            sink.emit(|| Event::ArmyMoved { player: p, marshal: id, from: t, to: b.to, count: n });
        }
        self.award_win(lead, sink);
        if over {
            self.finish(EndReason::Conquest, sink);
        } else {
            self.phase = if self.hands[p as usize].len() >= self.rules.elimination_trade_hand { Phase::ForcedTrade } else { Phase::Attack };
        }
    }

    fn end_battle_defended<D: Dice + ?Sized, S: EventSink>(&mut self, b: ArmyBattle, dice: &mut D, sink: &mut S) {
        sink.emit(|| Event::ArmyBattle { attacker: Some(b.attackers[0].0), defender: b.defending_marshal, attacker_won: false });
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
        self.end_battle_defended(b, dice, sink);
    }

    /// `RetreatBattle`: the attacking armies stay where they attacked from, after a free round
    /// of hits and pursuit by the defending armies.
    fn attacker_retreats<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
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
            sink.emit(|| Event::Pursuit { player: p, territory: t, count: l, pursuit: pu });
        }
        sink.emit(|| Event::Retreat { player: p, territory: b.to, attacker: true, to: None });
        self.battle = None;
        self.end_battle_defended(b, dice, sink);
    }

    fn finish<S: EventSink>(&mut self, reason: EndReason, sink: &mut S) {
        let stats = self.stats();
        let mut alive: Vec<PlayerId> = (0..self.num_players).filter(|&q| self.alive[q as usize]).collect();
        alive.sort_by_key(|&q| {
            (std::cmp::Reverse(stats.territories[q as usize]), std::cmp::Reverse(stats.armies[q as usize]), q)
        });
        let winner = if reason == EndReason::Conquest { Some(alive[0]) } else { None };
        let mut placements = alive;
        placements.extend(self.elimination_order.iter().rev());
        self.result = Some(GameResult { reason, winner, placements, turns: self.turn, rounds: self.round });
        self.phase = Phase::GameOver;
        sink.emit(|| Event::GameOver { reason });
    }
}
