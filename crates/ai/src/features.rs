//! Map-independent position features for each player, and a learned evaluation built on them.
//!
//! The features describe a position, not an agent's reasoning. So they can be measured on
//! logged games (`arena features`) and fitted against who went on to win
//! (`tools/fit_eval.py`). The fitted model is a conditional logit:
//! `P(p wins) = softmax over living players of w · f(p)`. `LearnedEval` evaluates it, and
//! MCTS uses it with `eval = "learned"`.
//!
//! Every feature is a share, a fraction or a small count scaled to about [0, 1] (card counts
//! can exceed 1, and `log_army_share` is a log), so the weights carry across map sizes.

use crate::util::hand_armies;
use engine::{BattleOdds, GameState, PlayerId};
use serde::Deserialize;
use std::sync::OnceLock;

/// Feature names, in the order `features` writes them.
pub const NAMES: [&str; NUM] = [
    "territory_share",
    "army_share",
    "income_share",
    "log_army_share",
    "region_score",
    "bonus_owned",
    "bonus_near",
    "bonus_at_risk",
    "frontier_ratio",
    "interior_armies",
    "frontier_territories",
    "vulnerable",
    "attack_targets",
    "max_stack",
    "fragmentation",
    "cards",
    "card_armies",
    "weak_neighbour_cards",
    "turn_order",
    "largest_cluster",
    "cluster_armies",
    "friendly_pairs",
    "border_balance",
    "target_owned",
    "target_enemy",
    "sea_threat",
    "sea_control",
    "sea_projection",
    "army_units_share",
    "army_level",
    "army_front",
    "army_starving",
    "marshals_away",
    "cavalry_share",
    "artillery_share",
    "gun_support",
    "vp_share",
    "trade_share",
];
pub const NUM: usize = 38;

/// P(win) at or above this counts as "can take it" for `vulnerable` and `attack_targets`.
const TAKE_P: f64 = 0.5;

/// Wolf's target continent for `p`: among regions `p` holds or borders, the best bonus over
/// (1 + enemy armies + territories missing) times its number of entrances.
pub fn target_continent(s: &GameState, p: PlayerId) -> Option<u16> {
    let map = &*s.map;
    (0..map.num_regions() as u16)
        .filter(|&r| {
            map.region_members(r)
                .iter()
                .any(|&t| s.owner[t as usize] == p || map.neighbours(t).iter().any(|&n| s.owner[n as usize] == p))
        })
        .map(|r| {
            let m = map.region_members(r);
            let enemy: u32 = m.iter().filter(|&&t| s.owner[t as usize] != p).map(|&t| s.armies[t as usize]).sum();
            let missing = m.iter().filter(|&&t| s.owner[t as usize] != p).count() as f64;
            let entrances =
                m.iter().filter(|&&t| map.neighbours(t).iter().any(|&n| map.region_of(n) != r)).count().max(1) as f64;
            (r, map.region_bonus(r) as f64 / ((1.0 + enemy as f64 + missing) * entrances))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|x| x.0)
}

fn odds() -> &'static BattleOdds {
    static O: OnceLock<BattleOdds> = OnceLock::new();
    O.get_or_init(|| BattleOdds::new(80))
}

