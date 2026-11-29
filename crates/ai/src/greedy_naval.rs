//! Naval heuristics for `greedy`: whether to build ships or armies, and how to use ships.
//!
//! Everything is priced in greedy's own currency, the score of a territory (1 plus region,
//! card and elimination terms; an army lost costs `loss_cost`), so ships compete directly with
//! armies:
//!
//! - **Plan value.** For transports in a sea with `cargo` armies, the best enemy coastal target
//!   that has no land neighbour of ours: `discount^L * survival * (P(win) * value - losses)`.
//!   `L` is the number of turns until the landing (a freshly built transport loads now and
//!   lands next turn up to `ship_moves` seas away), the defenders grow by `defender_growth`
//!   per turn waited, and `survival` is the chance that enemy fleets within one turn's reach
//!   don't sink the transports, given our fleets there (exact fleet odds).
//! - **Build or place.** A build scores the best placement of the *remaining* pool plus the
//!   marginal plan value of the extra ship; a placement scores as before with the full pool.
//!   So a ship is bought only when the invasion it adds is worth more than what its cost would
//!   add on land. A placement on a coast where our transports wait for cargo also gains the
//!   plan value the extra armies add (mustering for the invasion).
//! - **Ships in the attack phase,** scored alongside blitzes: unload onto an enemy coast is a
//!   blitz with the cargo; load and move score the plan value they add over stopping now; a
//!   fleet attacks when the fleet odds and the ships at stake favour it, and escorts loaded
//!   transports that enemy fleets could reach.
//!
//! Nothing is remembered between decisions. A transport's target is re-derived every time,
//! but since it is the best target *from where the transport is*, progress towards it makes it
//! more attractive (discounting), which damps flip-flopping. Measuring that is a later step.
//!
//! All of this only runs on maps with seas, so land maps play exactly as before.

use crate::greedy::{odds, GreedyAgent, IGNORED_SCORE};
use crate::sea::{chain_clear, SeaMap};
use engine::{Action, GameState, NavalOdds, SeaId, Ship, ShipId, ShipKind, TerritoryId};

/// Does `sh` share its sea with a fleet of its own side?
fn escorted(s: &GameState, sh: &Ship) -> bool {
    s.ships.iter().any(|f| f.owner == sh.owner && f.zone == sh.zone && f.kind == ShipKind::Fleet)
}

/// Margin by which a target-less group's projection must improve before it moves (hysteresis).
const PROJECTION_MARGIN: f64 = 0.15;
/// Discount on unescorted prey one more move away (hunting).
const HUNT_DISCOUNT: f64 = 0.9;
/// Share of the coast pressure a fleet removes that counts for it (the same relief also comes
/// from placing armies on those coasts).
const BLOCK_SCALE: f64 = 0.5;
use std::sync::OnceLock;

const FAR: u8 = u8::MAX;

fn fleet_odds_half() -> &'static NavalOdds {
    static O: OnceLock<NavalOdds> = OnceLock::new();
    O.get_or_init(|| NavalOdds::new(40, 0.5))
}

/// `(P(attacker wins), P(both wiped out))` for `a` attacking fleets against `d`.
fn fleet_battle(s: &GameState, a: u32, d: u32) -> (f64, f64) {
    let hit = s.rules.naval.fleet_hit.clamp(1, 7);
    let p = (7 - hit) as f64 / 6.0;
    if (p - 0.5).abs() < 1e-12 {
        let o = fleet_odds_half();
        let (a, d) = (a.min(40), d.min(40));
        (o.p_win(a, d), o.p_draw(a, d))
    } else {
        let o = NavalOdds::new(a.max(d) as usize, p);
        (o.p_win(a, d), o.p_draw(a, d))
    }
}

/// A transport's committed landing target (the first "operation" object): kept by
/// `GreedyAgent::act` from the turn it loads or sails until it lands, the target stops being
/// a valid target, or `commit_turns` of its owner's turns pass.
#[derive(Clone, Debug)]
pub(crate) struct Commit {
    pub ship: ShipId,
    pub target: TerritoryId,
    /// `GameState::turn` when the commitment was made.
    pub since: u32,
}

struct Target {
    t: TerritoryId,
    value: f64,
    defenders: u32,
    /// We have a land neighbour: reachable without ships. Not worth buying or loading ships
    /// for, but transports already loaded may still land there.
    by_land: bool,
}

/// Per-decision naval picture for the current player.
pub(crate) struct NavalView {
    ns: usize,
    /// All-pairs sea distances in moves (`FAR` if unreachable).
    dist: Vec<u8>,
    targets: Vec<Target>,
    /// Distance from each sea to the nearest coast of each target (`targets` order).
    target_dist: Vec<u8>,
    my_fleets: Vec<u32>,
    /// Enemy fleets able to reach each sea in their next turn (all enemies together).
    threat: Vec<u32>,
    /// Spare armies (all but one) on our best coast of each sea.
    spare: Vec<u32>,
    moves: u8,
    /// Committed target of our loaded transports in each sea (if any is still valid).
    commit: Vec<Option<TerritoryId>>,
    /// Cargo of all transports committed to each target, wherever they are: the operation's
    /// strength, which its ships converge to deliver.
    commit_cargo: Vec<(TerritoryId, u32)>,
    /// Sea picture for every player (`crate::sea`); `None` without sea terms.
    pub(crate) sea: Option<SeaMap>,
    /// Amphibious threat to each of our territories (0 elsewhere, and without sea terms).
    coast_threat: Vec<f64>,
}

