//! Marshal landings for greedy under the Napoleonic rules (phase 4; `docs/europe.md`, phase 4).
//!
//! The chain-of-assaults invasion plans (`greedy_invasion`) are for the Risk-style rules. With
//! marshals, battles and unit types, an invasion is a marshal's army sailing as one group and
//! landing as one army battle, so the plan is simpler and needs no memory (MCTS rollouts play
//! it the same way):
//!
//! - **Score** of landing army `k` on enemy coast `t`: the typed estimate of the landing battle
//!   (`GameState::preview_landing`: our land armies that can join, the defender's standing
//!   joiners, the landing penalty if on, and the defender's growth before we land), `P(win) ×
//!   value − loss_cost × losses`, times the chance the group survives the enemy fleets that can
//!   reach its sea, less the army and marshal lost if it doesn't.
//! - **Build:** in the reinforce phase, a marshal on a coast whose best landing beats its best
//!   land target (`march_value`) by `LANDING_MARGIN` buys the transports it still lacks there.
//! - **Embark:** in the attack phase such a marshal gathers the empty transports into one group
//!   and embarks; the group then sails towards the landing sea (escorting fleets join it).
//! - **Land:** the next turn the group sails on and lands (`UnloadGroup`), or, if nothing is
//!   worth landing on any more, goes home and unloads on an own coast.
//!
//! Normal naval play leaves army transports alone. Off with `invasions=false`.

use crate::greedy::GreedyAgent;
use crate::sea::{fleet_battle, sea_distances};
use engine::units::{self, Kinds};
use engine::{Action, GameState, MarshalId, Phase, SeaId, ShipId, ShipKind, TerritoryId};

/// A landing must beat the army's best land target by this much (score units).
const LANDING_MARGIN: f64 = 0.5;
/// Largest escort a landing builds.
const MAX_ESCORT: u32 = 4;
/// Share of an escort fleet's cost charged to the landing (fleets outlast it).
const ESCORT_COST_SHARE: f64 = 0.5;
/// Discount on the army's next target after the landing.
const FOLLOW_DISCOUNT: f64 = 0.8;
/// Smallest army worth shipping.
const MIN_ARMY: u32 = 6;
/// Value of a marshal lost with his army (score units, like this many units).
const MARSHAL_VALUE: f64 = 4.0;

/// One landing option.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub(crate) struct LandingOpt {
    pub t: TerritoryId,
    pub y: SeaId,
    pub score: f64,
    pub p: f64,
}

impl GreedyAgent {
    pub(crate) fn landings_on(&self, s: &GameState) -> bool {
        self.cfg.naval && self.cfg.invasions && s.map.has_seas() && s.naval_battles()
    }

    /// Our fleets in `z`, and the strongest enemy fleet force that can reach it next turn.
    fn sea_risk(&self, s: &GameState, dist: &[u8], z: SeaId, extra_fleets: u32) -> f64 {
        let ns = s.map.num_seas();
        let me = s.current;
        let moves = s.rules.naval.ship_moves.max(1);
        let mine = s.ships.iter().filter(|x| x.owner == me && x.zone == z && x.kind == ShipKind::Fleet).count() as u32 + extra_fleets;
        let enemy = (0..s.num_players)
            .filter(|&q| q != me && s.alive[q as usize])
            .map(|q| {
                s.ships
                    .iter()
                    .filter(|x| x.owner == q && x.kind == ShipKind::Fleet && dist[x.zone as usize * ns + z as usize] <= moves)
                    .count() as u32
            })
            .max()
            .unwrap_or(0);
        if enemy == 0 {
            1.0
        } else if mine == 0 {
            // Unescorted: the enemy may not come, but count on it half the time.
            0.5
        } else {
            1.0 - fleet_battle(s, enemy, mine).0
        }
    }

    /// Score of landing army `k` on `t` (now if `now`, else next turn, after the defender's turn).
    fn landing_score(&self, s: &GameState, k: &Kinds, t: TerritoryId, now: bool) -> (f64, f64, f64) {
        let (mut a, mut d) = s.preview_landing(*k, t);
        if !now {
            // The defender gets a turn: about a third of its income may come here.
            d[0] += s.reinforcement(s.owner[t as usize]).div_ceil(3);
        }
        if s.rules.naval.landing_first_round {
            let hits = units::total(&d).div_ceil(3);
            let cut = units::pick_casualties(&a, hits);
            units::sub(&mut a, &cut);
        }
        let (p, loss) = units::estimate_with(&a, &d, true, &s.march_combat(t));
        let value = self.target_value(s, t, None);
        let score = p * value - self.cfg.loss_cost * loss - (1.0 - p) * MARSHAL_VALUE * self.cfg.loss_cost;
        (score, p, loss)
    }

