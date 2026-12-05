//! Marshal heuristics for `greedy` (Napoleonic ruleset, step 2): armies march towards the best
//! target they can take, attack it, and spend their levels by a simple rule.
//!
//! - **Targets:** an enemy territory the army can take at `attack_threshold` with its attacking
//!   units, valued by greedy's blitz score.
//! - **Attack** (`MarchArmy` into an enemy territory): scored like a blitz with the army's units.
//! - **Move** (`MarchArmy` into an own territory): the gain in the best discounted target value,
//!   `max over targets of score * MARCH_DISCOUNT^steps`, where steps counts marches through own
//!   territories to a territory next to the target; minus the attrition the move causes.
//! - **Levels** are spent at once: supply when the army's territory is over its forage limit,
//!   movement when the nearest target is beyond this turn's reach, otherwise movement until it
//!   is maxed, then supply.
//!
//! - **Stays** (standing access, `nations.access_stay`: `MarchArmy` into a partner's land):
//!   scored as a move, plus the defence of a partner territory under threat from a power at
//!   war with us (half the enemy units there, up to the army, more for a victory city); minus
//!   the overstay cost (`guest_cost`) where nothing threatens it. A guest that overstays gains
//!   that cost back by leaving, so armies don't linger.
//!
//! All of this only runs with the marshal ruleset on.

use crate::greedy::{GreedyAgent, IGNORED_SCORE};
use engine::units::{self, Kinds};
use engine::{Action, GameState, MarshalId, Skill, TerritoryId};

/// Discount per march to a target.
const MARCH_DISCOUNT: f64 = 0.8;
/// Score of the level greedy picks (above everything, so levels are spent first).
pub const LEVEL_SCORE: f64 = 1000.0;
/// Marches searched for targets.
const MAX_STEPS: u32 = 6;

/// The cost to `me` of an army standing on `at` with `armies` units there against a forage
/// limit of `limit` (standing access): nothing on its own land or where the territory is under
/// threat; else the unrest of overstaying (at or over the limit, a point to appease each; half
/// that when the unrest is the host's, for the risk of losing access) and, over it, the host's
/// friendliness lost (`guest_beta`, 20 points per 1.0 of friendliness).
pub(crate) fn guest_cost(s: &GameState, me: engine::PlayerId, at: TerritoryId, armies: u32, limit: u32) -> f64 {
    if !s.stay_on() || s.owner[at as usize] == me || s.guest_threatened(at, me) {
        return 0.0;
    }
    let r = &s.rules.nations;
    let mut c = 0.0;
    if armies >= limit {
        // With `overstay_host_unrest` the unrest is the host's, not ours: what is left is the
        // risk that the host ends our access (half a point).
        c += if r.overstay_host_unrest { 0.5 * r.guest_unrest as f64 } else { r.guest_unrest as f64 };
    }
    if armies > limit {
        c += 20.0 * r.guest_beta;
    }
    c
}

impl GreedyAgent {
    /// Best discounted target value for an army of `attackers` standing on `at`, and the steps
    /// to its nearest target (`u32::MAX` if none within reach).
    pub(crate) fn march_value(&self, s: &GameState, at: TerritoryId, attackers: Kinds) -> (f64, u32) {
        if units::total(&attackers) == 0 {
            return (0.0, u32::MAX);
        }
        let me = s.current;
        let n = s.map.num_territories();
        // Steps from `at` through own territories (BFS).
        let mut dist = vec![u32::MAX; n];
        dist[at as usize] = 0;
        let mut queue = vec![at];
        let mut i = 0;
        while i < queue.len() {
            let t = queue[i];
            i += 1;
            if dist[t as usize] >= MAX_STEPS {
                continue;
            }
            for &m in s.map.neighbours(t) {
                if s.owner[m as usize] == me && dist[m as usize] == u32::MAX {
                    dist[m as usize] = dist[t as usize] + 1;
                    queue.push(m);
                }
            }
        }
        let (mut best, mut nearest) = (0.0f64, u32::MAX);
        for e in 0..n {
            // Not a target: own land, or a power at peace with us through the next round.
            if s.owner[e] == me || s.safe_from(me, s.owner[e]) {
                continue;
            }
            let steps = s.map.neighbours(e as TerritoryId).iter().map(|&m| dist[m as usize]).min().unwrap_or(u32::MAX);
            if steps == u32::MAX {
                continue;
            }
            let (score, p) = self.blitz_score_kinds(s, &attackers, e as TerritoryId);
            if p < self.cfg.attack_threshold || score <= 0.0 {
                continue;
            }
            best = best.max(score * MARCH_DISCOUNT.powi(steps as i32));
            nearest = nearest.min(steps);
        }
        (best, nearest)
    }