/// Features for every player, written to `out[p]`. Eliminated players get all zeros.
///
/// - `territory_share`, `army_share`, `income_share`: of the totals over all players.
/// - `log_army_share`: `ln(army_share)`, floored at ln(0.001). Together with the softmax this
///   makes the win probability a power of the army share (Bradley–Terry strength).
/// - `region_score`: sum over regions of `bonus * share^2`, as a share of all players' totals
///   (the same term as `eval = "regions"`).
/// - `bonus_owned`: bonuses of completed regions over the map's total bonus.
/// - `bonus_near`: bonuses of regions missing at most a quarter of their territories (at
///   least one) but not completed, over the map's total bonus.
/// - `bonus_at_risk`: bonuses of completed regions with a `vulnerable` territory, over the
///   map's total bonus.
/// - `frontier_ratio`: armies on frontier territories over those plus the attacking armies of
///   adjacent enemy territories (each counted once). 1 with no frontier.
/// - `interior_armies`: share of own armies on territories with no enemy neighbour.
/// - `frontier_territories`: share of own territories that border an enemy.
/// - `vulnerable`: share of own territories that some adjacent enemy stack takes with
///   P(win) >= 0.5.
/// - `attack_targets`: enemy territories this player takes with P(win) >= 0.5 from an adjacent
///   stack, over the map's territory count.
/// - `max_stack`: largest own stack over all armies on the board.
/// - `fragmentation`: (connected components - 1) over own territories.
/// - `cards`: cards in hand over the forced-trade hand size.
/// - `card_armies`: expected armies from the hand (`util::hand_armies`) over all armies on the
///   board.
/// - `weak_neighbour_cards`: cards held by bordering opponents with under half this player's
///   armies, over the forced-trade hand size (elimination opportunity).
/// - `turn_order`: how many living players move before this one, over (living - 1); 0 for the
///   player whose turn it is.
///
/// From the Wolf (2005) / Lütolf (2013) evaluation players (see `wolf.rs`):
/// - `largest_cluster`: territories in the largest connected group of own territories, over
///   the map's territory count.
/// - `cluster_armies`: armies in that group (by armies), over all armies on the board.
/// - `friendly_pairs`: edges with both ends owned, over all edges.
/// - `border_balance`: mean over own frontier territories of `sign(d) * sqrt(|d|) / 10`, where
///   `d` is the territory's armies minus the adjacent enemy armies.
/// - `target_owned`, `target_enemy`: Wolf's target continent for this player (the held or
///   bordered region with the best bonus per effort and entrance, see `wolf.rs`): the share of
///   it owned, and the enemy armies in it over all armies.
///
/// Sea features (`crate::sea`; all 0 on maps without seas, so fits from land maps still apply):
/// - `sea_threat`: enemy armies that could land on this player's coasts (summed over coasts,
///   discounted by fleet cover), over this player's armies, capped at 1.
/// - `sea_control`: share of fleets that are this player's in the seas next to its coasts.
/// - `sea_projection`: enemy coasts this player's loaded transports could land on next turn
///   (P(win) >= 0.5 against the defence plus one), over the map's territory count.
pub fn features(s: &GameState, out: &mut Vec<[f64; NUM]>) {
    let np = s.num_players as usize;
    let map = &*s.map;
    let n = map.num_territories();
    out.clear();
    out.resize(np, [0.0; NUM]);
    let odds = odds();

    let mut armies = vec![0u32; np];
    let mut max_stack = vec![0u32; np];
    let mut frontier_armies = vec![0u32; np];
    let mut frontier_terr = vec![0u32; np];
    let mut vulnerable_terr = vec![0u32; np];
    let mut vulnerable = vec![false; n];
    let mut targets = vec![0u32; np];
    // Attacking armies (armies - 1) of adjacent enemy territories, each counted once.
    let mut enemy_armies = vec![0u32; np];
    let mut borders = vec![false; np * np];

    for t in 0..n {
        let p = s.owner[t] as usize;
        let a = s.armies[t];
        armies[p] += a;
        max_stack[p] = max_stack[p].max(a);
    }
    // Pass 1: per-territory frontier, vulnerability and targets.
    for t in 0..n {
        let p = s.owner[t];
        let a = s.armies[t];
        let mut frontier = false;
        let mut best_attack = 0u32;
        for &m in map.neighbours(t as u16) {
            let q = s.owner[m as usize];
            if q == p {
                continue;
            }
            frontier = true;
            borders[p as usize * np + q as usize] = true;
            best_attack = best_attack.max(s.armies[m as usize].saturating_sub(1));
        }
        if frontier {
            frontier_terr[p as usize] += 1;
            frontier_armies[p as usize] += a;
            if best_attack > 0 && odds.p_win(best_attack, a) >= TAKE_P {
                vulnerable[t] = true;
                vulnerable_terr[p as usize] += 1;
            }
        }
    }
    // Pass 2: enemy pressure and attack targets, from each territory's side. For every
    // player bordering territory `t`, its attacking armies count once towards that player's
    // enemy armies, and `t` is a target if that player's best adjacent stack takes it.
    let mut adj = vec![false; np];
    let mut best = vec![0u32; np];
    for t in 0..n {
        let q = s.owner[t];
        adj.iter_mut().for_each(|x| *x = false);
        best.iter_mut().for_each(|x| *x = 0);
        for &m in map.neighbours(t as u16) {
            let p = s.owner[m as usize] as usize;
            if p == q as usize {
                continue;
            }
            adj[p] = true;
            best[p] = best[p].max(s.armies[m as usize].saturating_sub(1));
        }
        for pi in 0..np {
            if !adj[pi] {
                continue;
            }
            enemy_armies[pi] += s.armies[t].saturating_sub(1);
            if best[pi] > 0 && odds.p_win(best[pi], s.armies[t]) >= TAKE_P {
                targets[pi] += 1;
            }
        }
    }

    let total_terr: u32 = s.territory_count.iter().sum::<u32>().max(1);
    let total_armies: u32 = armies.iter().sum::<u32>().max(1);
    let incomes: Vec<u32> = (0..np as PlayerId).map(|p| s.reinforcement(p)).collect();
    let total_income: u32 = incomes.iter().sum::<u32>().max(1);
    let total_bonus: u32 = (0..map.num_regions() as u16).map(|r| map.region_bonus(r)).sum::<u32>().max(1);

    // Regions.
    let mut reg_score = vec![0.0; np];
    let mut owned_bonus = vec![0u32; np];
    let mut near_bonus = vec![0u32; np];
    let mut risk_bonus = vec![0u32; np];
    let mut cnt = vec![0u32; np];
    for r in 0..map.num_regions() as u16 {
        let members = map.region_members(r);
        cnt.iter_mut().for_each(|c| *c = 0);
        for &t in members {
            cnt[s.owner[t as usize] as usize] += 1;
        }
        let bonus = map.region_bonus(r);
        let len = members.len() as u32;
        let slack = (len / 4).max(1);
        for p in 0..np {
            let share = cnt[p] as f64 / len as f64;
            reg_score[p] += bonus as f64 * share * share;
            if cnt[p] == len {
                owned_bonus[p] += bonus;
                if members.iter().any(|&t| vulnerable[t as usize]) {
                    risk_bonus[p] += bonus;
                }
            } else if cnt[p] > 0 && len - cnt[p] <= slack {
                near_bonus[p] += bonus;
            }
        }
    }
    let reg_total: f64 = reg_score.iter().sum::<f64>().max(1e-9);

    let alive: Vec<PlayerId> = (0..np as PlayerId).filter(|&p| s.alive[p as usize]).collect();
    let forced = s.rules.forced_trade_hand.max(1) as f64;

    let sea = crate::sea::SeaMap::new(s);
    for &p in &alive {
        let pi = p as usize;
        let terr = s.territory_count[pi].max(1) as f64;
        let mine = armies[pi].max(1) as f64;
        let army_share = armies[pi] as f64 / total_armies as f64;
        let comp = s.owned_components(p);
        let comps = comp.iter().filter(|&&x| x != u16::MAX).max().map_or(0, |&m| m as u32 + 1);
        let (mut csize, mut carmies) = (vec![0u32; comps as usize], vec![0u32; comps as usize]);
        for t in 0..n {
            if comp[t] != u16::MAX {
                csize[comp[t] as usize] += 1;
                carmies[comp[t] as usize] += s.armies[t];
            }
        }
        let (mut pairs, mut edges, mut balance, mut fronts) = (0u32, 0u32, 0.0, 0u32);
        for t in 0..n {
            let mut enemy = 0u32;
            for &m in map.neighbours(t as u16) {
                if (m as usize) > t {
                    edges += 1;
                    pairs += (s.owner[t] == p && s.owner[m as usize] == p) as u32;
                }
                if s.owner[t] == p && s.owner[m as usize] != p {
                    enemy += s.armies[m as usize];
                }
            }
            if s.owner[t] == p && enemy > 0 {
                let d = s.armies[t] as f64 - enemy as f64;
                balance += d.signum() * d.abs().sqrt() / 10.0;
                fronts += 1;
            }
        }
        let (target_owned, target_enemy) = match target_continent(s, p) {
            Some(r) => {
                let m = map.region_members(r);
                let owned = m.iter().filter(|&&t| s.owner[t as usize] == p).count() as f64 / m.len() as f64;
                let enemy: u32 = m.iter().filter(|&&t| s.owner[t as usize] != p).map(|&t| s.armies[t as usize]).sum();
                (owned, enemy as f64 / total_armies as f64)
            }
            None => (0.0, 0.0),
        };
        let weak_cards: usize = alive
            .iter()
            .filter(|&&q| q != p && borders[pi * np + q as usize] && armies[q as usize] * 2 < armies[pi])
            .map(|&q| s.hands[q as usize].len())
            .sum();
        // Living players who move before p: the current player moves first.
        let order = {
            let k = alive.len();
            let cur = alive.iter().position(|&q| q >= s.current).unwrap_or(0);
            let me = alive.iter().position(|&q| q == p).unwrap();
            if k > 1 {
                ((me + k - cur) % k) as f64 / (k - 1) as f64
            } else {
                0.0
            }
        };
        let f = &mut out[pi];
        f[0] = s.territory_count[pi] as f64 / total_terr as f64;
        f[1] = army_share;
        f[2] = incomes[pi] as f64 / total_income as f64;
        f[3] = army_share.max(1e-3).ln();
        f[4] = reg_score[pi] / reg_total;
        f[5] = owned_bonus[pi] as f64 / total_bonus as f64;
        f[6] = near_bonus[pi] as f64 / total_bonus as f64;
        f[7] = risk_bonus[pi] as f64 / total_bonus as f64;
        let fa = frontier_armies[pi] as f64;
        f[8] = if fa + enemy_armies[pi] as f64 > 0.0 { fa / (fa + enemy_armies[pi] as f64) } else { 1.0 };
        f[9] = (armies[pi] - frontier_armies[pi]) as f64 / mine;
        f[10] = frontier_terr[pi] as f64 / terr;
        f[11] = vulnerable_terr[pi] as f64 / terr;
        f[12] = targets[pi] as f64 / n as f64;
        f[13] = max_stack[pi] as f64 / total_armies as f64;
        f[14] = comps.saturating_sub(1) as f64 / terr;
        f[15] = s.hands[pi].len() as f64 / forced;
        f[16] = hand_armies(s, p) / total_armies as f64;
        f[17] = weak_cards as f64 / forced;
        f[18] = order;
        f[19] = csize.iter().copied().max().unwrap_or(0) as f64 / n as f64;
        f[20] = carmies.iter().copied().max().unwrap_or(0) as f64 / total_armies as f64;
        f[21] = pairs as f64 / edges.max(1) as f64;
        f[22] = if fronts > 0 { balance / fronts as f64 } else { 0.0 };
        f[23] = target_owned;
        f[24] = target_enemy;
        if let Some(sm) = &sea {
            let thr: f64 = s.owned_by(p).map(|t| sm.threat_to(s, t, p)).sum();
            f[25] = (thr / armies[pi].max(1) as f64).min(1.0);
            f[26] = sm.control(s, p);
            f[27] = sm.projection(s, p) as f64 / n as f64;
        }
    }
    if s.marshals_on() {
        army_features(s, out);
    }
    if s.units_on() {
        unit_features(s, out);
    }
    if s.scenario.is_some() {
        scenario_features(s, out);
    }
}