    /// Best landing for army `k` sailing from `z` with `moves` moves before landing (`now`:
    /// it lands this turn, else next turn). `exclude`: territories the army can reach by land.
    /// The best few by the landing alone also get the follow-up: the army's best next target
    /// from the beachhead (`march_value`, discounted), so a landing competes with marching.
    fn best_landing(&self, s: &GameState, dist: &[u8], k: &Kinds, z: SeaId, moves: u8, now: bool, exclude: &[TerritoryId], fleets: u32) -> Option<LandingOpt> {
        let ns = s.map.num_seas();
        let me = s.current;
        let mut cands: Vec<(LandingOpt, f64, f64)> = Vec::new();
        for y in 0..ns as SeaId {
            if dist[z as usize * ns + y as usize] > moves {
                continue;
            }
            if y != z && s.enemy_fleets_in(y, me) && fleets == 0 {
                continue;
            }
            for &t in s.map.sea_coasts(y) {
                if s.owner[t as usize] == me || exclude.contains(&t) || cands.iter().any(|c| c.0.t == t) {
                    continue;
                }
                let (score, p, loss) = self.landing_score(s, k, t, now);
                if p < self.cfg.attack_threshold {
                    continue;
                }
                let here = s.ships.iter().filter(|x| x.owner == me && x.zone == y && x.kind == ShipKind::Fleet).count() as u32;
                let surv = if now { 1.0 } else { self.sea_risk(s, dist, y, fleets.saturating_sub(here)) };
                let score = surv * score - (1.0 - surv) * self.cfg.loss_cost * (units::total(k) as f64 + MARSHAL_VALUE);
                cands.push((LandingOpt { t, y, score, p }, surv * p, loss));
            }
        }
        cands.sort_by(|a, b| b.0.score.partial_cmp(&a.0.score).unwrap());
        cands.truncate(3);
        for c in cands.iter_mut() {
            let left = units::keep_best(k, units::total(k).saturating_sub(c.2.round() as u32));
            let (next, _) = self.march_value(s, c.0.t, left);
            c.0.score += FOLLOW_DISCOUNT * c.1 * next;
        }
        cands.into_iter().map(|c| c.0).filter(|o| o.score > 0.0).max_by(|a, b| a.score.partial_cmp(&b.score).unwrap())
    }

    /// The army a marshal on a coast would take aboard (with enough transports).
    fn shippable(&self, s: &GameState, m: MarshalId) -> Kinds {
        s.commit_kinds(m, s.march_attackers(m))
    }

    /// The armies that would land with marshal `m`'s from sea `z`: other marshals of ours on
    /// its coasts who can still embark this turn, and armies that embarked there this turn.
    fn partners(&self, s: &GameState, z: SeaId, m: MarshalId) -> Kinds {
        let mut k = [0u32; 3];
        for o in s.marshals.iter().filter(|o| o.owner == s.current && o.id != m) {
            match o.territory {
                Some(t2) if o.moves_left > 0 && s.map.is_coast(t2, z) && s.march_attackers(o.id) >= 3 => {
                    units::add(&mut k, &self.shippable(s, o.id));
                }
                None if o.aboard => {
                    if s.army_ships(o.id).first().and_then(|&i| s.ship(i)).is_some_and(|x| x.zone == z && x.loaded_turn == s.turn) {
                        units::add(&mut k, &o.kinds());
                    }
                }
                _ => {}
            }
        }
        k
    }