    /// Score of a `MarchArmy`, or `None` if greedy wouldn't play it.
    pub(crate) fn march_score(&self, s: &GameState, marshal: MarshalId, to: TerritoryId) -> Option<f64> {
        let m = s.marshals.get(marshal as usize)?;
        let from = m.territory?;
        let attackers = s.march_attackers(marshal);
        if s.can_stay(s.current, to) {
            return self.stay_score(s, marshal, to);
        }
        if s.owner[to as usize] != s.current {
            if s.battles_on() && self.cfg.retreat_odds {
                // Battle ruleset: judge the battle greedy will actually fight, with the armies
                // that join each side, and score it by the expected outcome under its own
                // retreat rule (a lost battle usually ends in a retreat, not a destroyed army).
                let (a, d) = crate::retreat_odds::battle_sides(s, marshal, to);
                if crate::greedy::odds().p_win(a, d) < self.cfg.attack_threshold {
                    return None;
                }
                let (p, loss) = crate::retreat_odds::battle_estimate(s, marshal, to, self.cfg.retreat_p);
                let score = p * self.target_value(s, to, None) - self.cfg.loss_cost * loss;
                return (score > 0.0).then_some(score);
            }
            let (score, p) = self.blitz_score_kinds(s, &s.commit_kinds(marshal, attackers), to);
            return (p >= self.cfg.attack_threshold && score > 0.0).then_some(score);
        }
        let k = s.commit_kinds(marshal, attackers);
        let (here, _) = self.march_value(s, from, k);
        let (there, _) = self.march_value(s, to, k);
        // Attrition at the destination (the army and its train arrive) against relief at the
        // origin: a starving army with nothing in reach still moves to fresh territory.
        let gain = there - here - self.cfg.loss_cost * crate::marshal_util::march_attrition_delta(s, marshal, to) as f64
            + guest_cost(s, s.current, from, s.armies[from as usize], s.forage_limit(from));
        (gain > 1e-9).then_some(gain)
    }

    /// Score of a stay (standing access): a move into a partner's territory `to`.
    fn stay_score(&self, s: &GameState, marshal: MarshalId, to: TerritoryId) -> Option<f64> {
        let m = s.marshals.get(marshal as usize)?;
        let from = m.territory?;
        let me = s.current;
        let movers = s.march_attackers(marshal);
        let k = s.commit_kinds(marshal, movers);
        let (here, _) = self.march_value(s, from, k);
        let (there, _) = self.march_value(s, to, k);
        // Defence: a partner's territory next to a power at war with us, which outnumbers the
        // host there.
        let host = s.owner[to as usize];
        let enemy: u32 = s
            .map
            .neighbours(to)
            .iter()
            .filter(|&&u| {
                let q = s.owner[u as usize];
                q != me && q != host && !s.is_minor(q) && !s.safe_from(me, q) && !s.safe_from(host, q)
            })
            .map(|&u| s.armies[u as usize])
            .sum();
        let held = s.own_units_at(to);
        let defence = if enemy > held {
            let vp = if s.vp_cities().contains(&to) { 1.5 } else { 1.0 };
            0.5 * vp * (enemy - held).min(movers) as f64
        } else {
            0.0
        };
        let train = s.train(m);
        let cost_there = guest_cost(s, me, to, s.armies[to as usize] + movers, s.forage_limit(to) + train);
        let cost_here = guest_cost(s, me, from, s.armies[from as usize], s.forage_limit(from));
        let gain = there - here + defence - cost_there + cost_here
            - self.cfg.loss_cost * crate::marshal_util::march_attrition_delta(s, marshal, to) as f64;
        (gain > 1e-9).then_some(gain)
    }

    /// The level-up greedy plays now, if any (the first marshal with a level to spend).
    pub(crate) fn best_level_up(&self, s: &GameState, legal: &[Action]) -> Option<Action> {
        if !s.marshals_on() {
            return None;
        }
        let r = &s.rules.marshals;
        let m = s.marshals.iter().find(|m| {
            m.owner == s.current && m.pending > 0 && m.territory.is_some() && (m.movement < r.movement_max || m.supply < r.supply_max)
        })?;
        let t = m.territory?;
        let can_move = m.movement < r.movement_max;
        let can_supply = m.supply < r.supply_max;
        let starving = s.rules.forage.enabled && s.armies[t as usize] > s.forage_limit(t);
        let (_, nearest) = self.march_value(s, t, s.commit_kinds(m.id, s.march_attackers(m.id)));
        let far = nearest != u32::MAX && nearest > m.movement as u32;
        let skill = if starving && can_supply {
            Skill::Supply
        } else if (far || !can_supply) && can_move {
            Skill::Movement
        } else if can_supply {
            Skill::Supply
        } else {
            Skill::Movement
        };
        let a = Action::LevelUp { marshal: m.id, skill };
        legal.contains(&a).then_some(a)
    }

    /// Score of a `LevelUp`: `LEVEL_SCORE` for greedy's pick, else ignored.
    pub(crate) fn level_score(&self, s: &GameState, legal: &[Action], a: &Action) -> f64 {
        if self.best_level_up(s, legal) == Some(*a) {
            LEVEL_SCORE
        } else {
            IGNORED_SCORE
        }
    }

    /// Fortify under the marshal ruleset: free garrison units one step, from the territory with
    /// the most free units and no enemy neighbour (or else the most), to the adjacent own
    /// territory with garrison room and the highest threat ratio.
    pub(crate) fn marshal_fortify(&self, s: &GameState) -> Option<Action> {
        let me = s.current;
        let ratio = |t: TerritoryId| crate::util::threat(s, t) as f64 / s.armies[t as usize].max(1) as f64;
        let from = s
            .owned_by(me)
            .filter(|&t| s.attack_units(t) > 0)
            .max_by_key(|&t| (!crate::util::is_border(s, t), s.attack_units(t), std::cmp::Reverse(t)))?;
        let to = s
            .map
            .neighbours(from)
            .iter()
            .copied()
            .filter(|&t| s.owner[t as usize] == me && s.fortify_max(from, t) > 0 && crate::util::is_border(s, t))
            .max_by(|&a, &b| ratio(a).total_cmp(&ratio(b)).then(b.cmp(&a)))?;
        if crate::util::is_border(s, from) && ratio(from) >= ratio(to) {
            return None;
        }
        let a = Action::Fortify { from, to, count: s.fortify_max(from, to) };
        s.check(&a).ok()?;
        Some(a)
    }

}
