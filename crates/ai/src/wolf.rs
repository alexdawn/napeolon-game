//! A reconstruction of the evaluation players in Michael Wolf, *An Intelligent Artificial Player
//! for the Game of Risk* (diploma thesis, TU Darmstadt, 2005).
//!
//! **Only the thesis slides are available**, not the thesis, so this follows its architecture,
//! not its exact features or weights:
//! - **BEP (basic evaluation player):** for each decision, simulate every candidate action on a
//!   copy of the board and score the result with a linear evaluation function of board
//!   features; play the best. Battles are scored by expectation over win and loss.
//! - **EEP (enhanced evaluation player):** adds a **target continent** (two extra features) and
//!   three **plans**: Player Elimination (PEP), Continent Conquering (CCP) and the Australia
//!   Plan (AP). Wolf's benchmark player was the EEP with "One-Max" reinforcement (all
//!   reinforcements on one territory), which is what placement does here.
//!
//! The features are the ones documented for the same kind of player by Lütolf (*A Learning AI
//! for the game Risk using the TD(λ)-Algorithm*, BSc thesis, Basel, 2013), normalised so they
//! carry across maps; the weights are set by hand, deliberately not fitted in our arena, so the
//! agent stays an outside reference. AP is specific to the classic map (Australia has one
//! entrance), so it is generalised to the region with the fewest entrances per bonus point.
//!
//! The plans add bonuses to action scores (in evaluation units):
//! - **PEP:** an opponent with few territories whose armies we outnumber nearby: attacks on it
//!   score `w_plan_elim` extra.
//! - **CCP:** the target continent can be completed this turn (our armies in and next to it
//!   outnumber the enemy armies inside): attacks into it and placements in or next to it score
//!   `w_plan_continent` extra.
//! - **AP:** the target continent is chosen preferring few entrances.
//!
//! `wolf:plans=false` gives the BEP (target continent and plans off).

use crate::util::{best_trade, hand_armies};
use crate::{ActContext, Agent, Decision};
use engine::{Action, BattleOdds, GameState, Observation, Phase, PlayerId, TerritoryId};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

fn odds() -> &'static BattleOdds {
    static O: OnceLock<BattleOdds> = OnceLock::new();
    O.get_or_init(|| BattleOdds::new(80))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WolfConfig {
    /// EEP: target continent and plans. False gives the BEP.
    pub plans: bool,
    /// Feature weights (see `features`).
    pub w_territory: f64,
    pub w_income: f64,
    pub w_enemy_neighbours: f64,
    pub w_friendly_pairs: f64,
    pub w_cluster: f64,
    pub w_cluster_armies: f64,
    pub w_border_balance: f64,
    pub w_armies: f64,
    pub w_cards: f64,
    pub w_target_owned: f64,
    pub w_target_enemy: f64,
    pub w_plan_elim: f64,
    /// Forage ruleset: weight on armies lost to attrition next turn (share of all armies).
    pub w_attrition: f64,
    pub w_plan_continent: f64,
    /// A blitz must beat ending the attack by this much (in evaluation units).
    pub attack_margin: f64,
}

impl Default for WolfConfig {
    fn default() -> Self {
        WolfConfig {
            plans: true,
            w_territory: 3.0,
            w_income: 2.0,
            w_enemy_neighbours: -0.5,
            w_friendly_pairs: 0.5,
            w_cluster: 1.5,
            w_cluster_armies: 1.0,
            w_border_balance: 0.5,
            w_armies: 2.0,
            w_cards: 0.5,
            w_target_owned: 1.5,
            w_target_enemy: -1.0,
            w_plan_elim: 0.3,
            w_attrition: 2.0,
            w_plan_continent: 0.2,
            attack_margin: 0.0,
        }
    }
}

pub struct WolfAgent {
    cfg: WolfConfig,
    /// Public attitudes, when this seat plays by them (see `blitz_value`).
    att: Option<std::sync::Arc<crate::attitudes::AttitudeView>>,
    humans: u32,
}

impl WolfAgent {
    pub fn new(cfg: WolfConfig) -> Self {
        WolfAgent { cfg, att: None, humans: 0 }
    }
}

/// With attitudes, a blitz on j gains `(attack_mult − 1) · P(win) · WOLF_ATTITUDE_UNIT`
/// (about the evaluation value of a typical conquest).
pub const WOLF_ATTITUDE_UNIT: f64 = 0.1;

/// Plans in force for this decision.
struct Plans {
    target: Option<u16>,
    victim: Option<PlayerId>,
    complete_target: bool,
}