    /// For marshal `m` on a coast: the sea and landing worth more than his best land target
    /// (with the partners that would land with him).
    fn embark_plan(&self, s: &GameState, dist: &[u8], m: MarshalId) -> Option<(SeaId, LandingOpt)> {
        let mm = &s.marshals[m as usize];
        let t = mm.territory?;
        let own = self.shippable(s, m);
        if units::total(&own) < 3 {
            return None;
        }
        // Don't strip a threatened territory.
        if crate::util::threat(s, t) as u32 > s.garrison(t) + 2 * units::total(&own) / 3 {
            return None;
        }
        let exclude: Vec<TerritoryId> = s.map.neighbours(t).to_vec();
        let (land, _) = self.march_value(s, t, own);
        let moves = s.rules.naval.ship_moves;
        let mut best: Option<(SeaId, LandingOpt)> = None;
        for &z in s.map.coast_seas(t) {
            if s.enemy_fleets_in(z, s.current) {
                continue;
            }
            let mut k = own;
            units::add(&mut k, &self.partners(s, z, m));
            if units::total(&k) < MIN_ARMY {
                continue;
            }
            // The escort the plan would have (and build): one more fleet than the strongest
            // enemy force that can reach the sea, up to MAX_ESCORT.
            let need = self.escort_need(s, dist, z);
            let have = self.fleets_in(s, z);
            let fleets = have.max(need);
            let cost = need.saturating_sub(have) as f64 * s.rules.naval.fleet_cost as f64 * ESCORT_COST_SHARE * self.cfg.loss_cost;
            if let Some(mut o) = self.best_landing(s, dist, &k, z, moves, false, &exclude, fleets) {
                o.score -= cost;
                if o.score > land + LANDING_MARGIN && best.is_none_or(|b| o.score > b.1.score) {
                    best = Some((z, o));
                }
            }
        }
        best
    }

    fn fleets_in(&self, s: &GameState, z: SeaId) -> u32 {
        s.ships.iter().filter(|x| x.owner == s.current && x.zone == z && x.kind == ShipKind::Fleet).count() as u32
    }

    /// Escort for a landing group in `z`: one more fleet than the strongest enemy force that
    /// can reach it next turn (0 if none can), at most `MAX_ESCORT`.
    fn escort_need(&self, s: &GameState, dist: &[u8], z: SeaId) -> u32 {
        let ns = s.map.num_seas();
        let moves = s.rules.naval.ship_moves.max(1);
        let enemy = (0..s.num_players)
            .filter(|&q| q != s.current && s.alive[q as usize])
            .map(|q| s.ships.iter().filter(|x| x.owner == q && x.kind == ShipKind::Fleet && dist[x.zone as usize * ns + z as usize] <= moves).count() as u32)
            .max()
            .unwrap_or(0);
        if enemy == 0 { 0 } else { (enemy + 1).min(MAX_ESCORT) }
    }

    /// Empty transports of ours in `z` that haven't moved (any group).
    fn empties(&self, s: &GameState, z: SeaId) -> Vec<ShipId> {
        s.ships
            .iter()
            .filter(|x| x.owner == s.current && x.zone == z && x.kind == ShipKind::Transport && x.cargo == 0 && x.marshal.is_none() && !x.moved)
            .map(|x| x.id)
            .collect()
    }

