//! Game state and rules: the forward model.
//!
//! `GameState` holds no RNG. All randomness comes through the `Dice` argument to `apply`, so
//! an agent that gets a `&GameState` cannot see future dice or the deck order. A search can
//! clone the state and simulate with its own dice.

use crate::action::{Action, EndReason, Event, EventSink, PlaceSource, PlayerId};
use crate::battle::Dice;
use crate::cards::{self, Card, CardBonus};
use crate::map::{Map, SeaId, TerritoryId};
use crate::naval::{Ship, ShipId, ShipKind};
use crate::rng::{streams, Rng};
use crate::rules::{AttritionTiming, FortifyMode, RulesConfig, SetupMode};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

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

        let mut order: Vec<TerritoryId> = map.territory_ids().collect();
        rng.shuffle(&mut order);
        let mut owner = vec![0; n];
        let mut territory_count = vec![0u32; np];
        for (i, &t) in order.iter().enumerate() {
            let p = (i % np) as PlayerId;
            owner[t as usize] = p;
            territory_count[p as usize] += 1;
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
        };

        match s.rules.setup {
            SetupMode::DealAndRandomPlace => {
                for p in 0..np {
                    let owned: Vec<TerritoryId> = s.owned_by(p as PlayerId).collect();
                    for _ in 0..s.setup_pool[p] {
                        let t = owned[rng.below(owned.len() as u32) as usize];
                        s.armies[t as usize] += 1;
                    }
                    s.setup_pool[p] = 0;
                }
                s.round = 1;
                s.start_turn(0, &mut ());
            }
            SetupMode::DealAndPlace => {
                if s.setup_pool.iter().all(|&x| x == 0) {
                    s.round = 1;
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
                }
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
                let max = self.armies[from as usize] - 1;
                let mid = (min + max) / 2;
                out.push(Action::Occupy { count: max });
                if mid != max && mid != min {
                    out.push(Action::Occupy { count: mid });
                }
                if min != max {
                    out.push(Action::Occupy { count: min });
                }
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
                let a = self.armies[from as usize];
                if a < 2 {
                    return err("need at least 2 armies to attack");
                }
                if let Action::Attack { dice, .. } = action {
                    if *dice == 0 || *dice as u32 > (a - 1).min(3) {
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
            (Phase::Occupy { from, min, .. }, Action::Occupy { count }) => {
                if count < min || count > self.armies[from as usize] - 1 {
                    err("bad occupy count")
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
                self.armies[territory as usize] += count;
                self.pool -= count;
                sink.emit(|| Event::Placed { player: p, territory, count, source: PlaceSource::Pool });
                if self.pool == 0 {
                    self.phase = Phase::Attack;
                }
            }
            (_, Action::Attack { from, to, dice: n }) => {
                let def = self.armies[to as usize].min(2) as u8;
                let (al, dl) = dice.roll(n, def);
                self.armies[from as usize] -= al as u32;
                self.armies[to as usize] -= dl as u32;
                sink.emit(|| Event::Battle {
                    from,
                    to,
                    attacker_losses: al as u32,
                    defender_losses: dl as u32,
                    rolls: 1,
                });
                if self.armies[to as usize] == 0 {
                    let min = (n as u32).min(self.armies[from as usize] - 1);
                    self.conquer(from, to, min, sink);
                }
            }
            (_, Action::Blitz { from, to }) => {
                let (al, dl, rolls) = dice.blitz(self.armies[from as usize] - 1, self.armies[to as usize]);
                self.armies[from as usize] -= al;
                self.armies[to as usize] -= dl;
                sink.emit(|| Event::Battle { from, to, attacker_losses: al, defender_losses: dl, rolls });
                if self.armies[to as usize] == 0 {
                    let min = 3.min(self.armies[from as usize] - 1);
                    self.conquer(from, to, min, sink);
                }
            }
            (_, Action::EndAttack) => self.phase = Phase::Fortify,
            (Phase::Occupy { from, to, .. }, Action::Occupy { count }) => {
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
                self.armies[t as usize] += count;
                sink.emit(|| Event::Placed {
                    player: p as PlayerId,
                    territory: t,
                    count,
                    source: PlaceSource::CardBonus,
                });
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
        if self.territory_count[prev as usize] == 0 {
            self.alive[prev as usize] = false;
            self.elimination_order.push(prev);
            let taken = std::mem::take(&mut self.hands[prev as usize]);
            let n = taken.len() as u32;
            self.hands[p as usize].extend(taken);
            sink.emit(|| Event::Eliminated { player: prev, by: p, cards_taken: n });
            self.sink_ships(|sh| sh.owner == prev, sink);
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
            let count = self.armies[from as usize] - 1;
            self.armies[from as usize] -= count;
            self.armies[to as usize] += count;
            sink.emit(|| Event::Moved { player: p, from, to, count });
            self.finish(EndReason::Conquest, sink);
            return;
        }
        let max = self.armies[from as usize] - 1;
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
        if f.winter_every > 0 && self.round > 0 && self.round % f.winter_every == 0 {
            ((limit as f64 * f.winter_factor).floor() as u32).max(1)
        } else {
            limit
        }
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
