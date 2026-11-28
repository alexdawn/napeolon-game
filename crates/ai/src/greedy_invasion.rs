//! Multi-turn invasion plans for greedy on maps with seas (`invasions`, default on).
//!
//! Greedy judges each action by the board at the end of the current turn, so staging armies,
//! building transports, loading and escorting never paid on their own, and on an archipelago
//! nobody ever took an island. An `Invasion` is kept between turns (like the naval
//! commitments): a target region where we own nothing, and a staging sea next to one of our
//! coasts from which the target's coasts are within one turn's sailing. Each turn the plan works
//! out what the invasion still needs and greedy plays it:
//!
//! - **Force:** the landing is a chain of transport-sized assaults (each transport's armies fight
//!   to the end, and once the coast falls the rest reinforce it). The force is the number of
//!   transports `k` such that the chain wins with P >= `inv_launch_p` against the defenders plus
//!   expected growth, and leaves a beachhead of at least `inv_hold` times the largest enemy stack
//!   next to it (so it survives the counter-attack, and next turn our reinforcements can be placed
//!   there directly). The landing coast is re-chosen each turn among the target's coasts (the
//!   cheapest), so the defender must guard all of them.
//! - **Reinforce:** build transports in the staging sea until there are `k`, then an escort (one
//!   more fleet than the enemy fleets that can reach the sea, if any), then place armies on the
//!   port until the staging coasts hold the force. **Fortify:** move armies to the port.
//! - **Attack:** load once the force would win next turn; the turn after, sail and land in the
//!   same turn (no warning turn for the defender), all transports on one coast.
//! - **Hold:** while waiting, normal greedy play doesn't move, load or unload the plan's ships,
//!   and loaded transports in the plan aren't treated as stranded.
//! - **Abort:** the target can no longer be beaten from here, the needed force grew past twice
//!   the original cost, the plan made no progress for `inv_stuck` own turns or ran `inv_turns`
//!   own turns, or the staging coast is lost. An aborted target is not picked again for a while.
//!   With a home emergency (a territory threatened by much more than it holds), reinforcements go
//!   to normal play that turn and the plan waits.
//!
//! Done: the plan ends after its landing turn, and normal play (land borders now) takes over.
//!
//! **Waves** (`inv_waves`, default off): after the landing the plan goes on. Each turn it
//! places reinforcements on our weakest territory on the island, ferries spare port armies over
//! (the escort clears an enemy fleet out of the ferry sea when the odds allow), and brings empty
//! transports back, until every territory of ours on the island reaches safety `inv_safety`
//! (armies over land and amphibious threat plus the neighbours' next reinforcements, +1), the
//! beachhead is lost, or `inv_turns` own turns pass. Normal play then takes the rest of the
//! island.

use crate::greedy::{odds, GreedyAgent};
use crate::sea::SeaMap;
use engine::map::RegionId;
use engine::{Action, GameState, Phase, SeaId, ShipKind, TerritoryId};
use std::cell::RefCell;

/// Largest force (transports) a plan considers.
const KMAX: usize = 100;
/// Largest defending stack the chain table covers.
const DMAX: usize = 200;
/// Own turns an aborted target stays off the list.
const TABU_TURNS: u32 = 6;
/// At launch, the beachhead needs only this share of the planned hold: the force is at sea,
/// and turning back wastes it.
const LAUNCH_HOLD: f64 = 0.5;
/// Largest escort a plan builds.
const MAX_ESCORT: u32 = 4;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Invasion {
    pub region: RegionId,
    pub zone: SeaId,
    /// `GameState::turn` when the plan was made.
    pub since: u32,
    /// Readiness high-water mark and the turn it was set.
    pub best: f64,
    pub best_turn: u32,
    /// Remaining cost (reinforcement points) when the plan was made.
    pub start_cost: f64,
    /// Landing coast and sea fixed for the turn the landing started.
    pub landing: Option<(TerritoryId, SeaId, u32)>,
}

/// One landing option: coast `t` via sea `y`, needing `k` transports.
#[derive(Clone, Copy, Debug)]
struct Landing {
    t: TerritoryId,
    y: SeaId,
    k: u32,
    defenders: u32,
}

/// The plan's state this turn.
struct Status {
    plan: Invasion,
    /// Cheapest landing (against the defence expected when it happens).
    best: Landing,
    /// Cargo on our transports in the staging sea that can land this turn.
    ready_cargo: u32,
    /// Cargo loaded this turn (lands next turn).
    fresh_cargo: u32,
    /// Our transports in the staging sea, and the capacity they can still load this turn.
    transports: u32,
    room: u32,
    /// Spare armies (all but one) on our coasts of the staging sea.
    spare: u32,
    escort_need: u32,
    escort_have: u32,
    cost: f64,
    readiness: f64,
    /// A home territory threatened by much more than it holds: normal play reinforces.
    emergency: bool,
    /// The loaded force can't land: unload it on the port.
    retreat: bool,
    /// Waves phase (after the landing): the territory of ours on the island to reinforce and
    /// the sea to reach it by, and whether the island is safe (deliver what is aboard, then
    /// end).
    waves: Option<Wave>,
}

/// The waves phase's targets this turn.
#[derive(Clone, Copy, Debug)]
struct Wave {
    /// Our weakest territory on the island (placements go there).
    place: TerritoryId,
    /// Where a wave is ferried: territory and sea (the port's sea when there is none).
    ferry: (TerritoryId, SeaId),
    /// The island is safe (or the phase ran out): deliver what is aboard, then end.
    done: bool,
}

thread_local! {
    static CHAIN: RefCell<Option<(u32, Vec<(f64, f64)>)>> = const { RefCell::new(None) };
}