/// Scenario features (0 without a scenario):
/// - `vp_share`: victory points held over all VP in play (0 when victory cities are off).
/// - `trade_share`: trade income the player gains now over all trade zones' income.
fn scenario_features(s: &GameState, out: &mut [[f64; NUM]]) {
    let vp_total = s.vp_total() as f64;
    let trade_total: f64 = s.trade_zones().iter().map(|z| z.1 as f64).sum();
    for (p, f) in out.iter_mut().enumerate() {
        let p = p as PlayerId;
        if vp_total > 0.0 {
            f[36] = s.vp(p) as f64 / vp_total;
        }
        if trade_total > 0.0 {
            f[37] = s.trade_income(p) as f64 / trade_total;
        }
    }
}

/// Unit-type features (all 0 without unit types):
/// - `cavalry_share`, `artillery_share`: the player's cavalry and artillery over its units.
/// - `gun_support`: share of the infantry in the player's armies supported by a gun (one
///   infantry per artillery in the same army).
fn unit_features(s: &GameState, out: &mut [[f64; NUM]]) {
    let np = s.num_players as usize;
    let mut k = vec![[0u32; 3]; np];
    for t in 0..s.map.num_territories() as u16 {
        engine::units::add(&mut k[s.owner[t as usize] as usize], &s.kinds_at(t));
    }
    let (mut inf, mut supported) = (vec![0u32; np], vec![0u32; np]);
    for m in s.marshals.iter().filter(|m| m.territory.is_some()) {
        let mk = m.kinds();
        inf[m.owner as usize] += mk[0];
        supported[m.owner as usize] += mk[0].min(mk[2]);
    }
    for p in 0..np {
        if !s.alive[p] {
            continue;
        }
        let total = engine::units::total(&k[p]).max(1) as f64;
        out[p][33] = k[p][1] as f64 / total;
        out[p][34] = k[p][2] as f64 / total;
        out[p][35] = if inf[p] > 0 { supported[p] as f64 / inf[p] as f64 } else { 0.0 };
    }
}

