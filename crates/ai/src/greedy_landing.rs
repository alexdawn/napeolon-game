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
const LANDING_MARGIN: f64 = 1.0;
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
    fn landing_score(&self, s: &GameState, k: &Kinds, t: TerritoryId, now: bool) -> (f64, f64) {
        let (mut a, mut d) = s.preview_landing(*k, t);
        if !now {
            // The defender gets a turn: about half its income may come here.
            d[0] += s.reinforcement(s.owner[t as usize]).div_ceil(2);
        }
        if s.rules.naval.landing_first_round {
            let hits = units::total(&d).div_ceil(3);
            let cut = units::pick_casualties(&a, hits);
            units::sub(&mut a, &cut);
        }
        let (p, loss) = units::estimate(&a, &d, true);
        let value = self.target_value(s, t, None);
        let score = p * value - self.cfg.loss_cost * loss - (1.0 - p) * MARSHAL_VALUE * self.cfg.loss_cost;
        (score, p)
    }

    /// Best landing for army `k` sailing from `z` with `moves` moves before landing (`now`:
    /// it lands this turn, else next turn). `exclude`: territories the army can reach by land.
    fn best_landing(&self, s: &GameState, dist: &[u8], k: &Kinds, z: SeaId, moves: u8, now: bool, exclude: &[TerritoryId], fleets: bool) -> Option<LandingOpt> {
        let ns = s.map.num_seas();
        let me = s.current;
        let mut best: Option<LandingOpt> = None;
        for y in 0..ns as SeaId {
            if dist[z as usize * ns + y as usize] > moves {
                continue;
            }
            if y != z && s.enemy_fleets_in(y, me) && !fleets {
                continue;
            }
            for &t in s.map.sea_coasts(y) {
                if s.owner[t as usize] == me || exclude.contains(&t) {
                    continue;
                }
                let (score, p) = self.landing_score(s, k, t, now);
                if p < self.cfg.attack_threshold {
                    continue;
                }
                let surv = if now { 1.0 } else { self.sea_risk(s, dist, y, 0) };
                let score = surv * score - (1.0 - surv) * self.cfg.loss_cost * (units::total(k) as f64 + MARSHAL_VALUE);
                if best.is_none_or(|b| score > b.score) {
                    best = Some(LandingOpt { t, y, score, p });
                }
            }
        }
        best.filter(|b| b.score > 0.0)
    }

    /// The army a marshal on a coast would take aboard (with enough transports).
    fn shippable(&self, s: &GameState, m: MarshalId) -> Kinds {
        s.commit_kinds(m, s.march_attackers(m))
    }

    /// For marshal `m` on a coast: the sea and landing worth more than his best land target.
    fn embark_plan(&self, s: &GameState, dist: &[u8], m: MarshalId) -> Option<(SeaId, LandingOpt)> {
        let mm = &s.marshals[m as usize];
        let t = mm.territory?;
        let k = self.shippable(s, m);
        if units::total(&k) < MIN_ARMY {
            return None;
        }
        // Don't strip a threatened territory.
        if crate::util::threat(s, t) as u32 > s.garrison(t) + 2 * units::total(&k) / 3 {
            return None;
        }
        let exclude: Vec<TerritoryId> = s.map.neighbours(t).to_vec();
        let (land, _) = self.march_value(s, t, k);
        let moves = s.rules.naval.ship_moves;
        let mut best: Option<(SeaId, LandingOpt)> = None;
        for &z in s.map.coast_seas(t) {
            if s.enemy_fleets_in(z, s.current) {
                continue;
            }
            let fleets = s.ships.iter().any(|x| x.owner == s.current && x.zone == z && x.kind == ShipKind::Fleet);
            if let Some(o) = self.best_landing(s, dist, &k, z, moves, false, &exclude, fleets) {
                if o.score > land + LANDING_MARGIN && best.is_none_or(|b| o.score > b.1.score) {
                    best = Some((z, o));
                }
            }
        }
        best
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
        let ok = |a: Action| legal.contains(&a).then_some(a);
        // Armies at sea.
        for m in s.marshals.iter().filter(|m| m.owner == me && m.aboard) {
            let ships = s.army_ships(m.id);
            let Some(&lead) = ships.first() else { continue };
            let sh = s.ship(lead)?;
            let z = sh.zone;
            let group = s.group_of(lead);
            let fleets = group.iter().any(|&i| s.ship(i).is_some_and(|x| x.kind == ShipKind::Fleet));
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
            let k = m.kinds();
            let opt = self.best_landing(s, &dist, &k, z, moves, !loaded_now, &[], fleets);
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
        // Embarking.
        for m in s.marshals.iter().filter(|m| m.owner == me && m.territory.is_some() && m.moves_left > 0) {
            let t = m.territory.unwrap();
            if s.map.coast_seas(t).is_empty() {
                continue;
            }
            let Some((z, _)) = self.embark_plan(s, &dist, m.id) else { continue };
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