/// `(P(win), E[beachhead armies | win])` for `k` transports of `cap` armies landing one after
/// another on `d` defenders (each assault fights to the end; after the coast falls, the rest
/// land as reinforcements).
fn chain(cap: u32, k: u32, d: u32) -> (f64, f64) {
    if d == 0 {
        return (1.0, (cap * k) as f64);
    }
    if k == 0 || d as usize > DMAX || k as usize > KMAX {
        return (0.0, 0.0);
    }
    CHAIN.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_ref().is_none_or(|x| x.0 != cap) {
            // f[k][d] = (P(win), E[strength * 1{win}]).
            let w = DMAX + 1;
            let mut f = vec![(0.0, 0.0); (KMAX + 1) * w];
            for kk in 0..=KMAX {
                f[kk * w] = (1.0, (cap as usize * kk) as f64);
            }
            let dists: Vec<Vec<(u32, u32, f64)>> = (0..=DMAX as u32)
                .map(|j| {
                    if j == 0 {
                        vec![]
                    } else {
                        odds().outcome_distribution(cap, j)
                    }
                })
                .collect();
            for kk in 1..=KMAX {
                for j in 1..=DMAX {
                    let (mut p, mut st) = (0.0, 0.0);
                    for &(al, dl, pr) in &dists[j] {
                        if dl == 0 {
                            p += pr;
                            st += pr * (al as usize + cap as usize * (kk - 1)) as f64;
                        } else {
                            let (p2, s2) = f[(kk - 1) * w + dl as usize];
                            p += pr * p2;
                            st += pr * s2;
                        }
                    }
                    f[kk * w + j] = (p, st);
                }
            }
            *c = Some((cap, f));
        }
        let (p, st) = c.as_ref().unwrap().1[k as usize * (DMAX + 1) + d as usize];
        (p, if p > 0.0 { st / p } else { 0.0 })
    })
}

impl GreedyAgent {
    pub(crate) fn inv_on(&self, s: &GameState) -> bool {
        self.cfg.naval
            && self.cfg.invasions
            && s.map.has_seas()
            && !s.marshals_on()
            && !s.rules.forage.enabled
    }

    /// Armies the beachhead on `t` must keep to survive the counter-attack: `inv_hold` times the
    /// biggest enemy stack next to it plus its owner's next reinforcements, which come before
    /// ours. With `inv_hold_all`: `inv_hold` times all adjacent enemy stacks plus the largest
    /// next reinforcement among their owners, plus the amphibious threat.
    fn inv_hold(&self, s: &GameState, t: TerritoryId) -> f64 {
        let me = s.current;
        let biggest = s
            .map
            .neighbours(t)
            .iter()
            .filter(|&&n| s.owner[n as usize] != me)
            .map(|&n| s.armies[n as usize].saturating_sub(1) + s.reinforcement(s.owner[n as usize]))
            .max()
            .unwrap_or(0);
        if !self.cfg.inv_hold_all {
            return (self.cfg.inv_hold * biggest as f64).max(2.0);
        }
        // Every adjacent enemy stack (they may all attack), the largest of their owners' next
        // reinforcements, and the amphibious threat from enemy transports in reach.
        let land: u32 = s
            .map
            .neighbours(t)
            .iter()
            .filter(|&&n| s.owner[n as usize] != me)
            .map(|&n| s.armies[n as usize].saturating_sub(1))
            .sum();
        let income = s
            .map
            .neighbours(t)
            .iter()
            .filter(|&&n| s.owner[n as usize] != me)
            .map(|&n| s.reinforcement(s.owner[n as usize]))
            .max()
            .unwrap_or(0);
        let amph = SeaMap::new(s).map_or(0.0, |sea| sea.threat_to(s, t, me));
        (self.cfg.inv_hold * (land + income) as f64 + amph).max(2.0)
    }

    /// Fewest transports whose chain landing on `def` defenders meets the plan's standard.
    fn inv_k(&self, s: &GameState, def: u32, hold: f64) -> Option<u32> {
        let cap = s.rules.naval.transport_capacity;
        (1..=KMAX as u32).find(|&k| {
            let (p, st) = chain(cap, k, def);
            p >= self.cfg.inv_launch_p && st >= hold
        })
    }

    /// Does the landing force `cargo` (in transport loads) meet the standard against `t` now
    /// (plus `growth` defenders)?
    fn inv_force_ok(&self, s: &GameState, t: TerritoryId, cargo: u32, growth: u32) -> bool {
        self.inv_force_ok_h(s, t, cargo, growth, 1.0)
    }

    /// `inv_force_ok` with the hold requirement scaled by `hold`.
    fn inv_force_ok_h(
        &self,
        s: &GameState,
        t: TerritoryId,
        cargo: u32,
        growth: u32,
        hold: f64,
    ) -> bool {
        let cap = s.rules.naval.transport_capacity;
        // Full loads only: a part-loaded transport adds little to a chain of assaults.
        let k = cargo / cap;
        let (p, st) = chain(cap, k, s.armies[t as usize] + growth);
        p >= self.cfg.inv_launch_p && st >= hold * self.inv_hold(s, t)
    }

    /// Landing options in `region` from sea `zone` (one turn's sailing), cheapest first.
    fn inv_landings(
        &self,
        s: &GameState,
        sea: &SeaMap,
        region: RegionId,
        zone: SeaId,
        growth: u32,
    ) -> Vec<Landing> {
        let me = s.current;
        let mut out = Vec::new();
        for &t in s.map.region_members(region) {
            // Enemy coasts we can't reach by land.
            if s.owner[t as usize] == me
                || s.map
                    .neighbours(t)
                    .iter()
                    .any(|&n| s.owner[n as usize] == me)
            {
                continue;
            }
            let Some(&y) = s
                .map
                .coast_seas(t)
                .iter()
                .filter(|&&y| sea.d(zone, y) <= sea.moves)
                .min_by_key(|&&y| (s.enemy_fleets_in(y, me), sea.d(zone, y)))
            else {
                continue;
            };
            let def = s.armies[t as usize] + growth;
            if let Some(k) = self.inv_k(s, def, self.inv_hold(s, t)) {
                out.push(Landing {
                    t,
                    y,
                    k,
                    defenders: def,
                });
            }
        }
        out.sort_by_key(|l| (l.k, l.defenders, l.t));
        out
    }