/// Marshal ruleset features (all 0 without marshals, so fits without them still apply):
/// - `army_units_share`: the player's army units over all players' army units.
/// - `army_level`: mean level of the player's fielded marshals, `(movement - 1 + supply)` over
///   the most possible.
/// - `army_front`: share of the player's army units on territories next to an enemy army.
/// - `army_starving`: the player's army units above their territory's forage limit (trains
///   included), over the player's armies.
/// - `marshals_away`: share of the player's marshals currently lost.
fn army_features(s: &GameState, out: &mut [[f64; NUM]]) {
    let np = s.num_players as usize;
    let r = &s.rules.marshals;
    let max_level = ((r.movement_max.saturating_sub(1)) as f64 + r.supply_max as f64).max(1.0);
    let total_units: u32 = s.marshals.iter().filter(|m| m.territory.is_some()).map(|m| m.units).sum();
    let mut units = vec![0u32; np];
    let mut level = vec![0.0; np];
    let mut fielded = vec![0u32; np];
    let mut front = vec![0u32; np];
    let mut away = vec![0u32; np];
    let mut count = vec![0u32; np];
    for m in &s.marshals {
        let p = m.owner as usize;
        count[p] += 1;
        let Some(t) = m.territory else {
            away[p] += 1;
            continue;
        };
        units[p] += m.units;
        fielded[p] += 1;
        level[p] += (m.movement.saturating_sub(1) as f64 + m.supply as f64) / max_level;
        let near_enemy_army = s.map.neighbours(t).iter().any(|&n| {
            s.owner[n as usize] != m.owner && s.marshals.iter().any(|e| e.territory == Some(n) && e.units > 0)
        });
        if near_enemy_army {
            front[p] += m.units;
        }
    }
    let mut starving = vec![0u32; np];
    if s.rules.forage.enabled {
        for t in 0..s.map.num_territories() as u16 {
            let au = s.army_units_at(t);
            if au == 0 {
                continue;
            }
            let over = s.armies[t as usize].saturating_sub(s.forage_limit(t)).min(au);
            starving[s.owner[t as usize] as usize] += over;
        }
    }
    let mut armies = vec![0u32; np];
    for (t, &o) in s.owner.iter().enumerate() {
        armies[o as usize] += s.armies[t];
    }
    for p in 0..np {
        if !s.alive[p] {
            continue;
        }
        let f = &mut out[p];
        f[28] = if total_units > 0 { units[p] as f64 / total_units as f64 } else { 0.0 };
        f[29] = if fielded[p] > 0 { level[p] / fielded[p] as f64 } else { 0.0 };
        f[30] = if units[p] > 0 { front[p] as f64 / units[p] as f64 } else { 0.0 };
        f[31] = starving[p] as f64 / armies[p].max(1) as f64;
        f[32] = if count[p] > 0 { away[p] as f64 / count[p] as f64 } else { 0.0 };
    }
}