impl NavalView {
    pub(crate) fn new(g: &GreedyAgent, s: &GameState) -> Option<NavalView> {
        if !s.map.has_seas() {
            return None;
        }
        let map = &*s.map;
        let me = s.current;
        let ns = map.num_seas();
        let mut dist = vec![FAR; ns * ns];
        let mut queue = Vec::with_capacity(ns);
        for z in 0..ns {
            dist[z * ns + z] = 0;
            queue.clear();
            queue.push(z as SeaId);
            let mut i = 0;
            while i < queue.len() {
                let a = queue[i];
                i += 1;
                let da = dist[z * ns + a as usize];
                for &b in map.sea_neighbours(a) {
                    if dist[z * ns + b as usize] == FAR {
                        dist[z * ns + b as usize] = da + 1;
                        queue.push(b);
                    }
                }
            }
        }
        let targets: Vec<Target> = map
            .territory_ids()
            .filter(|&t| s.owner[t as usize] != me && !map.coast_seas(t).is_empty())
            .map(|t| Target {
                t,
                value: g.target_value(s, t, None),
                defenders: s.armies[t as usize],
                by_land: map.neighbours(t).iter().any(|&n| s.owner[n as usize] == me),
            })
            .collect();
        let mut target_dist = vec![FAR; ns * targets.len()];
        for z in 0..ns {
            for (i, tg) in targets.iter().enumerate() {
                target_dist[z * targets.len() + i] =
                    map.coast_seas(tg.t).iter().map(|&zt| dist[z * ns + zt as usize]).min().unwrap_or(FAR);
            }
        }
        let mut my_fleets = vec![0u32; ns];
        let mut enemy_fleets = vec![0u32; ns];
        for sh in s.ships.iter().filter(|sh| sh.kind == ShipKind::Fleet) {
            if sh.owner == me {
                my_fleets[sh.zone as usize] += 1;
            } else {
                enemy_fleets[sh.zone as usize] += 1;
            }
        }
        let moves = s.rules.naval.ship_moves.max(1);
        let threat: Vec<u32> = (0..ns)
            .map(|z| (0..ns).filter(|&y| dist[y * ns + z] <= moves).map(|y| enemy_fleets[y]).sum())
            .collect();
        let spare: Vec<u32> = (0..ns as SeaId)
            .map(|z| {
                map.sea_coasts(z)
                    .iter()
                    .filter(|&&t| s.owner[t as usize] == me)
                    .map(|&t| s.armies[t as usize].saturating_sub(1))
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let mut commit = vec![None; ns];
        let mut commit_cargo: Vec<(TerritoryId, u32)> = Vec::new();
        for c in &g.commits {
            if let Some(sh) = s.ship(c.ship).filter(|sh| sh.owner == me && sh.cargo > 0) {
                if targets.iter().any(|tg| tg.t == c.target) {
                    if commit[sh.zone as usize].is_none() {
                        commit[sh.zone as usize] = Some(c.target);
                    }
                    match commit_cargo.iter_mut().find(|x| x.0 == c.target) {
                        Some(x) => x.1 += sh.cargo,
                        None => commit_cargo.push((c.target, sh.cargo)),
                    }
                }
            }
        }
        let sea = if g.cfg.sea_terms { SeaMap::new(s) } else { None };
        let mut coast_threat = vec![0.0; map.num_territories()];
        if let Some(sm) = &sea {
            for t in s.owned_by(me) {
                coast_threat[t as usize] = sm.threat_to(s, t, me);
            }
        }
        Some(NavalView { ns, dist, targets, target_dist, my_fleets, threat, spare, moves, commit, commit_cargo, sea, coast_threat })
    }

    /// Amphibious threat to our territory `t` (0 without sea terms).
    pub(crate) fn coast_threat(&self, t: TerritoryId) -> f64 {
        self.coast_threat[t as usize]
    }

    fn turns(&self, d: u8, moves_now: u8, can_unload_now: bool) -> Option<u32> {
        if d == FAR {
            return None;
        }
        let rem = d.saturating_sub(moves_now) as u32;
        Some(if rem == 0 {
            if can_unload_now {
                0
            } else {
                1
            }
        } else {
            rem.div_ceil(self.moves as u32)
        })
    }

    /// Chance transports waiting in `z` aren't sunk next enemy turn, with `extra` more (or
    /// fewer) of our fleets there.
    fn survival(&self, s: &GameState, z: SeaId, extra: i32) -> f64 {
        let e = self.threat[z as usize];
        if e == 0 {
            return 1.0;
        }
        let mine = (self.my_fleets[z as usize] as i32 + extra).max(0) as u32;
        1.0 - fleet_battle(s, e, mine).0
    }
}

impl GreedyAgent {
    /// Best plan value (and its target) for `cargo` armies on transports in `z`, honouring the
    /// commitment of the transports already there.
    #[allow(clippy::too_many_arguments)]
    fn plan_value(
        &self,
        s: &GameState,
        v: &NavalView,
        z: SeaId,
        cargo: u32,
        moves_now: u8,
        can_unload_now: bool,
        extra_fleets: i32,
    ) -> (f64, Option<TerritoryId>) {
        self.plan_value_c(s, v, z, cargo, moves_now, can_unload_now, extra_fleets, v.commit[z as usize], true)
    }

    /// `plan_value` for transports already loaded: any enemy coast counts, including ones we
    /// could also reach by land.
    #[allow(clippy::too_many_arguments)]
    fn plan_value_loaded(
        &self,
        s: &GameState,
        v: &NavalView,
        z: SeaId,
        cargo: u32,
        moves_now: u8,
        can_unload_now: bool,
        extra_fleets: i32,
    ) -> (f64, Option<TerritoryId>) {
        self.plan_value_c(s, v, z, cargo, moves_now, can_unload_now, extra_fleets, v.commit[z as usize], false)
    }

    /// `plan_value` with an explicit commitment: that target scores `commit_bonus` more and
    /// stays eligible down to `attack_threshold - commit_slack` (hysteresis).
    #[allow(clippy::too_many_arguments)]
    fn plan_value_c(
        &self,
        s: &GameState,
        v: &NavalView,
        z: SeaId,
        cargo: u32,
        moves_now: u8,
        can_unload_now: bool,
        extra_fleets: i32,
        commit: Option<TerritoryId>,
        sea_only: bool,
    ) -> (f64, Option<TerritoryId>) {
        if cargo == 0 {
            return (0.0, None);
        }
        let nt = v.targets.len();
        let mut best = (0.0, None);
        for (i, tg) in v.targets.iter().enumerate() {
            let Some(l) = v.turns(v.target_dist[z as usize * nt + i], moves_now, can_unload_now) else { continue };
            let def = tg.defenders + (self.cfg.defender_growth * l as f64).round() as u32;
            let committed = commit == Some(tg.t);
            if sea_only && tg.by_land && !committed {
                continue;
            }
            // A committed target is planned with the whole operation's cargo.
            let cargo = if committed {
                cargo.max(v.commit_cargo.iter().find(|x| x.0 == tg.t).map_or(0, |x| x.1))
            } else {
                cargo
            };
            let p = odds().p_win(cargo, def);
            // Greedy only lands at its attack threshold, so a plan below it is worth nothing
            // (a committed target keeps some slack).
            if p < self.landing_threshold(committed) {
                continue;
            }
            let (ea, _) = odds().expected_survivors(cargo, def);
            let value = if committed { tg.value * (1.0 + self.cfg.commit_bonus) } else { tg.value };
            let mut ev = p * value - self.cfg.loss_cost * (cargo as f64 - ea);
            if l > 0 {
                ev *= self.cfg.naval_discount.powi(l as i32) * v.survival(s, z, extra_fleets);
            }
            if ev > best.0 {
                best = (ev, Some(tg.t));
            }
        }
        best
    }

    fn landing_threshold(&self, committed: bool) -> f64 {
        if committed {
            self.cfg.attack_threshold - self.cfg.commit_slack
        } else {
            self.cfg.attack_threshold
        }
    }

    /// Update commitments after choosing `a` in `s` (before it is applied): drop commitments
    /// that are fulfilled, invalid or too old, and commit a transport group to its current
    /// target when it loads or sails.
    pub(crate) fn update_commits(&mut self, s: &GameState, a: &Action) {
        let me = s.current;
        let max_age = self.cfg.commit_turns * s.num_players as u32;
        let commits = std::mem::take(&mut self.commits);
        self.commits = commits
            .into_iter()
            .filter(|c| {
                s.ship(c.ship).is_some_and(|sh| sh.owner == me && sh.cargo > 0)
                    && s.owner[c.target as usize] != me
                    && s.turn.saturating_sub(c.since) <= max_age
            })
            .collect();
        let ship = match *a {
            Action::Load { ship, .. } | Action::MoveShip { ship, .. } => ship,
            Action::Unload { ship, .. } => {
                self.commits.retain(|c| c.ship != ship);
                return;
            }
            _ => return,
        };
        let Some(sh) = s.ship(ship).filter(|sh| sh.kind == ShipKind::Transport) else { return };
        let Some(v) = NavalView::new(self, s) else { return };
        let extra = if let Action::Load { count, .. } = *a { count } else { 0 };
        let group = self.group_cargo(s, sh.zone, false) + extra;
        // With sea terms, commit to the target the move logic steers by (same `can_unload`);
        // a different target made moved ships turn back towards it.
        let can_unload = v.sea.is_some() && extra == 0 && sh.loaded_turn != s.turn;
        let (_, target) = if extra > 0 {
            self.plan_value(s, &v, sh.zone, group, sh.moves_left, false, 0)
        } else {
            self.plan_value_loaded(s, &v, sh.zone, group, sh.moves_left, can_unload, 0)
        };
        let Some(target) = target else { return };
        // Commit every loaded transport of the group (and this one), keeping existing
        // commitments to the same target as they are.
        let zone = sh.zone;
        let ids: Vec<ShipId> = s
            .ships
            .iter()
            .filter(|x| x.owner == me && x.zone == zone && x.kind == ShipKind::Transport && (x.cargo > 0 || x.id == ship))
            .map(|x| x.id)
            .collect();
        for id in ids {
            match self.commits.iter_mut().find(|c| c.ship == id) {
                Some(c) if c.target == target => {}
                Some(c) => *c = Commit { ship: id, target, since: s.turn },
                None => self.commits.push(Commit { ship: id, target, since: s.turn }),
            }
        }
    }

    /// Threat projection of `cargo` armies on transports in `z` (sea terms): the values of the
    /// best three enemy coasts they could land on next turn at the attack threshold (the
    /// defenders grown as in plans), times `projection_weight`. A fleet in being: the opponent
    /// must defend every such coast.
    fn projection_value(&self, s: &GameState, v: &NavalView, z: SeaId, cargo: u32) -> f64 {
        let Some(sea) = &v.sea else { return 0.0 };
        let growth = self.cfg.defender_growth.round() as u32;
        let mut vals: Vec<f64> = sea
            .landable(s, s.current, z, cargo, growth, self.cfg.attack_threshold)
            .iter()
            .map(|&(t, _)| v.targets.iter().find(|tg| tg.t == t).map_or(1.0, |tg| tg.value))
            .collect();
        vals.sort_by(|a, b| b.total_cmp(a));
        self.cfg.projection_weight * vals.iter().take(3).sum::<f64>()
    }

    /// Pressure removed from our coasts on `z` by `delta` more (or fewer) of our fleets there
    /// (sea terms): the defence term of placement, `defence_weight * min(3, threat / (armies + 1))`.
    fn block_value(&self, s: &GameState, v: &NavalView, z: SeaId, delta: i32) -> f64 {
        let Some(sea) = &v.sea else { return 0.0 };
        let me = s.current;
        let mut gain = 0.0;
        for &c in s.map.sea_coasts(z) {
            if s.owner[c as usize] != me {
                continue;
            }
            let a = s.armies[c as usize] as f64 + 1.0;
            let before = v.coast_threat(c);
            let after = sea.threat_to_with(s, c, me, Some((z, delta)));
            gain += (before / a).min(3.0) - (after / a).min(3.0);
        }
        BLOCK_SCALE * self.cfg.defence_weight * gain
    }

    /// Expected loss of our fleets in `z` (with `delta` more or fewer) to enemy fleets that can
    /// reach it next turn: P(they win) times the fleets' value.
    fn exposure(&self, s: &GameState, v: &NavalView, z: SeaId, delta: i32) -> f64 {
        let Some(sea) = &v.sea else { return 0.0 };
        let mine = (v.my_fleets[z as usize] as i32 + delta).max(0) as u32;
        let e = sea.enemy_fleets_reaching(s.current, z);
        if mine == 0 || e == 0 {
            return 0.0;
        }
        fleet_battle(s, e, mine).0 * mine as f64 * self.ship_value(s, ShipKind::Fleet, 0)
    }

    /// "Hold or raid trade": the change in trade income (ours at full weight, an enemy's
    /// denied at half) if we had `delta` more (or fewer) fleets in trade zone `z`, assuming any
    /// enemy fleets there are gone when `cleared`. Times `trade_weight`; 0 off trade zones.
    fn trade_value(&self, s: &GameState, v: &NavalView, z: SeaId, delta: i32, cleared: bool) -> f64 {
        let w = self.cfg.trade_weight;
        if w == 0.0 || s.scenario.is_none() {
            return 0.0;
        }
        let Some(&(_, pays)) = s.trade_zones().iter().find(|x| x.0 == z) else { return 0.0 };
        let me = s.current;
        let mut others: Vec<engine::PlayerId> =
            s.ships.iter().filter(|x| x.zone == z && x.kind == ShipKind::Fleet && x.owner != me).map(|x| x.owner).collect();
        others.sort_unstable();
        others.dedup();
        let pays = pays as f64;
        let earn = |mine: i32, others: &[engine::PlayerId]| -> f64 {
            match (mine > 0, others) {
                (true, []) if s.trade_port(me, z) => pays,
                (false, [o]) if s.trade_port(*o, z) => -0.5 * pays,
                _ => 0.0,
            }
        };
        let mine = v.my_fleets[z as usize] as i32;
        let now = earn(mine, &others);
        if cleared {
            others.clear();
        }
        w * (earn((mine + delta).max(0), &others) - now)
    }

    /// Cargo of all our transports in `z` (`unloadable`: only those that can land this turn).
    /// Landings from several transports on one coast wear the defenders down one after
    /// another, so a sea's transports are planned as one group.
    fn group_cargo(&self, s: &GameState, z: SeaId, unloadable: bool) -> u32 {
        s.ships
            .iter()
            .filter(|sh| sh.owner == s.current && sh.zone == z && sh.kind == ShipKind::Transport)
            .filter(|sh| !unloadable || sh.loaded_turn != s.turn)
            .map(|sh| sh.cargo)
            .sum()
    }

    /// Unfilled capacity and cargo of our transports in `z` that can still load this turn.
    fn loadable(&self, s: &GameState, z: SeaId) -> (u32, u32) {
        let cap = s.rules.naval.transport_capacity;
        s.ships
            .iter()
            .filter(|sh| sh.owner == s.current && sh.zone == z && sh.kind == ShipKind::Transport && !sh.moved)
            .fold((0, 0), |(c, g), sh| (c + cap - sh.cargo, g + sh.cargo))
    }

    /// Extra score for placing `count` armies on `t`: the plan value they add to transports
    /// waiting to load on one of `t`'s seas.
    pub(crate) fn staging_bonus(&self, s: &GameState, v: Option<&NavalView>, t: TerritoryId, count: u32) -> f64 {
        let Some(v) = v else { return 0.0 };
        let mut best = 0.0;
        for &z in s.map.coast_seas(t) {
            let (room, cargo) = self.loadable(s, z);
            if room == 0 {
                continue;
            }
            let spare = s.armies[t as usize].saturating_sub(1);
            let before = cargo + room.min(spare);
            let after = cargo + room.min(spare + count);
            if after > before {
                let gain = self.plan_value(s, v, z, after, 0, false, 0).0 - self.plan_value(s, v, z, before, 0, false, 0).0;
                best = f64::max(best, gain);
            }
        }
        self.cfg.naval_weight * best
    }

    /// Empty transports elsewhere that could reach `z` by next turn: capacity a new transport
    /// would duplicate.
    fn idle_room_near(&self, s: &GameState, v: &NavalView, z: SeaId) -> u32 {
        let cap = s.rules.naval.transport_capacity;
        s.ships
            .iter()
            .filter(|sh| {
                sh.owner == s.current
                    && sh.kind == ShipKind::Transport
                    && sh.cargo == 0
                    && sh.zone != z
                    && v.dist[sh.zone as usize * v.ns + z as usize] <= v.moves
            })
            .count() as u32
            * cap
    }

    /// Marginal value of building `kind` in `z` this turn, assuming the remaining pool can be
    /// mustered on the sea's best coast. Empty transports nearby count as capacity already
    /// there, and the ship's cost is charged as armies not placed (`loss_cost` each).
    fn build_gain(&self, s: &GameState, v: &NavalView, z: SeaId, kind: ShipKind) -> f64 {
        let n = &s.rules.naval;
        let cost = s.build_cost(z, kind);
        let upkeep = self.cfg.loss_cost * cost as f64;
        let (room_here, cargo) = self.loadable(s, z);
        let room = room_here + if kind == ShipKind::Transport { self.idle_room_near(s, v, z) } else { 0 };
        let spare = v.spare[z as usize] + s.pool.saturating_sub(cost);
        match kind {
            ShipKind::Transport => {
                // Landings are lumpy: one transport may be too small to reach the attack
                // threshold where two or three would. Score the best average gain per transport
                // over buying k of them (as many as the pool affords).
                let before = self.plan_value(s, v, z, cargo + room.min(spare), 0, false, 0).0;
                let mut best = f64::MIN;
                for k in 1..=(s.pool / cost).max(1) {
                    let spare_k = v.spare[z as usize] + s.pool.saturating_sub(k * cost);
                    let after = cargo + (room + k * n.transport_capacity).min(spare_k);
                    let gain = (self.plan_value(s, v, z, after, 0, false, 0).0 - before) / k as f64;
                    best = best.max(gain);
                }
                best - upkeep
            }
            ShipKind::Fleet => {
                // Escort: better survival for what our transports here can carry.
                let load = cargo + room.min(spare);
                let escort = self.plan_value(s, v, z, load, 0, false, 1).0 - self.plan_value(s, v, z, load, 0, false, 0).0;
                // A new fleet sinks unescorted enemy transports in its sea at once.
                let prey: f64 = if s.enemy_fleets_in(z, s.current) {
                    0.0
                } else {
                    s.ships
                        .iter()
                        .filter(|sh| sh.zone == z && sh.owner != s.current)
                        .map(|sh| self.ship_value(s, sh.kind, sh.cargo))
                        .sum()
                };
                // Sea terms: holding the sea next to our coasts, and unescorted prey it could
                // reach next turn.
                let mut extra = 0.0;
                if let Some(sea) = v.sea.as_ref().filter(|_| self.cfg.fleet_jobs) {
                    extra += self.block_value(s, v, z, 1) - (self.exposure(s, v, z, 1) - self.exposure(s, v, z, 0));
                    // The best loaded, unescorted enemy transport it could catch next turn.
                    extra += 0.5
                        * s.ships
                            .iter()
                            .filter(|sh| {
                                sh.owner != s.current
                                    && sh.kind == ShipKind::Transport
                                    && sh.cargo > 0
                                    && sh.zone != z
                                    && sea.d(z, sh.zone) <= sea.moves
                                    && !escorted(s, sh)
                            })
                            .map(|sh| self.ship_value(s, sh.kind, sh.cargo))
                            .fold(0.0, f64::max);
                }
                escort + prey + extra - upkeep
            }
        }
    }

    /// What losing (or sinking) a ship is worth, in greedy's units: its cost and cargo as armies.
    fn ship_value(&self, s: &GameState, kind: ShipKind, cargo: u32) -> f64 {
        2.0 * self.cfg.loss_cost * (s.ship_cost(kind) + cargo) as f64
    }

    /// Score of a `Build`, given the best placement scores of the full and reduced pools.
    pub(crate) fn build_score(&self, s: &GameState, v: &NavalView, zone: SeaId, kind: ShipKind, best_reduced: f64) -> f64 {
        let gain = self.cfg.naval_weight * self.build_gain(s, v, zone, kind);
        if gain > 1e-9 {
            best_reduced + gain
        } else {
            IGNORED_SCORE
        }
    }

    /// Value of an empty transport in `z`: the best plan from a sea with spare armies on its
    /// coast, discounted by the turns to get there (loading here now if `can_load_here`).
    fn empty_value(&self, s: &GameState, v: &NavalView, z: SeaId, can_load_here: bool) -> f64 {
        let cap = s.rules.naval.transport_capacity;
        let mut best = 0.0;
        for y in 0..v.ns as SeaId {
            let d = v.dist[z as usize * v.ns + y as usize];
            if d == FAR || v.spare[y as usize] == 0 {
                continue;
            }
            let wait = if d == 0 && can_load_here { 0 } else { (d as u32).max(1).div_ceil(v.moves as u32) };
            let ev = self.plan_value(s, v, y, cap.min(v.spare[y as usize]), v.moves, false, 0).0
                * self.cfg.naval_discount.powi(wait as i32);
            best = f64::max(best, ev);
        }
        best
    }

    /// Score of a naval attack-phase action, or `None` if greedy wouldn't play it.
    pub(crate) fn naval_score(&self, s: &GameState, v: &NavalView, a: &Action) -> Option<f64> {
        let me = s.current;
        let w = self.cfg.naval_weight;
        let pos = |x: f64| (x > 1e-9).then_some(x);
        match *a {
            Action::Unload { ship, to } => {
                let sh = s.ship(ship)?;
                let group = self.group_cargo(s, sh.zone, true);
                if s.owner[to as usize] != me {
                    let (score, p) = self.blitz_score(s, group, to, None);
                    let committed = v.commit[sh.zone as usize] == Some(to);
                    (p >= self.landing_threshold(committed)).then_some(score)
                } else {
                    // Put stranded cargo ashore when it has nowhere better to go (no plan, and
                    // with sea terms no coast it threatens).
                    let stay = self.plan_value_loaded(s, v, sh.zone, group, sh.moves_left, true, 0).0
                        + self.projection_value(s, v, sh.zone, group);
                    (stay <= 1e-9).then_some(0.01)
                }
            }
            Action::Load { ship, from, count } => {
                let sh = s.ship(ship)?;
                let free = if s.marshals_on() { engine::units::total(&s.load_kinds(from)) } else { s.armies[from as usize].saturating_sub(1) };
                let full = (s.rules.naval.transport_capacity - sh.cargo).min(free);
                if count != full {
                    return None;
                }
                // Lumpy like builds: credit this load with its share of loading everything
                // the sea's waiting transports can take from its coasts.
                let group = self.group_cargo(s, sh.zone, false);
                let (room, _) = self.loadable(s, sh.zone);
                let coast_spare: u32 = s
                    .map
                    .sea_coasts(sh.zone)
                    .iter()
                    .filter(|&&t| s.owner[t as usize] == me)
                    .map(|&t| s.armies[t as usize].saturating_sub(1))
                    .sum();
                let total = room.min(coast_spare).max(count);
                let before = self.plan_value(s, v, sh.zone, group, sh.moves_left, false, 0).0
                    + self.projection_value(s, v, sh.zone, group);
                let full = self.plan_value(s, v, sh.zone, group + total, sh.moves_left, false, 0).0
                    + self.projection_value(s, v, sh.zone, group + total);
                let after = before + (full - before) * count as f64 / total as f64;
                // The armies leave a territory: count the defence pressure that adds there.
                let thr = crate::util::threat(s, from) as f64;
                let a0 = s.armies[from as usize] as f64;
                let exposure = self.cfg.defence_weight * ((thr / (a0 - count as f64 + 1.0)).min(3.0) - (thr / (a0 + 1.0)).min(3.0));
                pos(w * (after - before) - exposure)
            }
            Action::MoveShip { ship, to } => {
                let sh = s.ship(ship)?;
                match sh.kind {
                    ShipKind::Transport if sh.cargo > 0 => {
                        // Move only towards the target of the group this ship is in, so ships
                        // leaving a group one at a time don't turn back to rejoin it.
                        let can_unload = sh.loaded_turn != s.turn;
                        let here = self.group_cargo(s, sh.zone, false);
                        let (_, mut target) = self.plan_value_loaded(s, v, sh.zone, here, sh.moves_left, can_unload, 0);
                        // Sea terms: a transport that has already moved this turn steers by its
                        // own commitment, not by its current group's target. Groups change as
                        // ships move, and their targets with them, which made ships shuttle.
                        if v.sea.is_some() && sh.moved {
                            if let Some(c) = self.commits.iter().find(|c| c.ship == ship && v.targets.iter().any(|tg| tg.t == c.target)) {
                                target = Some(c.target);
                            }
                        }
                        let mut proj_go = self.projection_value(s, v, to, here);
                        let mut proj_stop = self.projection_value(s, v, sh.zone, here);
                        // With invasions, a fleet in being counts only as far as it survives.
                        if self.cfg.invasions {
                            proj_go *= v.survival(s, to, 0);
                            proj_stop *= v.survival(s, sh.zone, 0);
                        }
                        let Some(i) = v.targets.iter().position(|tg| Some(tg.t) == target) else {
                            // No target: with sea terms, move to a sea that threatens more
                            // coasts (a fleet in being), by a margin, and only as a ship's first
                            // move of the turn: groups change as ships move, and with them the
                            // best sea, which made ships shuttle.
                            if sh.moved {
                                return None;
                            }
                            return (proj_go > proj_stop + PROJECTION_MARGIN).then(|| w * (proj_go - proj_stop));
                        };
                        let nt = v.targets.len();
                        if v.target_dist[to as usize * nt + i] >= v.target_dist[sh.zone as usize * nt + i] {
                            return None;
                        }
                        let go = self.plan_value_c(s, v, to, here, sh.moves_left - 1, can_unload, 0, v.commit[sh.zone as usize], false).0;
                        let stop = self.plan_value_loaded(s, v, sh.zone, here, 0, can_unload, 0).0;
                        pos(w * (go + proj_go - stop - proj_stop))
                    }
                    ShipKind::Transport => {
                        let go = self.empty_value(s, v, to, false);
                        let stop = self.empty_value(s, v, sh.zone, !sh.moved);
                        pos(w * (go - stop))
                    }
                    ShipKind::Fleet => pos(self.fleet_move_score(s, v, sh, to)),
                }
            }
            _ => None,
        }
    }

    /// Fleet `sh` entering `to`: battle value there, plus escort value gained there and lost
    /// where it leaves. With sea terms, an attack on defending fleets is judged by the chance
    /// that all our fleets able to reach `to` this turn, entering one after another (the engine
    /// fights each entry at once), sink the defenders; fleets also hunt unescorted transports a
    /// move further on, and hold seas next to our coasts against amphibious threats.
    fn fleet_move_score(&self, s: &GameState, v: &NavalView, sh: &Ship, to: SeaId) -> f64 {
        let me = s.current;
        let from = sh.zone;
        let enemy_fleets = s.ships.iter().filter(|x| x.zone == to && x.owner != me && x.kind == ShipKind::Fleet).count() as u32;
        let prey: f64 = s.ships.iter().filter(|x| x.zone == to && x.owner != me).map(|x| self.ship_value(s, x.kind, x.cargo)).sum();
        let mine = v.my_fleets[to as usize] + 1;
        let fleet_value = self.ship_value(s, ShipKind::Fleet, 0);
        // Chance that `to` is ours alone after the move (trade).
        let mut p_clear = 1.0;
        let battle = if prey == 0.0 {
            0.0
        } else if enemy_fleets == 0 {
            prey
        } else if let Some(sea) = v.sea.as_ref().filter(|_| self.cfg.fleet_jobs) {
            // Our fleets that can still reach `to` this turn, this one included.
            let k = s
                .ships
                .iter()
                .filter(|x| x.owner == me && x.kind == ShipKind::Fleet && x.moves_left > 0 && sea.d(x.zone, to) <= x.moves_left)
                .count() as u32;
            let pc = chain_clear(s, k.max(1), enemy_fleets);
            if pc < self.cfg.attack_threshold {
                return 0.0;
            }
            p_clear = pc;
            // Roughly one of ours lost per defender in an even exchange.
            pc * prey - k.min(enemy_fleets) as f64 * fleet_value
        } else {
            let (pw, pd) = fleet_battle(s, mine, enemy_fleets);
            if pw < self.cfg.attack_threshold {
                return 0.0;
            }
            p_clear = pw;
            let lose = 1.0 - pw - pd;
            pw * prey - (lose + pd) * mine as f64 * fleet_value
        };
        // Escort: loaded transports waiting in a sea gain (or lose) one fleet of cover.
        let escort_at = |z: SeaId, delta: i32| -> f64 {
            let g = self.group_cargo(s, z, false);
            self.plan_value_loaded(s, v, z, g, 0, false, delta).0 - self.plan_value_loaded(s, v, z, g, 0, false, 0).0
        };
        let mut score = battle + self.cfg.naval_weight * (escort_at(to, 1) + escort_at(from, -1));
        // Hold or raid trade: income gained (or denied) at `to`, lost where we leave.
        score += p_clear * self.trade_value(s, v, to, 1, enemy_fleets > 0) + self.trade_value(s, v, from, -1, false);
        if let Some(sea) = v.sea.as_ref().filter(|_| self.cfg.fleet_jobs) {
            // Hunt: unescorted transports one more move away.
            if sh.moves_left > 1 && enemy_fleets == 0 {
                let hunt = s
                    .ships
                    .iter()
                    .filter(|x| x.owner != me && x.kind == ShipKind::Transport && x.zone != to && sea.d(to, x.zone) <= sh.moves_left - 1 && !escorted(s, x))
                    .map(|x| self.ship_value(s, x.kind, x.cargo))
                    .fold(0.0, f64::max);
                score += HUNT_DISCOUNT * hunt;
            }
            // Sea control: pressure removed from our coasts at `to`, added back at `from`; and
            // the risk of ending the turn where stronger enemy fleets can strike.
            if enemy_fleets == 0 {
                score += self.block_value(s, v, to, 1);
                score -= self.exposure(s, v, to, 1) - self.exposure(s, v, to, 0);
            }
            score += self.block_value(s, v, from, -1);
            score += self.exposure(s, v, from, 0) - self.exposure(s, v, from, -1);
        }
        score
    }
}

#[cfg(test)]
mod tests {
    use crate::greedy::{GreedyAgent, GreedyConfig};
    use crate::{ActContext, Agent};
    use engine::{Action, Event, GameState, Map, RngDice, RulesConfig};
    use std::sync::Arc;

    /// On a map with seas, greedy's choice scores highest in `score_actions` (as on land
    /// maps), `choose` plays what `act` plays with the same commitments (act decides before it
    /// updates them), commitments get made, and it builds, loads and lands.
    #[test]
    fn naval_policy_is_consistent_and_used() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas-naval.json");
        let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
        // With invasions (default), plans do the loading; without, the one-turn naval play
        // with commitments. Both must keep `choose`, `act` and `score_actions` consistent.
        for invasions in [true, false] {
        let cfg = GreedyConfig { invasions, ..GreedyConfig::default() };
        let mut agents: Vec<GreedyAgent> = (0..4).map(|_| GreedyAgent::new(cfg.clone())).collect();
        let (mut builds, mut loads, mut landings, mut committed, mut planned) = (0, 0, 0, 0, 0);
        let mut scores = Vec::new();
        for seed in 0..4 {
            let mut s = GameState::new(map.clone(), Arc::new(RulesConfig::default()), 4, seed);
            for (i, a) in agents.iter_mut().enumerate() {
                a.new_game(i as u8, &s, seed);
            }
            let mut dice = RngDice::for_game(seed);
            while !s.is_over() && s.turn < 160 {
                let legal = s.legal_actions();
                let g = &agents[s.current as usize];
                let a = g.choose(&s, &legal);
                g.score_actions(&s, &legal, &mut scores);
                if let Some(i) = legal.iter().position(|l| *l == a) {
                    let top = scores.iter().map(|x| x.1).fold(f64::MIN, f64::max);
                    assert_eq!(scores[i].1, top, "{a:?} in {:?}", s.phase);
                }
                committed += g.commits.len();
                planned += g.invasion.is_some() as u32;
                let acted = agents[s.current as usize].act(s.observe(s.current), &legal, &ActContext::default()).action;
                assert_eq!(acted, a, "act and choose differ in {:?}", s.phase);
                match a {
                    Action::Build { .. } => builds += 1,
                    Action::Load { .. } => loads += 1,
                    _ => {}
                }
                let mut ev = Vec::new();
                s.apply(a, &mut dice, &mut ev).unwrap();
                landings += ev.iter().filter(|e| matches!(e, Event::Landed { .. })).count();
            }
        }
        assert!(builds > 0 && loads > 0 && landings > 0, "invasions {invasions}: builds {builds}, loads {loads}, landings {landings}");
        if invasions {
            assert!(planned > 0, "no invasion plans were made");
        } else {
            assert!(committed > 0, "no commitments were made");
        }
        }
    }
}