    /// Transports the force needs: the load standard (`inv_load_ok`) for full loads. Landing
    /// options are with no growth.
    fn inv_force_k(&self, s: &GameState, opts: &[Landing]) -> Option<u32> {
        let growth = self.cfg.defender_growth.round() as u32;
        let first = opts.first()?;
        let income = s.reinforcement(s.owner[first.t as usize]);
        let k1 = self.inv_k(
            s,
            s.armies[first.t as usize] + growth + income,
            self.inv_hold(s, first.t),
        );
        let k2 = opts
            .get(1)
            .and_then(|l| self.inv_k(s, s.armies[l.t as usize] + growth, self.inv_hold(s, l.t)));
        match (k1, k2) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Our coast of `zone` holding the most armies (the port).
    fn inv_port(&self, s: &GameState, zone: SeaId) -> Option<TerritoryId> {
        let me = s.current;
        s.map
            .sea_coasts(zone)
            .iter()
            .copied()
            .filter(|&t| s.owner[t as usize] == me)
            .max_by_key(|&t| (s.armies[t as usize], std::cmp::Reverse(t)))
    }

    /// Expected enemy armies against `t` (land neighbours plus amphibious).
    fn inv_threat(&self, s: &GameState, sea: &SeaMap, t: TerritoryId) -> f64 {
        crate::util::threat(s, t) as f64 + sea.threat_to(s, t, s.current)
    }

    /// The plan's state for `plan` this turn, or `None` if it should be dropped.
    fn inv_status(&self, s: &GameState, sea: &SeaMap, plan: &Invasion) -> Option<Status> {
        let me = s.current;
        let np = s.num_players as u32;
        let cap = s.rules.naval.transport_capacity;
        let zone = plan.zone;
        // Any reason to end the plan. While the force is aboard in the staging sea, ending it
        // would leave loaded transports to normal play, so the plan retreats instead: it
        // unloads them on the port, and ends once they are empty.
        let landing_now = plan.landing.filter(|l| l.2 == s.turn);
        let port = self.inv_port(s, zone)?;
        if let Some((_, _, turn)) = plan.landing.filter(|l| l.2 < s.turn && self.cfg.inv_waves) {
            return self.inv_wave_status(s, sea, plan, port, turn);
        }
        let aboard = s.ships.iter().any(|sh| {
            sh.owner == me && sh.zone == zone && sh.kind == ShipKind::Transport && sh.cargo > 0
        });
        // The plan ends after its landing turn, whatever the result.
        let mut end = plan.landing.is_some_and(|l| l.2 < s.turn);
        end |= s.turn.saturating_sub(plan.since) > self.cfg.inv_turns * np
            || s.turn.saturating_sub(plan.best_turn) > self.cfg.inv_stuck * np;
        let opts: Vec<Landing> = self
            .inv_landings(s, sea, plan.region, zone, 0)
            .into_iter()
            .filter(|l| !s.enemy_fleets_in(l.y, me))
            .collect();
        let force = self.inv_force_k(s, &opts);
        let best = match (opts.first().zip(force), landing_now) {
            (Some((l, k)), _) => Landing { k, ..*l },
            (None, Some((t, y, _))) => Landing {
                t,
                y,
                k: 1,
                defenders: 0,
            },
            (None, None) => {
                end = true;
                Landing {
                    t: port,
                    y: zone,
                    k: 1,
                    defenders: 0,
                }
            }
        };
        if end && !aboard {
            return None;
        }
        let mut st = Status {
            plan: plan.clone(),
            best,
            ready_cargo: 0,
            fresh_cargo: 0,
            transports: 0,
            room: 0,
            spare: s
                .map
                .sea_coasts(zone)
                .iter()
                .filter(|&&t| s.owner[t as usize] == me)
                .map(|&t| s.armies[t as usize].saturating_sub(1))
                .sum(),
            escort_need: 0,
            escort_have: sea.fleets(me, zone),
            cost: 0.0,
            readiness: 0.0,
            emergency: false,
            retreat: false,
            waves: None,
        };
        for sh in s
            .ships
            .iter()
            .filter(|sh| sh.owner == me && sh.zone == zone && sh.kind == ShipKind::Transport)
        {
            st.transports += 1;
            if sh.loaded_turn == s.turn {
                st.fresh_cargo += sh.cargo;
            } else {
                st.ready_cargo += sh.cargo;
            }
            if !sh.moved {
                st.room += cap - sh.cargo;
            }
        }
        st.escort_need = escort_need(s, sea, me, zone);
        let need_armies = (cap * best.k).saturating_sub(st.ready_cargo + st.fresh_cargo + st.spare);
        let need_t = best.k.saturating_sub(st.transports);
        let need_f = st.escort_need.saturating_sub(st.escort_have);
        st.cost = need_armies as f64
            + (need_t * s.ship_cost(ShipKind::Transport)) as f64
            + (need_f * s.ship_cost(ShipKind::Fleet)) as f64;
        end |= st.cost
            > (2.0 * plan.start_cost).max(plan.start_cost + 2.0 * s.reinforcement(me) as f64);
        // Escort sunk and the sea now closed to us.
        end |= need_f > 0 && s.enemy_fleets_in(zone, me);
        // A landing under way always finishes this turn.
        end &= landing_now.is_none();
        if end && !aboard {
            return None;
        }
        st.retreat = end;
        // Loaded but unable to land now (the target was reinforced past the force): bring the
        // armies back ashore rather than leave them at sea.
        if st.ready_cargo > 0 && landing_now.is_none() && !st.retreat {
            st.retreat = !self
                .inv_landings(s, sea, plan.region, zone, 0)
                .iter()
                .any(|l| {
                    !s.enemy_fleets_in(l.y, me)
                        && self.inv_force_ok_h(s, l.t, st.ready_cargo, 0, LAUNCH_HOLD)
                });
        }
        let have = (st.ready_cargo + st.fresh_cargo + st.spare.min(st.room)) as f64;
        st.readiness = ((have / (cap * best.k) as f64).min(1.0)
            + (st.transports as f64 / best.k as f64).min(1.0)
            + if st.escort_need == 0 {
                1.0
            } else {
                (st.escort_have as f64 / st.escort_need as f64).min(1.0)
            })
            / 3.0;
        st.emergency = s.owned_by(me).any(|t| {
            let a = s.armies[t as usize] as f64;
            self.inv_threat(s, sea, t) >= 1.5 * a + 3.0
        });
        Some(st)
    }

    /// Safety of our territory `t`: armies / (adjacent enemy armies + amphibious threat + the
    /// largest next reinforcement of an adjacent enemy + 1); `None` with no threat at all.
    fn inv_safety_of(&self, s: &GameState, sea: &SeaMap, t: TerritoryId) -> Option<f64> {
        let me = s.current;
        let income = s
            .map
            .neighbours(t)
            .iter()
            .filter(|&&n| s.owner[n as usize] != me)
            .map(|&n| s.reinforcement(s.owner[n as usize]))
            .max()
            .unwrap_or(0) as f64;
        let thr = self.inv_threat(s, sea, t);
        (thr + income > 0.0).then(|| s.armies[t as usize] as f64 / (thr + income + 1.0))
    }

    /// The plan's state in the waves phase (after its landing turn `landed`).
    fn inv_wave_status(&self, s: &GameState, sea: &SeaMap, plan: &Invasion, port: TerritoryId, landed: u32) -> Option<Status> {
        let me = s.current;
        let np = s.num_players as u32;
        let cap = s.rules.naval.transport_capacity;
        let zone = plan.zone;
        let owned: Vec<TerritoryId> = s
            .map
            .region_members(plan.region)
            .iter()
            .copied()
            .filter(|&t| s.owner[t as usize] == me)
            .collect();
        let safety = |t| self.inv_safety_of(s, sea, t).unwrap_or(f64::INFINITY);
        // The weakest of ours on the island: placements go there directly.
        let weakest = owned
            .iter()
            .map(|&t| (t, safety(t)))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        // Where a wave can be ferried: the weakest territory with a coast in sailing range,
        // preferring seas free of enemy fleets (a blocked one may be cleared by the escort).
        let ferry = owned
            .iter()
            .flat_map(|&t| {
                s.map
                    .coast_seas(t)
                    .iter()
                    .copied()
                    .filter(|&y| sea.d(zone, y) <= sea.moves)
                    .map(move |y| (t, y))
            })
            .min_by(|a, b| {
                (s.enemy_fleets_in(a.1, me), safety(a.0), sea.d(zone, a.1), a.0)
                    .partial_cmp(&(s.enemy_fleets_in(b.1, me), safety(b.0), sea.d(zone, b.1), b.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        let done = weakest.is_none_or(|w| w.1 >= self.cfg.inv_safety)
            || s.turn.saturating_sub(landed) > self.cfg.inv_turns * np;
        let aboard = s
            .ships
            .iter()
            .any(|sh| sh.owner == me && sh.kind == ShipKind::Transport && sh.cargo > 0);
        if done && !aboard {
            return None;
        }
        let place = weakest.map_or(port, |w| w.0);
        let (ft, fy) = ferry.unwrap_or((place, zone));
        let mut st = Status {
            plan: plan.clone(),
            best: Landing { t: port, y: zone, k: 0, defenders: 0 },
            ready_cargo: 0,
            fresh_cargo: 0,
            transports: 0,
            room: 0,
            spare: 0,
            escort_need: 0,
            escort_have: sea.fleets(me, zone),
            cost: 0.0,
            readiness: 0.0,
            emergency: false,
            retreat: aboard && ferry.is_none_or(|f| !wave_sea_open(s, sea, me, zone, f.1)),
            waves: Some(Wave { place, ferry: (ft, fy), done }),
        };
        for sh in s.ships.iter().filter(|sh| sh.owner == me && sh.zone == zone && sh.kind == ShipKind::Transport) {
            st.transports += 1;
            if sh.loaded_turn == s.turn {
                st.fresh_cargo += sh.cargo;
            } else {
                st.ready_cargo += sh.cargo;
            }
            if !sh.moved {
                st.room += cap - sh.cargo;
            }
        }
        st.emergency = s.owned_by(me).any(|t| s.map.region_of(t) != plan.region && self.inv_threat(s, sea, t) >= 1.5 * s.armies[t as usize] as f64 + 3.0);
        Some(st)
    }

    /// The waves phase's action now.
    fn inv_wave_action(&self, s: &GameState, st: &Status, legal: &[Action], w: Wave) -> Option<Action> {
        let me = s.current;
        let cap = s.rules.naval.transport_capacity;
        let zone = st.plan.zone;
        let port = self.inv_port(s, zone)?;
        let legal_has = |a: &Action| legal.contains(a);
        let sea = SeaMap::new(s)?;
        let (ft, fy) = w.ferry;
        // Next sea toward `to`; transports avoid enemy fleets, fleets may enter `to` to fight.
        let next_hop = |from: SeaId, to: SeaId, fight: bool| {
            s.map
                .sea_neighbours(from)
                .iter()
                .copied()
                .filter(|&n| sea.d(n, to) < sea.d(from, to) && (!s.enemy_fleets_in(n, me) || (fight && n == to)))
                .min()
        };
        let try_a = |a: Action| legal_has(&a).then_some(a);
        match s.phase {
            Phase::Reinforce | Phase::PlaceAfterTrade if !w.done && !st.emergency => legal
                .iter()
                .filter(|a| matches!(a, Action::Place { territory, .. } if *territory == w.place))
                .max_by_key(|a| if let Action::Place { count, .. } = a { *count } else { 0 })
                .copied(),
            Phase::Attack => {
                // Clear the ferry sea with the escort, one fleet at a time, while the odds hold.
                if !st.retreat && s.enemy_fleets_in(fy, me) && wave_sea_open(s, &sea, me, zone, fy) {
                    for sh in s.ships.iter().filter(|sh| sh.owner == me && sh.kind == ShipKind::Fleet && sh.zone == zone && sh.moves_left > 0) {
                        if let Some(a) = next_hop(sh.zone, fy, true).and_then(|n| try_a(Action::MoveShip { ship: sh.id, to: n })) {
                            return Some(a);
                        }
                    }
                }
                // Deliver what is aboard: unload on the island (or, when the sea is shut, on
                // the port), sailing there first.
                let ready = |sh: &&engine::Ship| sh.owner == me && sh.kind == ShipKind::Transport && sh.cargo > 0 && sh.loaded_turn != s.turn;
                let (dest_t, dest_y) = if st.retreat { (port, zone) } else { (ft, fy) };
                for sh in s.ships.iter().filter(ready) {
                    if sh.zone == dest_y {
                        if let Some(a) = try_a(Action::Unload { ship: sh.id, to: dest_t }) {
                            return Some(a);
                        }
                    } else if sh.moves_left > 0 && sea.d(sh.zone, dest_y) <= sh.moves_left {
                        if let Some(a) = next_hop(sh.zone, dest_y, false).and_then(|n| try_a(Action::MoveShip { ship: sh.id, to: n })) {
                            return Some(a);
                        }
                    }
                }
                if !w.done && !st.retreat {
                    // Load the next wave from the port's coasts (keeping a reserve against
                    // their own threat).
                    if let Some(sh) = s.ships.iter().find(|sh| sh.owner == me && sh.zone == zone && sh.kind == ShipKind::Transport && !sh.moved && sh.cargo < cap) {
                        let best = s
                            .map
                            .sea_coasts(zone)
                            .iter()
                            .copied()
                            .filter(|&t| s.owner[t as usize] == me)
                            .map(|t| (t, s.armies[t as usize].saturating_sub(1).saturating_sub(self.inv_threat(s, &sea, t).ceil() as u32)))
                            .filter(|x| x.1 > 0)
                            .max_by_key(|x| (x.1, std::cmp::Reverse(x.0)));
                        if let Some((from, spare)) = best {
                            if let Some(a) = try_a(Action::Load { ship: sh.id, from, count: (cap - sh.cargo).min(spare) }) {
                                return Some(a);
                            }
                        }
                    }
                }
                // Bring empty transports back to the staging sea.
                for sh in s.ships.iter().filter(|sh| sh.owner == me && sh.kind == ShipKind::Transport && sh.cargo == 0 && sh.zone != zone && sh.moves_left > 0) {
                    if let Some(a) = next_hop(sh.zone, zone, false).and_then(|n| try_a(Action::MoveShip { ship: sh.id, to: n })) {
                        return Some(a);
                    }
                }
                None
            }
            Phase::Fortify if !w.done && !st.emergency => {
                let comp = s.owned_components(me);
                let (from, count) = s
                    .owned_by(me)
                    .filter(|&t| t != port && comp[t as usize] == comp[port as usize] && !s.map.is_coast(t, zone))
                    .map(|t| (t, s.armies[t as usize].saturating_sub(1).saturating_sub(self.inv_threat(s, &sea, t).ceil() as u32)))
                    .filter(|x| x.1 > 0)
                    .max_by_key(|x| (x.1, std::cmp::Reverse(x.0)))?;
                let a = Action::Fortify { from, to: port, count };
                s.check(&a).ok()?;
                Some(a)
            }
            _ => None,
        }
    }

    /// The best new plan, if any is worth starting.
    fn inv_select(&self, s: &GameState, sea: &SeaMap) -> Option<Invasion> {
        let me = s.current;
        let cap = s.rules.naval.transport_capacity;
        let income = s.reinforcement(me) as f64;
        let comp = s.owned_components(me);
        let mut best: Option<(f64, Invasion)> = None;
        for zone in 0..s.map.num_seas() as SeaId {
            let Some(port) = self.inv_port(s, zone) else {
                continue;
            };
            if s.enemy_fleets_in(zone, me) {
                continue;
            }
            // Armies that could gather at the port (half of the spare in its component).
            let gather: u32 = s
                .owned_by(me)
                .filter(|&t| comp[t as usize] == comp[port as usize])
                .map(|t| s.armies[t as usize].saturating_sub(1))
                .sum::<u32>()
                / 2;
            let transports = s
                .ships
                .iter()
                .filter(|sh| sh.owner == me && sh.zone == zone && sh.kind == ShipKind::Transport)
                .count() as u32;
            let escort_short = escort_need(s, sea, me, zone).saturating_sub(sea.fleets(me, zone));
            for region in 0..s.map.num_regions() as RegionId {
                let members = s.map.region_members(region);
                if self
                    .inv_tabu
                    .iter()
                    .any(|&(r, z, until)| r == region && z == zone && s.turn < until)
                {
                    continue;
                }
                let opts: Vec<Landing> = self
                    .inv_landings(s, sea, region, zone, 0)
                    .into_iter()
                    .filter(|l| !s.enemy_fleets_in(l.y, me))
                    .collect();
                let (Some(l), Some(k)) = (opts.first().copied(), self.inv_force_k(s, &opts)) else {
                    continue;
                };
                let l = Landing { k, ..l };
                let cost = (cap * l.k).saturating_sub(gather) as f64
                    + (l.k.saturating_sub(transports) * s.ship_cost(ShipKind::Transport)) as f64
                    + (escort_short * s.ship_cost(ShipKind::Fleet)) as f64;
                if cost > self.cfg.inv_max_turns * income {
                    continue;
                }
                let value = s.map.region_bonus(region) as f64 + members.len() as f64 / 3.0;
                let ratio = value / (cost + l.defenders as f64 + 1.0);
                if best.as_ref().is_none_or(|b| ratio > b.0) {
                    let plan = Invasion {
                        region,
                        zone,
                        since: s.turn,
                        best: 0.0,
                        best_turn: s.turn,
                        start_cost: cost,
                        landing: None,
                    };
                    best = Some((ratio, plan));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The plan in force now: the stored one if still valid, else a new one (made only at the
    /// start of a turn, in the reinforce phase).
    fn inv_current(&self, s: &GameState) -> Option<Status> {
        if !self.inv_on(s) {
            return None;
        }
        let sea = SeaMap::new(s)?;
        if let Some(p) = &self.invasion {
            // Invalid: no plan for this decision; `update_invasion` drops it (and tabus it).
            return self.inv_status(s, &sea, p);
        }
        if !matches!(s.phase, Phase::Reinforce) {
            return None;
        }
        let p = self.inv_select(s, &sea)?;
        self.inv_status(s, &sea, &p)
    }

    /// Would `cargo` armies loaded now still win next turn, after the defender sees them? It
    /// can reinforce one coast with a turn's income: the force must beat the second-cheapest
    /// coast (grown by `defender_growth`), or the cheapest after that reinforcement.
    fn inv_load_ok(&self, s: &GameState, st: &Status, cargo: u32) -> bool {
        let Some(sea) = SeaMap::new(s) else {
            return false;
        };
        let growth = self.cfg.defender_growth.round() as u32;
        let opts: Vec<Landing> = self
            .inv_landings(s, &sea, st.plan.region, st.plan.zone, 0)
            .into_iter()
            .filter(|l| !s.enemy_fleets_in(l.y, s.current))
            .collect();
        let Some(first) = opts.first() else {
            return false;
        };
        let income = s.reinforcement(s.owner[first.t as usize]);
        opts.get(1)
            .is_some_and(|l| self.inv_force_ok(s, l.t, cargo, growth))
            || self.inv_force_ok(s, first.t, cargo, growth + income)
    }

    /// The landing to make this turn, if the ready force meets the standard now: the stored
    /// landing once started, else the cheapest coast whose sea is free of enemy fleets.
    fn inv_launch(&self, s: &GameState, st: &Status) -> Option<(TerritoryId, SeaId)> {
        if let Some((t, y, turn)) = st.plan.landing {
            if turn == s.turn {
                return Some((t, y));
            }
        }
        if st.ready_cargo == 0 {
            return None;
        }
        let sea = SeaMap::new(s)?;
        self.inv_landings(s, &sea, st.plan.region, st.plan.zone, 0)
            .into_iter()
            .filter(|l| !s.enemy_fleets_in(l.y, s.current))
            .find(|l| self.inv_force_ok_h(s, l.t, st.ready_cargo, 0, LAUNCH_HOLD))
            .map(|l| (l.t, l.y))
    }

    /// The invasion's action now, if it has one (`None`: normal play, minus `inv_blocks`).
    fn inv_action(&self, s: &GameState, st: &Status, legal: &[Action]) -> Option<Action> {
        let me = s.current;
        let cap = s.rules.naval.transport_capacity;
        let zone = st.plan.zone;
        let port = self.inv_port(s, zone)?;
        let legal_has = |a: &Action| legal.contains(a);
        let need_armies =
            (cap * st.best.k).saturating_sub(st.ready_cargo + st.fresh_cargo + st.spare);
        if let Some(w) = st.waves {
            return self.inv_wave_action(s, st, legal, w);
        }
        if st.retreat && s.phase != Phase::Attack {
            return None;
        }
        match s.phase {
            Phase::Reinforce | Phase::PlaceAfterTrade if !st.emergency => {
                // Armies first (they hold the port meanwhile), then the escort, then the
                // transports last, so they wait at sea as little as possible.
                let build = |kind| Action::Build {
                    zone,
                    ship_kind: kind,
                };
                if need_armies > 0 {
                    return legal
                        .iter()
                        .filter(
                            |a| matches!(a, Action::Place { territory, .. } if *territory == port),
                        )
                        .max_by_key(|a| {
                            if let Action::Place { count, .. } = a {
                                *count
                            } else {
                                0
                            }
                        })
                        .copied();
                }
                if st.escort_need > st.escort_have && legal_has(&build(ShipKind::Fleet)) {
                    return Some(build(ShipKind::Fleet));
                }
                if st.best.k > st.transports && legal_has(&build(ShipKind::Transport)) {
                    return Some(build(ShipKind::Transport));
                }
                None
            }
            Phase::Attack if st.retreat => s
                .ships
                .iter()
                .find(|sh| {
                    sh.owner == me
                        && sh.zone == zone
                        && sh.kind == ShipKind::Transport
                        && sh.cargo > 0
                        && sh.loaded_turn != s.turn
                })
                .map(|sh| Action::Unload {
                    ship: sh.id,
                    to: port,
                })
                .filter(|a| legal_has(a)),
            Phase::Attack => {
                if let Some((t, y)) = self.inv_launch(s, st) {
                    let sea = SeaMap::new(s)?;
                    // Land from transports already on the landing sea, then sail the rest there.
                    let ready = |sh: &&engine::Ship| {
                        sh.owner == me
                            && sh.kind == ShipKind::Transport
                            && sh.cargo > 0
                            && sh.loaded_turn != s.turn
                    };
                    if let Some(sh) = s.ships.iter().filter(ready).find(|sh| sh.zone == y) {
                        let a = Action::Unload { ship: sh.id, to: t };
                        if legal_has(&a) {
                            return Some(a);
                        }
                    }
                    for sh in s
                        .ships
                        .iter()
                        .filter(ready)
                        .filter(|sh| sh.zone != y && sh.moves_left > 0)
                    {
                        let here = sea.d(sh.zone, y);
                        if here > sh.moves_left || (sh.zone != zone && st.plan.landing.is_none()) {
                            continue;
                        }
                        if let Some(&n) = s
                            .map
                            .sea_neighbours(sh.zone)
                            .iter()
                            .filter(|&&n| sea.d(n, y) < here && !s.enemy_fleets_in(n, me))
                            .min()
                        {
                            let a = Action::MoveShip { ship: sh.id, to: n };
                            if legal_has(&a) {
                                return Some(a);
                            }
                        }
                    }
                    return None;
                }
                // Load once the whole force would win next turn, with the escort in place.
                if st.escort_have < st.escort_need || st.room == 0 || st.spare == 0 {
                    return None;
                }
                let total = st.ready_cargo + st.fresh_cargo + st.spare.min(st.room);
                if !self.inv_load_ok(s, st, total) {
                    return None;
                }
                let from = s
                    .map
                    .sea_coasts(zone)
                    .iter()
                    .copied()
                    .filter(|&t| s.owner[t as usize] == me && s.armies[t as usize] >= 2)
                    .max_by_key(|&t| (s.armies[t as usize], std::cmp::Reverse(t)))?;
                let sh = s.ships.iter().find(|sh| {
                    sh.owner == me
                        && sh.zone == zone
                        && sh.kind == ShipKind::Transport
                        && !sh.moved
                        && sh.cargo < cap
                })?;
                let a = Action::Load {
                    ship: sh.id,
                    from,
                    count: (cap - sh.cargo).min(s.armies[from as usize].saturating_sub(1)),
                };
                legal_has(&a).then_some(a)
            }
            Phase::Fortify if !st.emergency && need_armies > 0 => {
                let sea = SeaMap::new(s)?;
                let comp = s.owned_components(me);
                let (from, count) = s
                    .owned_by(me)
                    .filter(|&t| {
                        t != port
                            && comp[t as usize] == comp[port as usize]
                            && !s.map.is_coast(t, zone)
                    })
                    .map(|t| {
                        let reserve = self.inv_threat(s, &sea, t).ceil() as u32;
                        (t, s.armies[t as usize].saturating_sub(1).saturating_sub(reserve))
                    })
                    .filter(|x| x.1 > 0)
                    .max_by_key(|x| (x.1, std::cmp::Reverse(x.0)))?;
                let a = Action::Fortify {
                    from,
                    to: port,
                    count,
                };
                s.check(&a).ok()?;
                Some(a)
            }
            _ => None,
        }
    }

    /// Normal play leaves the plan's ships alone: transports in the staging sea (or carrying
    /// the force), and fleets there up to the escort it needs.
    fn inv_blocks(&self, s: &GameState, st: &Status, a: &Action) -> bool {
        let me = s.current;
        let ship = match *a {
            Action::MoveShip { ship, .. }
            | Action::Load { ship, .. }
            | Action::Unload { ship, .. } => ship,
            _ => return false,
        };
        let Some(sh) = s.ship(ship).filter(|sh| sh.owner == me) else {
            return false;
        };
        match sh.kind {
            // In the waves phase every transport is the plan's.
            ShipKind::Transport if st.waves.is_some() => true,
            ShipKind::Transport => {
                sh.zone == st.plan.zone
                    || (st.plan.landing.is_some_and(|l| l.2 == s.turn) && sh.cargo > 0)
            }
            ShipKind::Fleet => {
                sh.zone == st.plan.zone
                    && st.escort_have <= st.escort_need
                    && matches!(a, Action::MoveShip { .. })
            }
        }
    }

    /// The invasion's say in this decision: the plan in force, and the action it plays (none
    /// while a card trade is due, which comes first).
    pub(crate) fn inv_override(
        &self,
        s: &GameState,
        legal: &[Action],
    ) -> Option<(InvasionStatus, Option<Action>)> {
        let st = self.inv_current(s)?;
        let trade_due = matches!(s.phase, Phase::Reinforce | Phase::ForcedTrade)
            && crate::util::best_trade(s, legal).is_some();
        let a = if trade_due {
            None
        } else {
            self.inv_action(s, &st, legal)
        };
        Some((InvasionStatus(st), a))
    }

    /// Actions normal play may not take with invasions on: loading and building transports
    /// (plans are the only invasions; one-turn transport play wasted what plans left behind),
    /// and anything with the plan's ships.
    pub(crate) fn inv_blocked(
        &self,
        s: &GameState,
        st: Option<&InvasionStatus>,
        a: &Action,
    ) -> bool {
        let transport_play = matches!(
            a,
            Action::Load { .. }
                | Action::Build {
                    ship_kind: ShipKind::Transport,
                    ..
                }
        );
        (transport_play && (self.cfg.inv_exclusive || st.is_some()))
            || st.is_some_and(|st| self.inv_blocks(s, &st.0, a))
    }

    /// Remember the plan after choosing `chosen` in `s` (before it is applied).
    pub(crate) fn update_invasion(&mut self, s: &GameState, legal: &[Action], chosen: &Action) {
        if !self.inv_on(s) {
            return;
        }
        let np = s.num_players as u32;
        // A stored plan that is no longer valid: aborted (unless done) and put on the tabu list.
        if let (Some(old), Some(sea)) = (&self.invasion, SeaMap::new(s)) {
            if self.inv_status(s, &sea, old).is_none() {
                let old = self.invasion.take().unwrap();
                if old.landing.is_none() {
                    self.inv_tabu.retain(|x| s.turn < x.2);
                    self.inv_tabu
                        .push((old.region, old.zone, s.turn + TABU_TURNS * np));
                }
            }
        }
        match self.inv_override(s, legal) {
            Some((InvasionStatus(st), a)) => {
                let mut plan = st.plan.clone();
                if st.readiness > plan.best + 0.01 {
                    plan.best = st.readiness;
                    plan.best_turn = s.turn;
                }
                if s.phase == Phase::Attack
                    && st.waves.is_none()
                    && a.as_ref() == Some(chosen)
                    && matches!(chosen, Action::MoveShip { .. } | Action::Unload { .. })
                {
                    if let Some((t, y)) = self.inv_launch(s, &st) {
                        plan.landing = Some((t, y, s.turn));
                        plan.best_turn = s.turn;
                    }
                }
                self.invasion = Some(plan);
            }
            None => {
                if let Some(old) = self.invasion.take() {
                    if old.landing.is_none() {
                        self.inv_tabu.retain(|x| s.turn < x.2);
                        self.inv_tabu
                            .push((old.region, old.zone, s.turn + TABU_TURNS * np));
                    }
                }
            }
        }
    }
}

/// Escort for loaded transports waiting in `zone`: the fewest fleets that the strongest
/// single enemy's fleets in reach (entering one after another) clear with P <= 0.3, capped at
/// `MAX_ESCORT` (beyond that the plan's cost rules decide).
fn escort_need(s: &GameState, sea: &SeaMap, me: engine::PlayerId, zone: SeaId) -> u32 {
    let e = sea.strongest_enemy_fleets_reaching(me, zone);
    (0..MAX_ESCORT)
        .find(|&f| crate::sea::chain_clear(s, e, f) <= 0.3)
        .unwrap_or(MAX_ESCORT)
}

/// Can a wave reach sea `y` from `zone`: free of enemy fleets, or our fleets in `zone` clear
/// them (entering one at a time) with P >= 0.6.
fn wave_sea_open(s: &GameState, sea: &SeaMap, me: engine::PlayerId, zone: SeaId, y: SeaId) -> bool {
    if !s.enemy_fleets_in(y, me) {
        return true;
    }
    let theirs: u32 = (0..s.num_players).filter(|&q| q != me).map(|q| sea.fleets(q, y)).sum();
    crate::sea::chain_clear(s, sea.fleets(me, zone), theirs) >= 0.6
}

/// The plan's state for one decision (opaque outside this module).
pub(crate) struct InvasionStatus(Status);

#[cfg(test)]
mod chain_tests {
    use super::chain;
    use engine::Dice;

    #[test]
    fn chain_matches_simulation() {
        let mut dice = engine::RngDice::for_game(3);
        for &(k, d) in &[(1u32, 1u32), (2, 2), (4, 3), (4, 5), (6, 4), (8, 8)] {
            let n = 20_000;
            let (mut wins, mut strength) = (0u32, 0u64);
            for _ in 0..n {
                let mut def = d;
                let mut left = 0;
                for i in 0..k {
                    if def == 0 {
                        left += 2;
                        continue;
                    }
                    let (al, dl, _) = dice.blitz(2, def);
                    def -= dl;
                    if def == 0 {
                        left = 2 - al;
                        let _ = i;
                    }
                }
                if def == 0 {
                    wins += 1;
                    strength += left as u64;
                }
            }
            let (p, st) = chain(2, k, d);
            let sp = wins as f64 / n as f64;
            let ss = strength as f64 / wins.max(1) as f64;
            assert!((sp - p).abs() < 0.015, "k {k} d {d}: {p} vs {sp}");
            assert!(
                wins < 100 || (ss - st).abs() < 0.15,
                "k {k} d {d}: strength {st} vs {ss}"
            );
        }
    }
}

#[cfg(test)]
mod debug_waves {
    use crate::greedy::{GreedyAgent, GreedyConfig};
    use crate::{ActContext, Agent};
    use engine::{GameState, Map, RngDice, RulesConfig};
    use std::sync::Arc;

    #[test]
    #[ignore]
    fn trace_waves() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/archipelago-8x5-1.json");
        let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
        let rules: RulesConfig = serde_json::from_str(r#"{"setup":"deal_regions"}"#).unwrap();
        let mut counts = std::collections::BTreeMap::new();
        for seed in 0..4 {
            let mut agents: Vec<GreedyAgent> = (0..4).map(|_| GreedyAgent::new(GreedyConfig { inv_waves: true, ..GreedyConfig::default() })).collect();
            let mut s = GameState::new(map.clone(), Arc::new(rules.clone()), 4, seed);
            for (i, a) in agents.iter_mut().enumerate() {
                a.new_game(i as u8, &s, seed);
            }
            let mut dice = RngDice::for_game(seed);
            while !s.is_over() && s.turn < 200 {
                let legal = s.legal_actions();
                let p = s.current as usize;
                if let Some(plan) = agents[p].invasion.clone() {
                    if let Some((lt, _, turn)) = plan.landing.filter(|l| l.2 < s.turn) {
                        if agents[p].inv_override(&s, &legal).is_none() {
                            let me = s.current;
                            let owned: Vec<u16> = s.map.region_members(plan.region).iter().copied().filter(|&t| s.owner[t as usize] == me).collect();
                            let sea = crate::sea::SeaMap::new(&s).unwrap();
                            let saf: Vec<Option<f64>> = owned.iter().map(|&t| agents[p].inv_safety_of(&s, &sea, t)).collect();
                            let key = if owned.is_empty() { "ended: lost" } else if saf.iter().all(|x| x.is_none_or(|v| v >= 1.0)) { "ended: safe" } else { "ended: other" };
                            *counts.entry(key.to_string()).or_insert(0) += 1;
                            let zone = plan.zone;
                            let reach: Vec<String> = owned.iter().map(|&t| format!("{t}:{:?}", s.map.coast_seas(t).iter().map(|&y| (y, sea.d(zone, y), s.enemy_fleets_in(y, me))).collect::<Vec<_>>())).collect();
                            let aboard = s.ships.iter().filter(|sh| sh.owner == me && sh.kind == engine::ShipKind::Transport && sh.cargo > 0).count();
                            eprintln!("DROP turn {} p{p} zone {zone} moves {} port {:?} reach {reach:?} aboard {aboard} phase {:?}", s.turn, sea.moves, agents[p].inv_port(&s, zone), s.phase);
                            if seed == 0 { eprintln!("turn {} p{p} landed {lt} at {turn}: owned {owned:?} safety {saf:?} owner of landed {}", s.turn, s.owner[lt as usize]); }
                        }
                    }
                }
                let info = agents[p].inv_override(&s, &legal).and_then(|(st, a)| st.0.waves.map(|w| (w, a)));
                let a = agents[p].act(s.observe(s.current), &legal, &ActContext::default()).action;
                if let Some((super::Wave { place: t, done, .. }, pa)) = info {
                    let kind = format!("{:?}", a).split(' ').next().unwrap().to_string();
                    let from_plan = pa == Some(a);
                    *counts.entry(format!("waves done={done} plan={from_plan} {kind}")).or_insert(0) += 1;
                    if s.phase == engine::Phase::Reinforce && from_plan && seed == 0 {
                        eprintln!("turn {} p{p} wave target {t} armies {} done {done}", s.turn, s.armies[t as usize]);
                    }
                }
                s.apply(a, &mut dice, &mut ()).unwrap();
            }
        }
        for (k, v) in counts {
            eprintln!("COUNT {k} {v}");
        }
    }
}