impl WolfAgent {
    /// Region to aim for: bonus over the effort to take it (enemy armies plus territories still
    /// to take), divided by its entrances (AP). Only regions we hold or border.
    fn target_continent(&self, s: &GameState, me: PlayerId) -> Option<u16> {
        let map = &*s.map;
        (0..map.num_regions() as u16)
            .filter(|&r| {
                map.region_members(r).iter().any(|&t| {
                    s.owner[t as usize] == me || map.neighbours(t).iter().any(|&n| s.owner[n as usize] == me)
                })
            })
            .map(|r| {
                let m = map.region_members(r);
                let enemy: u32 = m.iter().filter(|&&t| s.owner[t as usize] != me).map(|&t| s.armies[t as usize]).sum();
                let missing = m.iter().filter(|&&t| s.owner[t as usize] != me).count() as f64;
                let entrances = m
                    .iter()
                    .filter(|&&t| map.neighbours(t).iter().any(|&n| map.region_of(n) != r))
                    .count()
                    .max(1) as f64;
                let score = map.region_bonus(r) as f64 / ((1.0 + enemy as f64 + missing) * entrances);
                (r, score)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
            .map(|x| x.0)
    }

    fn plans(&self, s: &GameState) -> Plans {
        let me = s.current;
        if !self.cfg.plans {
            return Plans { target: None, victim: None, complete_target: false };
        }
        let map = &*s.map;
        let target = self.target_continent(s, me);
        // PEP: a small opponent our adjacent stacks outnumber.
        let victim = (0..s.num_players)
            .filter(|&q| q != me && s.alive[q as usize] && s.territory_count[q as usize] <= 4)
            .filter(|&q| {
                let theirs = s.total_armies(q);
                let ours: u32 = s
                    .owned_by(me)
                    .filter(|&t| map.neighbours(t).iter().any(|&n| s.owner[n as usize] == q))
                    .map(|t| s.armies[t as usize].saturating_sub(1))
                    .sum();
                ours as f64 > 1.5 * theirs as f64
            })
            .min_by_key(|&q| s.total_armies(q));
        // CCP: can the target continent be completed this turn?
        let complete_target = target.is_some_and(|r| {
            let m = map.region_members(r);
            let enemy: u32 = m.iter().filter(|&&t| s.owner[t as usize] != me).map(|&t| s.armies[t as usize]).sum();
            if enemy == 0 {
                return false;
            }
            let ours: u32 = s
                .owned_by(me)
                .filter(|&t| map.region_of(t) == r || map.neighbours(t).iter().any(|&n| map.region_of(n) == r))
                .map(|t| s.armies[t as usize].saturating_sub(1))
                .sum::<u32>()
                + if matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade) { s.pool } else { 0 };
            ours > enemy + m.len() as u32
        });
        Plans { target, victim, complete_target }
    }

    /// Linear evaluation of `s` for `me`.
    fn evaluate(&self, s: &GameState, me: PlayerId, plans: &Plans) -> f64 {
        let map = &*s.map;
        let n = map.num_territories();
        let c = &self.cfg;
        if !s.alive[me as usize] {
            return -10.0;
        }
        let mine = s.territory_count[me as usize] as f64;
        let total_armies: f64 = s.armies.iter().sum::<u32>().max(1) as f64;
        let my_armies = s.total_armies(me) as f64;
        let total_bonus: u32 = (0..map.num_regions() as u16).map(|r| map.region_bonus(r)).sum();
        let max_income = (n as u32 / s.rules.territory_divisor + total_bonus).max(1) as f64;
        let mut enemy_nb = vec![false; n];
        let (mut pairs, mut edges) = (0u32, 0u32);
        let (mut balance, mut borders) = (0.0, 0u32);
        for t in 0..n {
            for &m in map.neighbours(t as u16) {
                if (m as usize) < t {
                    continue;
                }
                edges += 1;
                if s.owner[t] == me && s.owner[m as usize] == me {
                    pairs += 1;
                }
            }
            if s.owner[t] != me {
                continue;
            }
            let enemy: u32 = map
                .neighbours(t as u16)
                .iter()
                .filter(|&&m| s.owner[m as usize] != me)
                .map(|&m| {
                    enemy_nb[m as usize] = true;
                    s.armies[m as usize]
                })
                .sum();
            if enemy > 0 {
                let d = s.armies[t] as f64 - enemy as f64;
                balance += d.signum() * d.abs().sqrt() / 10.0;
                borders += 1;
            }
        }
        // Largest connected cluster, by territories and by armies.
        let comp = s.owned_components(me);
        let ncomp = comp.iter().filter(|&&x| x != u16::MAX).max().map_or(0, |&m| m as usize + 1);
        let (mut size, mut troops) = (vec![0u32; ncomp], vec![0u32; ncomp]);
        for t in 0..n {
            if comp[t] != u16::MAX {
                size[comp[t] as usize] += 1;
                troops[comp[t] as usize] += s.armies[t];
            }
        }
        let mut v = c.w_territory * (mine / n as f64).powi(2)
            + c.w_income * s.reinforcement(me) as f64 / max_income
            + c.w_enemy_neighbours * enemy_nb.iter().filter(|&&x| x).count() as f64 / n as f64
            + c.w_friendly_pairs * pairs as f64 / edges.max(1) as f64
            + c.w_cluster * size.iter().copied().max().unwrap_or(0) as f64 / n as f64
            + c.w_cluster_armies * troops.iter().copied().max().unwrap_or(0) as f64 / total_armies
            + c.w_border_balance * if borders > 0 { balance / borders as f64 } else { 0.0 }
            + c.w_armies * my_armies / total_armies
            + c.w_cards * hand_armies(s, me) / total_armies;
        if s.rules.forage.enabled {
            let lost: u32 = s.owned_by(me).map(|t| s.attrition_for(t, s.armies[t as usize])).sum();
            v -= c.w_attrition * lost as f64 / total_armies;
        }
        if let Some(r) = plans.target {
            let m = map.region_members(r);
            let owned = m.iter().filter(|&&t| s.owner[t as usize] == me).count() as f64 / m.len() as f64;
            let enemy: u32 = m.iter().filter(|&&t| s.owner[t as usize] != me).map(|&t| s.armies[t as usize]).sum();
            v += c.w_target_owned * owned + c.w_target_enemy * enemy as f64 / total_armies;
        }
        v
    }

    /// Board after taking `to` from `from` with `survivors` moving in (all but one).
    fn conquered(s: &GameState, from: TerritoryId, to: TerritoryId, survivors: u32) -> GameState {
        let mut b = s.clone();
        let prev = b.owner[to as usize];
        b.owner[to as usize] = s.current;
        b.territory_count[s.current as usize] += 1;
        b.territory_count[prev as usize] -= 1;
        if b.territory_count[prev as usize] == 0 {
            b.alive[prev as usize] = false;
        }
        b.armies[from as usize] = 1;
        b.armies[to as usize] = survivors.max(1);
        b
    }

    fn blitz_value(&self, s: &GameState, from: TerritoryId, to: TerritoryId, plans: &Plans) -> f64 {
        let me = s.current;
        let (a, d, p, ea, ed) = if s.units_on() {
            // Typed odds: the free garrison units by type against what stands on `to`.
            let (ak, dk) = (s.attack_kinds(from), s.defence_kinds(to));
            let (a, d) = (engine::units::total(&ak), engine::units::total(&dk));
            let (p, la, ld) = engine::units::estimate_losses_with(&ak, &dk, true, &s.combat());
            (a, d, p, a as f64 - la, d as f64 - ld)
        } else {
            let a = s.armies[from as usize] - 1;
            let d = s.armies[to as usize];
            let (ea, ed) = odds().expected_survivors(a, d);
            (a, d, odds().p_win(a, d), ea, ed)
        };
        // Expected attackers left given a win, and defenders left given a loss (approximately).
        let win_left = if p > 0.0 { (ea / p).round().clamp(1.0, a as f64) as u32 } else { 1 };
        let lose_left = if p < 1.0 { (ed / (1.0 - p)).round().clamp(1.0, d as f64) as u32 } else { 1 };
        let win = Self::conquered(s, from, to, win_left);
        let mut lose = s.clone();
        lose.armies[from as usize] = 1;
        lose.armies[to as usize] = lose_left;
        let mut v = p * self.evaluate(&win, me, plans) + (1.0 - p) * self.evaluate(&lose, me, plans);
        let owner = s.owner[to as usize];
        if plans.victim == Some(owner) {
            v += self.cfg.w_plan_elim * p;
        }
        if plans.complete_target && plans.target == Some(s.map.region_of(to)) {
            v += self.cfg.w_plan_continent * p;
        }
        if let Some(att) = &self.att {
            v += (att.attack_mult(me, owner) - 1.0) * p * WOLF_ATTITUDE_UNIT;
        }
        v
    }

    fn best(&self, s: &GameState, legal: &[Action]) -> Action {
        let me = s.current;
        let plans = self.plans(s);
        let after = |a: &Action| -> f64 {
            let mut b = s.clone();
            match *a {
                Action::Place { territory, count } => b.armies[territory as usize] += count,
                Action::Fortify { from, to, count } => {
                    b.armies[from as usize] -= count;
                    b.armies[to as usize] += count;
                }
                Action::Occupy { count } => {
                    if let Phase::Occupy { from, to, .. } = s.phase {
                        b.armies[from as usize] -= count;
                        b.armies[to as usize] += count;
                    }
                }
                _ => {}
            }
            self.evaluate(&b, me, &plans)
        };
        let near_target = |t: TerritoryId| {
            plans.complete_target
                && plans.target.is_some_and(|r| {
                    s.map.region_of(t) == r || s.map.neighbours(t).iter().any(|&n| s.map.region_of(n) == r)
                })
        };
        let scored = legal.iter().filter_map(|a| {
            let v = match (*a, s.phase) {
                // One-Max: the whole pool on one territory.
                (Action::Place { territory, count }, Phase::Reinforce | Phase::PlaceAfterTrade) if count == s.pool || (s.city_recruiting() && count == s.place_cap(territory)) => {
                    after(a) + if near_target(territory) { self.cfg.w_plan_continent } else { 0.0 }
                }
                (Action::Place { count: 1, .. }, Phase::SetupPlace) => after(a),
                (Action::Blitz { from, to }, _) => self.blitz_value(s, from, to, &plans) - self.cfg.attack_margin,
                (Action::EndAttack | Action::EndTurn, _) => self.evaluate(s, me, &plans),
                (Action::Fortify { .. } | Action::Occupy { .. }, _) => after(a),
                _ => return None,
            };
            Some((v, *a))
        });
        scored.fold(None, |best: Option<(f64, Action)>, x| match best {
            Some(b) if b.0 >= x.0 => Some(b),
            _ => Some(x),
        })
        .map_or(legal[0], |x| x.1)
    }
}

impl Agent for WolfAgent {
    fn kind(&self) -> &'static str {
        "wolf"
    }
    fn config(&self) -> serde_json::Value {
        serde_json::to_value(&self.cfg).unwrap()
    }
    fn act(&mut self, obs: Observation, legal: &[Action], ctx: &ActContext) -> Decision {
        let s = obs.state;
        self.att = ctx.attitudes.clone();
        self.humans = ctx.humans;
        if let Some(t) = best_trade(s, legal) {
            return Decision::new(t);
        }
        if let Some(r) = crate::util::scenario_action(s, legal, self.att.as_deref(), self.humans).or_else(|| crate::util::liberate_action(s, legal)) {
            return Decision::new(r);
        }
        // Marshal ruleset (our extension): armies attack when they're likely to win, preferring
        // the target continent, through `marshal_util`.
        let target = if s.marshals_on() { self.target_continent(s, s.current) } else { None };
        let rule = move |s: &GameState, att: u32, to: TerritoryId| {
            let p = crate::marshal_util::typed_attack_p(s, att, to).unwrap_or_else(|| odds().p_win(att, s.defence_armies(to)));
            (p >= 0.5).then(|| p + if Some(s.map.region_of(to)) == target { 0.3 } else { 0.0 })
        };
        // With unit types the same thresholds apply to the typed odds.
        if let Some(j) = crate::marshal_util::join_action_typed(s, legal, |p, q| p < 0.8 && q - p >= 0.03) {
            return Decision::new(j);
        }
        if let Some(b) = crate::marshal_util::battle_action_typed(s, legal, 0.35) {
            return Decision::new(b);
        }
        if let Some(j) = crate::marshal_util::join_action(s, legal, crate::marshal_util::join_for_odds(0.8, 0.03)) {
            return Decision::new(j);
        }
        if let Some(b) = crate::marshal_util::battle_action(s, legal, crate::marshal_util::retreat_below(0.35)) {
            return Decision::new(b);
        }
        if let Some(l) = crate::marshal_util::level_up(s, legal, rule) {
            return Decision::new(l);
        }
        if s.phase == Phase::Attack {
            if let Some(a) = crate::marshal_util::army_action(s, legal, rule) {
                return Decision::new(a);
            }
        }
        let a = match self.best(s, legal) {
            Action::Place { territory, count } if s.phase != Phase::SetupPlace => {
                Action::Place { territory, count: crate::marshal_util::place_count(s, territory, count) }
            }
            other => other,
        };
        Decision::new(crate::util::legalize_placement(s, a, legal))
    }
}