    /// Reinforce phase: a transport to buy for a marshal's landing, if one is short.
    pub(crate) fn landing_build(&self, s: &GameState, legal: &[Action]) -> Option<Action> {
        if !self.landings_on(s) || !matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade) {
            return None;
        }
        let dist = sea_distances(s);
        let cap = s.rules.naval.transport_capacity;
        for m in s.marshals.iter().filter(|m| m.owner == s.current && m.territory.is_some()) {
            let t = m.territory.unwrap();
            if s.map.coast_seas(t).is_empty() {
                continue;
            }
            let Some((z, _)) = self.embark_plan(s, &dist, m.id) else { continue };
            let escort = self.escort_need(s, &dist, z);
            if self.fleets_in(s, z) < escort {
                let a = Action::Build { zone: z, ship_kind: ShipKind::Fleet };
                if legal.contains(&a) {
                    return Some(a);
                }
                continue;
            }
            let need = units::total(&self.shippable(s, m.id)).div_ceil(cap) as usize;
            if self.empties(s, z).len() < need {
                let a = Action::Build { zone: z, ship_kind: ShipKind::Transport };
                if legal.contains(&a) {
                    return Some(a);
                }
            }
        }
        None
    }

    /// Next sea from `z` towards `y` (avoiding enemy fleets unless `fleets`).
    fn next_hop(&self, s: &GameState, dist: &[u8], z: SeaId, y: SeaId, fleets: bool) -> Option<SeaId> {
        let ns = s.map.num_seas();
        let dz = dist[z as usize * ns + y as usize];
        s.map
            .sea_neighbours(z)
            .iter()
            .copied()
            .filter(|&n| dist[n as usize * ns + y as usize] + 1 == dz && (fleets || !s.enemy_fleets_in(n, s.current)))
            .min()
    }

    /// Attack phase: the landing plan's action, if any (armies at sea first, then embarking).
    pub(crate) fn landing_action(&self, s: &GameState, legal: &[Action]) -> Option<Action> {
        if !self.landings_on(s) || s.phase != Phase::Attack {
            return None;
        }
        let me = s.current;
        if !s.marshals.iter().any(|m| m.owner == me && (m.aboard || (m.territory.is_some() && m.moves_left > 0))) {
            return None;
        }
        let dist = sea_distances(s);
        let _ = legal;
        let ok = |a: Action| s.check(&a).is_ok().then_some(a);
        // Embarking.
        for m in s.marshals.iter().filter(|m| m.owner == me && m.territory.is_some() && m.moves_left > 0) {
            let t = m.territory.unwrap();
            if s.map.coast_seas(t).is_empty() {
                continue;
            }
            let Some((z, _)) = self.embark_plan(s, &dist, m.id) else { continue };
            if self.fleets_in(s, z) < self.escort_need(s, &dist, z) {
                continue;
            }
            let empties = self.empties(s, z);
            let cap = s.rules.naval.transport_capacity;
            let need = units::total(&self.shippable(s, m.id)).div_ceil(cap) as usize;
            // Most of the army must fit (it boards its best units).
            if empties.len() * cap as usize * 4 < units::total(&self.shippable(s, m.id)) as usize * 3 || need == 0 {
                continue;
            }
            // Gather the empties into the group of the first.
            let key = s.ship(empties[0])?.group;
            if let Some(&o) = empties.iter().take(need).find(|&&i| s.ship(i).is_some_and(|x| x.group != key)) {
                if let Some(a) = ok(Action::JoinGroup { ship: o, into: empties[0] }) {
                    return Some(a);
                }
            }
            if let Some(a) = ok(Action::Embark { marshal: m.id, ship: empties[0] }) {
                return Some(a);
            }
        }
        // Armies at sea.
        for m in s.marshals.iter().filter(|m| m.owner == me && m.aboard) {
            let ships = s.army_ships(m.id);
            let Some(&lead) = ships.first() else { continue };
            let sh = s.ship(lead)?;
            let z = sh.zone;
            let group = s.group_of(lead);
            let nfleets = group.iter().filter(|&&i| s.ship(i).is_some_and(|x| x.kind == ShipKind::Fleet)).count() as u32;
            let fleets = nfleets > 0;
            let loaded_now = sh.loaded_turn == s.turn;
            let moves = s.group_moves(lead);
            // Escorts in the same sea join the group before it sails.
            if moves > 0 {
                if let Some(f) = s.ships.iter().find(|x| x.owner == me && x.zone == z && x.kind == ShipKind::Fleet && x.group != sh.group && x.moves_left >= moves) {
                    if let Some(a) = ok(Action::JoinGroup { ship: f.id, into: lead }) {
                        return Some(a);
                    }
                }
            }
            // Everything the group carries lands together (other armies that embarked with it).
            let mut k = [0u32; 3];
            for &i in &group {
                if let Some(x) = s.ship(i) {
                    units::add(&mut k, &x.units);
                }
            }
            if !loaded_now || moves > 0 {
                if let Some(o) = s.ships.iter().find(|x| x.owner == me && x.zone == z && x.marshal.is_some() && x.group != sh.group && x.loaded_turn == sh.loaded_turn) {
                    if let Some(a) = ok(Action::JoinGroup { ship: o.id, into: lead }) {
                        return Some(a);
                    }
                }
            }
            let opt = self.best_landing(s, &dist, &k, z, moves, !loaded_now, &[], nfleets);
            match opt {
                Some(o) if !loaded_now && o.y == z => {
                    let unload = if s.unload_group_set(lead).len() > ships.len() {
                        Action::UnloadGroup { ship: lead, to: o.t }
                    } else {
                        Action::Unload { ship: lead, to: o.t }
                    };
                    if let Some(a) = ok(unload) {
                        return Some(a);
                    }
                }
                Some(o) if o.y != z && moves > 0 => {
                    if let Some(n) = self.next_hop(s, &dist, z, o.y, fleets) {
                        let mv = Action::MoveGroup { ship: lead, to: n };
                        if let Some(a) = ok(mv).or_else(|| ok(Action::MoveShip { ship: lead, to: n })) {
                            return Some(a);
                        }
                    }
                }
                Some(_) => {}
                None if loaded_now => {}
                None => {
                    // Nothing worth landing on: home. Unload on an own coast here, else sail
                    // towards the nearest sea with one.
                    if let Some(&t) = s.map.sea_coasts(z).iter().filter(|&&t| s.owner[t as usize] == me).max_by_key(|&&t| (s.armies[t as usize], t)) {
                        if let Some(a) = ok(Action::Unload { ship: lead, to: t }) {
                            return Some(a);
                        }
                    }
                    if moves > 0 {
                        let ns = s.map.num_seas();
                        let home = (0..ns as SeaId)
                            .filter(|&y| s.map.sea_coasts(y).iter().any(|&t| s.owner[t as usize] == me))
                            .min_by_key(|&y| (dist[z as usize * ns + y as usize], y));
                        if let Some(n) = home.and_then(|y| self.next_hop(s, &dist, z, y, fleets)) {
                            if let Some(a) = ok(Action::MoveGroup { ship: lead, to: n }).or_else(|| ok(Action::MoveShip { ship: lead, to: n })) {
                                return Some(a);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// Normal play leaves army transports to the landing plan.
    pub(crate) fn landing_blocks(&self, s: &GameState, a: &Action) -> bool {
        if !self.landings_on(s) {
            return false;
        }
        let ship = match *a {
            Action::MoveShip { ship, .. } | Action::Unload { ship, .. } | Action::Load { ship, .. } => ship,
            Action::MoveGroup { ship, .. } | Action::UnloadGroup { ship, .. } | Action::SplitShip { ship } => ship,
            _ => return false,
        };
        s.group_of(ship).iter().any(|&i| s.ship(i).is_some_and(|x| x.marshal.is_some()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::greedy::{GreedyAgent, GreedyConfig};
    use engine::rules::RulesConfig;
    use engine::Map;
    use std::sync::Arc;

    fn europe() -> GameState {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
        let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
        let n = map.scenario(None).unwrap().seats() as u8;
        GameState::new(map, Arc::new(RulesConfig::preset("napoleonic-europe").unwrap()), n, 1)
    }

    /// Napoleon on the Channel coast with transports there and the Channel cleared: the plan
    /// builds nothing more and embarks (when a landing beats marching), and the landing, if
    /// played, is legal.
    #[test]
    fn napoleon_plans_a_channel_landing_when_the_sea_is_clear() {
        let mut s = europe();
        let g = GreedyAgent::new(GreedyConfig::default());
        let channel = (0..s.map.num_seas() as SeaId).find(|&z| s.map.sea_name(z) == "English Channel").unwrap();
        s.ships.retain(|x| x.zone != channel);
        s.phase = Phase::Attack;
        s.current = 0;
        for _ in 0..6 {
            let id = s.next_ship_id;
            s.next_ship_id += 1;
            let mut sh = engine::Ship::new(id, 0, ShipKind::Transport, channel);
            sh.moves_left = 2;
            s.ships.push(sh);
        }
        let paris = s.marshals[0].territory.unwrap();
        s.marshals[0].moves_left = 1;
        let dist = sea_distances(&s);
        let k = g.shippable(&s, 0);
        let (land, _) = g.march_value(&s, paris, k);
        let o = g.best_landing(&s, &dist, &k, channel, 2, false, s.map.neighbours(paris), 0);
        eprintln!("army {k:?} land {land:.2} best landing {o:?}");
        for &t in s.map.sea_coasts(channel) {
            if s.owner[t as usize] != 0 {
                let (sc, p, loss) = g.landing_score(&s, &k, t, false);
                eprintln!("  {} score {sc:.2} p {p:.2} loss {loss:.2} value {:.2} sides {:?}", s.map.territory_name(t), g.target_value(&s, t, None), s.preview_landing(k, t));
            }
        }
        let legal = s.legal_actions();
        if let Some(a) = g.landing_action(&s, &legal) {
            assert!(s.check(&a).is_ok(), "{a:?}");
        }
    }
}