/// Built-in weights for `LearnedEval`, in `NAMES` order: `tools/fit_eval.py` (soft targets:
/// turn-limit games are draws among survivors) on 8,440 logged games: MCTS card runs, mixed-agent
/// runs with and without the Hahn and Wolf baselines on 7 maps, both card rules (2026-11-24).
/// See docs/notes.md ("Learned evaluation v2").
const BUILTIN: [f64; NUM] = [
    -0.45977, // territory_share
    0.52043, // army_share
    1.92817, // income_share
    0.42203, // log_army_share
    1.4045, // region_score
    -1.25187, // bonus_owned
    -0.54484, // bonus_near
    -0.45351, // bonus_at_risk
    0.70912, // frontier_ratio
    1.23998, // interior_armies
    -0.27744, // frontier_territories
    -0.13561, // vulnerable
    0.14897, // attack_targets
    0.17012, // max_stack
    -0.40309, // fragmentation
    0.60164, // cards
    2.21718, // card_armies
    0.4596, // weak_neighbour_cards
    -0.31778, // turn_order
    -0.80077, // largest_cluster
    -0.04244, // cluster_armies
    -0.94555, // friendly_pairs
    -0.23942, // border_balance
    0.27355, // target_owned
    -0.04957, // target_enemy
    0.0, // sea_threat (not fitted yet)
    0.0, // sea_control (not fitted yet)
    0.0, // sea_projection (not fitted yet)
    0.0, // army_units_share (marshal ruleset: no built-in fit; see runs/ weights files)
    0.0, // army_level
    0.0, // army_front
    0.0, // army_starving
    0.0, // marshals_away
    0.0, // cavalry_share (unit types: not fitted)
    0.0, // artillery_share
    0.0, // gun_support
    // Victory cities: hand-set (no fit yet; docs/notes.md, "Europe 1805: phase 3"). A city
    // of 16 is worth about as much as 1/16 of all income at the fitted income weight.
    3.0, // vp_share
    0.0, // trade_share (not fitted)
];

/// `P(p wins) = softmax over living players of w · features(p)`.
#[derive(Clone, Debug)]
pub struct LearnedEval {
    pub w: [f64; NUM],
}

#[derive(Deserialize)]
struct WeightsFile {
    features: std::collections::BTreeMap<String, f64>,
}

impl LearnedEval {
    pub fn builtin() -> Self {
        LearnedEval { w: BUILTIN }
    }

    /// Weights from a JSON file `{"features": {"name": weight, ...}}`. Missing features get 0.
    pub fn from_file(path: &str) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("eval_file {path}: {e}"))?;
        let f: WeightsFile = serde_json::from_str(&text).map_err(|e| format!("eval_file {path}: {e}"))?;
        let mut w = [0.0; NUM];
        for (k, v) in f.features {
            let i = NAMES.iter().position(|n| *n == k).ok_or(format!("eval_file {path}: unknown feature '{k}'"))?;
            w[i] = v;
        }
        Ok(LearnedEval { w })
    }

    pub fn scaled(mut self, k: f64) -> Self {
        self.w.iter_mut().for_each(|x| *x *= k);
        self
    }

    /// Win probability per player (0 for eliminated players; sums to 1).
    pub fn evaluate(&self, s: &GameState) -> Vec<f64> {
        thread_local! {
            static BUF: std::cell::RefCell<Vec<[f64; NUM]>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        BUF.with_borrow_mut(|f| {
            features(s, f);
            let u: Vec<f64> = (0..f.len())
                .map(|p| if s.alive[p] && !s.is_minor(p as PlayerId) { f[p].iter().zip(&self.w).map(|(a, b)| a * b).sum() } else { f64::NEG_INFINITY })
                .collect();
            let m = u.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let e: Vec<f64> = u.iter().map(|x| (x - m).exp()).collect();
            let z: f64 = e.iter().sum();
            e.into_iter().map(|x| x / z).collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::{Map, RngDice, RulesConfig};
    use std::sync::Arc;

    #[test]
    fn features_are_bounded_and_eval_is_a_distribution() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
        let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
        let marshal_rules = RulesConfig {
            forage: engine::rules::ForageRules { enabled: true, ..Default::default() },
            marshals: engine::rules::MarshalRules { enabled: true, ..Default::default() },
            ..Default::default()
        };
        for rules in [RulesConfig::default(), marshal_rules] {
            let marshals = rules.marshals.enabled;
            let mut s = GameState::new(map.clone(), Arc::new(rules), 4, 9);
            let mut dice = RngDice::for_game(9);
            let mut r = engine::Rng::new(1);
            let ev = LearnedEval { w: [0.3; NUM] };
            let mut f = Vec::new();
            for step in 0..3000 {
                if s.is_over() {
                    break;
                }
                if step % 50 == 0 {
                    features(&s, &mut f);
                    if !marshals {
                        // Army features are 0 without marshals, so fits without them still apply.
                        assert!(f.iter().all(|fp| fp[25..].iter().all(|&x| x == 0.0)));
                    }
                    for (p, fp) in f.iter().enumerate() {
                        for (i, &x) in fp.iter().enumerate() {
                            assert!(x.is_finite(), "{} = {x}", NAMES[i]);
                            if s.alive[p] && ![3, 15, 16, 17, 22].contains(&i) {
                                assert!((0.0..=1.0 + 1e-9).contains(&x), "{} = {x}", NAMES[i]);
                            }
                        }
                    }
                    let v = ev.evaluate(&s);
                    assert!((v.iter().sum::<f64>() - 1.0).abs() < 1e-9);
                    assert!(v.iter().zip(&s.alive).all(|(x, &a)| a || *x == 0.0));
                }
                let legal = s.legal_actions();
                s.apply(*r.choose(&legal).unwrap(), &mut dice, &mut ()).unwrap();
            }
        }
    }
}
