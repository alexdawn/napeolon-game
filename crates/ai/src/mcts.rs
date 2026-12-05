//! Plain multiplayer Monte Carlo Tree Search: the simple baseline.
//!
//! - **Multiplayer:** every node stores reward from the point of view of the player who chose
//!   the move into it, and UCT picks children by that player's reward. That is MaxN-style
//!   ("everyone maximises their own share"). `backup = "paranoid"` makes opponents minimise
//!   the searching player's reward instead.
//! - **Chance:** open loop. Nodes are keyed by action sequence, not by state. Every iteration
//!   re-simulates from the root with freshly sampled dice, so a node's statistics average over
//!   battle outcomes. Children not legal in the current sample are skipped (availability counts).
//! - **Rollouts:** play a policy (`rollout_policy`: `aggressive` by default, `greedy` or
//!   `random`, each step replaced by a random coarse action with probability
//!   `rollout_epsilon`) for `rollout_turns` player-turns, then score the position with a cheap
//!   evaluation (shares of territory, armies and income).
//! - **Priors:** optionally (`selection = "puct"` or `expansion = "prior"`), `greedy` scores a
//!   node's actions the first time each is seen, and a softmax turns the scores into priors.
//!   PUCT selects by `Q + c_puct * P * sqrt(avail) / (1 + n)`; under UCT the priors only order
//!   expansion. In open loop the legal set varies with the sampled dice, so each action's prior
//!   comes from the sample in which it was first seen.
//! - **Actions:** `coarse_actions` cuts the branching factor. It places the whole pool at once
//!   on border territories, uses blitzes only (with P(win) at least `min_blitz_p`), keeps only
//!   the best card trade (or with `trade_sets = "distinct"`, the best per distinct army value),
//!   and only fortifies interior stacks to borders.
//! - **Cards:** placing the pool instead of trading is how the tree holds cards. Greedy's prior
//!   for trading is about 1, so `trade_prior` can soften it; `rollout_trade` lets rollout players
//!   hold until forced (or until a full-value set); and `w_cards` credits cards in hand in the
//!   evaluation, without which holding always looks worse at the horizon.
//!
//! No tree reuse, transposition table or parallelism yet. Those come later as separate,
//! measurable steps.

use crate::baseline::AggressiveAgent;
use crate::greedy::{GreedyAgent, GreedyConfig};
use crate::features::LearnedEval;
use crate::util::{best_trade, fmt_action, hand_armies, is_border};
use crate::{ActContext, Agent, Candidate, Decision, PlanNode, Trace};
use engine::battle::{BlitzMethod, BlitzSampler, SampledDice};
use engine::cards::{self, CardBonus};
use engine::{Action, GameState, Observation, Phase, PlayerId, Rng};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// One shared outcome table for all MCTS agents and threads (filled lazily, thread-safe).
fn sampler() -> &'static BlitzSampler {
    static S: OnceLock<BlitzSampler> = OnceLock::new();
    S.get_or_init(|| BlitzSampler::new(60))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Backup {
    /// Each player maximises their own reward.
    Maxn,
    /// Opponents minimise the searching player's reward.
    Paranoid,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RolloutPolicy {
    Aggressive,
    Greedy,
    /// Uniform over the coarse action set.
    Random,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Selection {
    /// UCB1 on open-loop availability counts; every legal child is tried before any repeats.
    Uct,
    /// AlphaZero-style PUCT with greedy priors; children need not all be tried.
    Puct,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Expansion {
    /// Pick an untried action uniformly at random (UCT only).
    Random,
    /// Pick the untried action with the highest greedy prior (UCT only).
    Prior,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Eval {
    /// Weighted shares of territory, armies and income.
    Shares,
    /// Shares plus region progress (greedy-style features), see `evaluate`.
    Regions,
    /// Win probabilities from a conditional logit over position features
    /// (`features::LearnedEval`), fitted to logged games by `tools/fit_eval.py`. Weights come
    /// from `eval_file`, or the built-in fit.
    Learned,
}

/// Which card trades the tree offers (under `coarse_actions`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TradeSets {
    /// Only the most valuable set (`util::best_trade`).
    Best,
    /// The best set for each distinct number of armies it would give (set value plus the
    /// territory bonus), so under fixed values the tree can choose a small set or a big one.
    Distinct,
}

/// When rollout players trade cards.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RolloutTrade {
    /// Whenever a set is available (what every baseline policy does).
    Always,
    /// Only when forced (hand at the forced-trade size, or after an elimination).
    Forced,
    /// When forced, or when the best set is worth the most a set can be worth (10 under fixed
    /// values; under escalating values every set is worth the same, so this is `always`).
    FullValue,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MctsConfig {
    /// Iterations per decision (reproducible budget).
    pub iterations: u64,
    /// Optional wall-clock cap per decision, in ms (not reproducible; for interactive play).
    pub time_ms: Option<u64>,
    /// UCT exploration constant (rewards are in [0, 1]).
    pub exploration: f64,
    /// Player-turns of rollout after leaving the tree, before evaluating.
    pub rollout_turns: u32,
    pub rollout_policy: RolloutPolicy,
    /// Probability of playing a uniformly random coarse action instead of the policy's.
    pub rollout_epsilon: f64,
    pub selection: Selection,
    pub expansion: Expansion,
    /// Softmax temperature turning greedy scores into priors.
    pub prior_temperature: f64,
    /// PUCT exploration constant.
    pub c_puct: f64,
    /// Card trades offered in the tree.
    pub trade_sets: TradeSets,
    /// Prior for trades when they compete with placements. `None` keeps greedy's (the best
    /// trade scores `TRADE_SCORE`, far above any placement, so its prior is about 1). With
    /// `Some(m)`, a trade scores the best placement's score plus `m`, plus `ARMY_SCORE` per
    /// army it gives beyond the best offered trade: 0 makes holding and trading equally likely
    /// a priori.
    pub trade_prior: Option<f64>,
    /// When rollout players trade.
    pub rollout_trade: RolloutTrade,
    pub backup: Backup,
    pub coarse_actions: bool,
    pub min_blitz_p: f64,
    /// Evaluation weights on each player's share of territories, armies, income.
    pub w_territory: f64,
    pub w_armies: f64,
    pub w_income: f64,
    pub eval: Eval,
    /// Weight on region-bonus share under `eval = "regions"`.
    pub w_regions: f64,
    /// Cards in hand count as this fraction of the armies they are expected to give (added to
    /// the army share). 0 (the default) ignores cards, which biases search towards trading.
    pub w_cards: f64,
    /// Weights JSON for `eval = "learned"` (as written by `tools/fit_eval.py --out`). `None`
    /// uses the built-in weights.
    pub eval_file: Option<String>,
    /// Multiplies the learned evaluation's utilities before the softmax (1 = as fitted;
    /// lower flattens the win probabilities).
    pub eval_scale: f64,
    /// Keep the chosen move's subtree as the next root while the next decision is still ours
    /// in the same turn (open loop: its statistics average over the dice, as at the root).
    /// The iteration budget is spent on top of the reused visits.
    pub reuse_tree: bool,
}

impl Default for MctsConfig {
    fn default() -> Self {
        MctsConfig {
            iterations: 500,
            time_ms: None,
            exploration: 0.7,
            rollout_turns: 4,
            rollout_policy: RolloutPolicy::Aggressive,
            rollout_epsilon: 0.0,
            selection: Selection::Uct,
            expansion: Expansion::Random,
            prior_temperature: 1.0,
            c_puct: 1.5,
            trade_sets: TradeSets::Best,
            trade_prior: None,
            rollout_trade: RolloutTrade::Always,
            backup: Backup::Maxn,
            coarse_actions: true,
            min_blitz_p: 0.3,
            w_territory: 1.0,
            w_armies: 1.0,
            w_income: 1.0,
            eval: Eval::Shares,
            w_regions: 1.0,
            w_cards: 0.0,
            eval_file: None,
            eval_scale: 1.0,
            reuse_tree: false,
        }
    }
}

struct Node {
    action: Action,
    /// Player who chose `action` (whose reward this node accumulates).
    player: PlayerId,
    /// Turn number in which the action was taken (for depth stats and plan display).
    turn: u32,
    visits: u32,
    /// How often this child was legal when its parent was visited (open-loop UCT).
    avail: u32,
    reward: f64,
    /// Greedy prior (0 when priors are off).
    prior: f32,
    children: Vec<u32>,
}

impl Node {
    fn new(action: Action, player: PlayerId, turn: u32, avail: u32, prior: f32) -> Self {
        Node { action, player, turn, visits: 0, avail, reward: 0.0, prior, children: Vec::new() }
    }
}

/// Prior score per army of difference between trades under `trade_prior` (greedy's default
/// cost of losing one army, so on the same scale as its territory values).
pub const ARMY_SCORE: f64 = 0.15;

fn is_naval(a: &Action) -> bool {
    matches!(
        a,
        Action::Build { .. }
            | Action::Load { .. }
            | Action::MoveShip { .. }
            | Action::Unload { .. }
            | Action::MoveGroup { .. }
            | Action::UnloadGroup { .. }
            | Action::Embark { .. }
            | Action::JoinGroup { .. }
    )
}

fn is_trade(a: &Action) -> bool {
    matches!(a, Action::TradeCards { .. })
}

/// Armies trading `idx` would give the current player: the set's value plus the territory bonus.
fn trade_gain(s: &GameState, idx: [u8; 3]) -> u32 {
    let p = s.current;
    let hand = &s.hands[p as usize];
    let set = [hand[idx[0] as usize], hand[idx[1] as usize], hand[idx[2] as usize]];
    let value = match s.rules.card_bonus {
        CardBonus::Escalating => cards::escalating_value(s.trades),
        CardBonus::Fixed => cards::set_value_fixed(set).unwrap_or(0),
        CardBonus::None => 0,
    };
    let owned = set.iter().filter_map(|c| c.territory).any(|t| s.owner[t as usize] == p);
    value + if owned { s.rules.card_territory_bonus } else { 0 }
}

/// Softmax of `scores / temperature` into `out`.
fn softmax(scores: &[(Action, f64)], temperature: f64, out: &mut Vec<f64>) {
    let t = temperature.max(1e-6);
    let m = scores.iter().map(|x| x.1).fold(f64::MIN, f64::max);
    out.clear();
    out.extend(scores.iter().map(|x| ((x.1 - m) / t).exp()));
    let z: f64 = out.iter().sum();
    for p in out.iter_mut() {
        *p /= z;
    }
}

/// Per-decision search statistics, written to the trace and summed over a game.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SearchStats {
    pub iterations: u64,
    pub nodes: usize,
    /// Decisions from the root to the deepest tree node.
    pub max_tree_depth: u32,
    pub mean_tree_depth: f64,
    /// Player-turns beyond the current one reached inside the tree (max and mean).
    pub max_tree_turns: u32,
    pub mean_tree_turns: f64,
    /// Player-turns beyond the current one reached by the end of rollouts (mean).
    pub mean_horizon_turns: f64,
    pub root_children: usize,
    pub time_us: u64,
    /// Root visits carried over from the previous decision (`reuse_tree`).
    #[serde(skip_serializing_if = "is_zero")]
    pub reused_visits: u32,
}

fn is_zero(x: &u32) -> bool {
    *x == 0
}

pub struct MctsAgent {
    cfg: MctsConfig,
    rng: Rng,
    me: PlayerId,
    nodes: Vec<Node>,
    /// Rollout policy and prior source.
    greedy: GreedyAgent,
    /// Totals over the game, for analysis.
    pub game_stats: Vec<SearchStats>,
    /// Evaluation for `eval = "learned"`.
    learned: Option<LearnedEval>,
    /// `reuse_tree`: the node to re-root at for our next decision, and the turn it belongs to.
    reuse: Option<(u32, u32)>,
}

impl MctsAgent {
    pub fn new(cfg: MctsConfig) -> Self {
        Self::try_new(cfg).unwrap_or_else(|e| panic!("{e}"))
    }

    /// Like `new`, but reports a bad `eval_file` instead of panicking.
    pub fn try_new(cfg: MctsConfig) -> Result<Self, String> {
        let learned = match (cfg.eval, &cfg.eval_file) {
            (Eval::Learned, Some(f)) => Some(LearnedEval::from_file(f)?.scaled(cfg.eval_scale)),
            (Eval::Learned, None) => Some(LearnedEval::builtin().scaled(cfg.eval_scale)),
            _ => None,
        };
        Ok(MctsAgent {
            learned,
            reuse: None,
            cfg,
            rng: Rng::new(0),
            me: 0,
            nodes: Vec::new(),
            greedy: GreedyAgent::new(GreedyConfig::default()),
            game_stats: Vec::new(),
        })
    }

    /// Reduced action set used inside the tree (and at the root).
    fn actions(&self, s: &GameState, out: &mut Vec<Action>, scratch: &mut Vec<Action>) {
        s.legal_actions_into(scratch);
        if !self.cfg.coarse_actions {
            out.clear();
            out.extend_from_slice(scratch);
            return;
        }
        out.clear();
        let odds = sampler().odds();
        let trade = match self.cfg.trade_sets {
            TradeSets::Best => best_trade(s, scratch),
            TradeSets::Distinct => {
                self.distinct_trades(s, scratch, out);
                None
            }
        };
        // Uprisings: the heuristic garrison against a likely uprising (one unit, wherever
        // placing is allowed) is offered besides the full-pool placements.
        let garrison = if trade.is_none() { crate::util::uprising_garrison_action(s, scratch) } else { None };
        // Diplomacy: the heuristic's offer, subsidy and treaty break (or none of them).
        let offer = if trade.is_none() { crate::diplomacy::propose_action(s, scratch, None, self.greedy.humans) } else { None };
        let breaking = self.greedy.break_action(s, scratch);
        let subsidy = if trade.is_none() { crate::util::subsidy_action(s, scratch, None) } else { None };
        if let Some(a) = subsidy.filter(|a| !scratch.contains(a)) {
            out.push(a);
        }
        // Naval actions: those greedy's naval play and landing plans consider (they score above
        // `IGNORED_SCORE`), group joins included. Unfiltered, the search bought transports it
        // never used (15 a game) and sailed armies without escort.
        let naval: Vec<Action> = scratch.iter().copied().filter(is_naval).collect();
        let mut naval_keep: Vec<Action> = Vec::new();
        if !naval.is_empty() {
            let mut sc = Vec::new();
            self.greedy.score_actions(s, &naval, &mut sc);
            naval_keep.extend(sc.iter().filter(|x| x.1 > crate::greedy::IGNORED_SCORE).map(|x| x.0));
        }
        for &a in scratch.iter() {
            // Uprisings: liberating rebels who side with us is free, whatever the odds.
            let keep = s.liberation_target(&a).is_some() || Some(a) == garrison || match a {
                Action::TradeCards { .. } => Some(a) == trade,
                Action::Place { territory, count } => {
                    // City-only recruiting: every city (they are few), with all the pool
                    // buys there.
                    let city = s.city_recruiting() && s.phase != Phase::SetupPlace;
                    let full = s.phase == Phase::SetupPlace || count == s.pool || (city && count == s.place_cap(territory));
                    full && (city || is_border(s, territory))
                }
                Action::Attack { .. } => false,
                Action::Blitz { from, to } => {
                    odds.p_win(s.armies[from as usize] - 1, s.defence_armies(to)) >= self.cfg.min_blitz_p
                }
                Action::Fortify { from, to, count } => {
                    count == s.armies[from as usize] - 1 && !is_border(s, from) && is_border(s, to)
                }
                Action::EndAttack | Action::EndTurn | Action::Occupy { .. } => true,
                // Naval actions: greedy's choices (above); typed loads and splits are left to
                // the rollout policy.
                Action::Build { .. }
                | Action::Load { .. }
                | Action::MoveShip { .. }
                | Action::Unload { .. }
                | Action::MoveGroup { .. }
                | Action::UnloadGroup { .. }
                | Action::Embark { .. }
                | Action::JoinGroup { .. } => naval_keep.contains(&a),
                Action::LoadUnits { .. } | Action::SplitShip { .. } => false,
                // Treasury: offered, so the search can decide when to save.
                Action::Bank => true,
                // Marshal actions: marches greedy finds useful (attacks it would make, steps
                // towards targets or out of starvation), and the level greedy would take.
                Action::MarchArmy { marshal, to } => self.greedy.march_score(s, marshal, to).is_some(),
                Action::LevelUp { .. } => self.greedy.best_level_up(s, scratch) == Some(a),
                Action::ContinueBattle | Action::RetreatBattle | Action::JoinBattle { .. } => true,
                // Unit types: MCTS plays infantry only, with default mixes.
                Action::Raise { .. } | Action::OccupyUnits { .. } | Action::FortifyUnits { .. } => false,
                // Scenario reforms: offered, so the search can decide when.
                Action::Reform => true,
                // Domestic unrest: paying what keeps this turn safe, or not (a revolt).
                Action::Appease { amount } => amount == s.appease_needed(s.current),
                // Subsidies: the heuristic's choice (attitude-blind here), or none.
                Action::Subsidy { .. } => subsidy == Some(a),
                Action::Offer { .. } => offer == Some(a),
                Action::Respond { .. } | Action::Counter { .. } | Action::AccessEnd { .. } => true,
                Action::BreakTreaty { .. } => breaking == Some(a),
                Action::MarchThrough { marshal, to, .. } => self.greedy.march_through_score(s, marshal, to).is_some(),
            };
            if keep {
                out.push(a);
            }
        }
        // Forage limits: also offer greedy's split placement (part of the pool, decided again
        // with the rest) on each border territory.
        if s.rules.forage.enabled && matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade) && trade.is_none() {
            let city = s.city_recruiting();
            for t in s.owned_by(s.current).filter(|&t| if city { s.place_cap(t) > 0 } else { is_border(s, t) }) {
                let count = self.greedy.place_count(s, t, s.pool);
                if count < s.pool && count > 0 {
                    let a = Action::Place { territory: t, count };
                    if !out.contains(&a) {
                        out.push(a);
                    }
                }
            }
        }
        if out.is_empty() {
            out.extend_from_slice(scratch);
        }
    }

    /// Push the best trade (by `best_trade`'s ranking) for each distinct `trade_gain`.
    fn distinct_trades(&self, s: &GameState, legal: &[Action], out: &mut Vec<Action>) {
        let p = s.current;
        let hand = &s.hands[p as usize];
        // (gain, rank, action); rank as in `best_trade`, last maximum wins on ties.
        let mut best: Vec<(u32, u32, Action)> = Vec::new();
        for &a in legal {
            if let Action::TradeCards { cards: idx } = a {
                let set = [hand[idx[0] as usize], hand[idx[1] as usize], hand[idx[2] as usize]];
                let owned = set.iter().filter_map(|c| c.territory).any(|t| s.owner[t as usize] == p) as u32;
                let rank = cards::set_value_fixed(set).unwrap_or(0) * 10 + owned;
                let gain = trade_gain(s, idx);
                match best.iter_mut().find(|b| b.0 == gain) {
                    Some(b) if rank >= b.1 => *b = (gain, rank, a),
                    Some(_) => {}
                    None => best.push((gain, rank, a)),
                }
            }
        }
        best.sort_by_key(|b| std::cmp::Reverse(b.0));
        out.extend(best.iter().map(|b| b.2));
    }

    /// Greedy priors for `acts` into `priors` (softmax), applying `trade_prior`.
    fn priors(&self, s: &GameState, acts: &[Action], scored: &mut Vec<(Action, f64)>, priors: &mut Vec<f64>) {
        match self.cfg.trade_prior {
            Some(margin) if acts.iter().any(is_trade) => {
                // Score placements as if no trade were available (greedy ignores them otherwise).
                let others: Vec<Action> = acts.iter().copied().filter(|a| !is_trade(a)).collect();
                let mut other_scores = Vec::new();
                self.greedy.score_actions(s, &others, &mut other_scores);
                let top = other_scores.iter().map(|x| x.1).fold(f64::MIN, f64::max);
                let top = if other_scores.is_empty() { 0.0 } else { top };
                let gain = |a: &Action| match a {
                    Action::TradeCards { cards } => trade_gain(s, *cards) as f64,
                    _ => 0.0,
                };
                let best_gain = acts.iter().filter(|a| is_trade(a)).map(gain).fold(f64::MIN, f64::max);
                let mut rest = other_scores.into_iter();
                scored.clear();
                for a in acts {
                    if is_trade(a) {
                        scored.push((*a, top + margin + ARMY_SCORE * (gain(a) - best_gain)));
                    } else {
                        scored.push(rest.next().expect("one score per non-trade action"));
                    }
                }
            }
            _ => self.greedy.score_actions(s, acts, scored),
        }
        softmax(scored, self.cfg.prior_temperature, priors);
    }

    /// Should a rollout player skip the trades on offer (see `RolloutTrade`)?
    fn rollout_holds(&self, s: &GameState) -> bool {
        if self.cfg.rollout_trade == RolloutTrade::Always || s.phase != Phase::Reinforce {
            return false;
        }
        let hand = &s.hands[s.current as usize];
        if hand.len() >= s.rules.forced_trade_hand {
            return false;
        }
        match self.cfg.rollout_trade {
            RolloutTrade::Always => false,
            RolloutTrade::Forced => true,
            RolloutTrade::FullValue => {
                s.rules.card_bonus == CardBonus::Fixed
                    && cards::valid_sets(hand)
                        .iter()
                        .filter_map(|i| {
                            cards::set_value_fixed([hand[i[0] as usize], hand[i[1] as usize], hand[i[2] as usize]])
                        })
                        .max()
                        .is_some_and(|v| v < 10)
            }
        }
    }

    /// Reward vector in [0, 1]: 1 for the winner of a finished game, otherwise a weighted share.
    fn evaluate(&self, s: &GameState) -> Vec<f64> {
        let np = s.num_players as usize;
        if let Some(r) = &s.result {
            if let Some(w) = r.winner {
                return (0..np).map(|p| (p == w as usize) as u8 as f64).collect();
            }
        }
        if let Some(l) = &self.learned {
            return l.evaluate(s);
        }
        let st = s.stats();
        let tot = |v: &[u32]| v.iter().sum::<u32>().max(1) as f64;
        let (tt, mut ta, ti) = (tot(&st.territories), tot(&st.armies), tot(&st.income));
        // Cards in hand as expected armies (only computed when weighted, so the default
        // evaluation is bit-for-bit unchanged).
        let card_armies: Vec<f64> = if self.cfg.w_cards > 0.0 {
            let v: Vec<f64> = (0..np as PlayerId)
                .map(|p| if st.alive[p as usize] { self.cfg.w_cards * hand_armies(s, p) } else { 0.0 })
                .collect();
            ta += v.iter().sum::<f64>();
            v
        } else {
            Vec::new()
        };
        // Region progress: sum over regions of bonus * share^2 (rewards concentration, and
        // equals the full bonus for a completed region), as a share of all players' totals.
        let (w_reg, reg) = match self.cfg.eval {
            Eval::Shares | Eval::Learned => (0.0, Vec::new()),
            Eval::Regions => {
                let mut reg = vec![0.0; np];
                let mut cnt = vec![0u32; np];
                for r in 0..s.map.num_regions() as u16 {
                    let members = s.map.region_members(r);
                    cnt.iter_mut().for_each(|c| *c = 0);
                    for &t in members {
                        cnt[s.owner[t as usize] as usize] += 1;
                    }
                    let bonus = s.map.region_bonus(r) as f64;
                    for p in 0..np {
                        let share = cnt[p] as f64 / members.len() as f64;
                        reg[p] += bonus * share * share;
                    }
                }
                let tot: f64 = reg.iter().sum();
                if tot > 0.0 {
                    reg.iter_mut().for_each(|x| *x /= tot);
                }
                (self.cfg.w_regions, reg)
            }
        };
        // Victory cities (scenarios): VP share, weighted like income (no extra config, so
        // other games evaluate as before).
        let vp_total = s.vp_total() as f64;
        let w_vp = if vp_total > 0.0 { self.cfg.w_income } else { 0.0 };
        let wsum = self.cfg.w_territory + self.cfg.w_armies + self.cfg.w_income + w_reg + w_vp;
        (0..np)
            .map(|p| {
                // Minor powers (scenarios) are not a side that can win.
                if !st.alive[p] || s.is_minor(p as PlayerId) {
                    return 0.0;
                }
                let r = if w_reg > 0.0 { w_reg * reg[p] } else { 0.0 };
                (self.cfg.w_territory * st.territories[p] as f64 / tt
                    + self.cfg.w_armies * (st.armies[p] as f64 + card_armies.get(p).copied().unwrap_or(0.0)) / ta
                    + self.cfg.w_income * st.income[p] as f64 / ti
                    + if w_vp > 0.0 { w_vp * s.vp(p as PlayerId) as f64 / vp_total } else { 0.0 }
                    + r)
                    / wsum
            })
            .collect()
    }

    fn search(&mut self, root: &GameState, ctx: &ActContext) -> (Action, Option<Trace>) {
        let t0 = Instant::now();
        let deadline = self.cfg.time_ms.map(Duration::from_millis).or(ctx.budget.time).map(|d| t0 + d);
        let iterations = ctx.budget.iterations.unwrap_or(self.cfg.iterations).max(1);
        let root_turn = root.turn;
        let mut stats = SearchStats::default();
        match self.reuse.take() {
            Some((c, turn)) if self.cfg.reuse_tree && turn == root_turn && root.current == self.me => {
                self.reroot(c);
                stats.reused_visits = self.nodes[0].visits;
            }
            _ => {
                self.nodes.clear();
                self.nodes.push(Node::new(Action::EndTurn, root.current, root_turn, 0, 0.0));
            }
        }
        let (mut sum_depth, mut sum_turns, mut sum_horizon) = (0u64, 0u64, 0u64);
        let (mut acts, mut scratch, mut legal_children) = (Vec::new(), Vec::new(), Vec::new());
        let mut path: Vec<u32> = Vec::new();
        let (mut untried, mut scored, mut priors): (Vec<usize>, Vec<(Action, f64)>, Vec<f64>) =
            (Vec::new(), Vec::new(), Vec::new());
        let quiet = ActContext::default();
        // Attitudes: back up each player's utility (its own β, public) instead of its P(win),
        // and let the greedy priors and rollouts weigh targets by each mover's attitudes.
        let att = ctx.attitudes.clone();
        self.greedy.att = att.clone();
        let mut util = Vec::new();
        // Difficulty toward humans: root actions that attack a human are credited less
        // (`AttitudeView::root_penalty`; 0 unless a human seat's difficulty sets mcts_mercy).
        let root_penalty = |a: &Action| -> f64 {
            let Some(v) = &att else { return 0.0 };
            let to = match *a {
                Action::Attack { to, .. } | Action::Blitz { to, .. } | Action::Unload { to, .. } | Action::MarchArmy { to, .. } => to,
                _ => return 0.0,
            };
            let owner = root.owner[to as usize];
            if owner == self.me { 0.0 } else { v.root_penalty(self.me, owner) }
        };

        let mut it = 0;
        while it < iterations {
            if let Some(d) = deadline {
                if it > 0 && Instant::now() >= d {
                    break;
                }
            }
            it += 1;
            let iter_seed = self.rng.next_u64();
            let mut s = root.clone();
            let mut dice = SampledDice { sampler: sampler(), rng: Rng::new(iter_seed), method: BlitzMethod::Alias };
            // Separate stream for rollout randomness, so the default config draws exactly as before.
            let mut rrng = Rng::new(iter_seed ^ 0x9E37_79B9_7F4A_7C15);
            path.clear();
            path.push(0);
            let mut node = 0u32;

            // Selection / expansion.
            while !s.is_over() {
                // Offers: the responder answers by the heuristic, with no tree node.
                if matches!(s.phase, Phase::Respond | Phase::AccessEnd) {
                    s.legal_actions_into(&mut scratch);
                    let a = crate::diplomacy::interlude_action(&s, &scratch, att.as_deref(), self.greedy.humans).unwrap_or(scratch[0]);
                    s.apply(a, &mut dice, &mut ()).expect("response legal");
                    continue;
                }
                // Minor powers (scenarios) play their fixed policy, with no tree node.
                if s.is_minor(s.current) {
                    s.legal_actions_into(&mut scratch);
                    let a = crate::minor::choose(&s, &scratch);
                    s.apply(a, &mut dice, &mut ()).expect("minor action legal");
                    continue;
                }
                self.actions(&s, &mut acts, &mut scratch);
                if self.cfg.selection == Selection::Puct {
                    // Add every action seen for the first time, with its prior from this sample.
                    let nid = node as usize;
                    let unseen = acts
                        .iter()
                        .any(|a| !self.nodes[nid].children.iter().any(|&c| self.nodes[c as usize].action == *a));
                    if unseen {
                        self.priors(&s, &acts, &mut scored, &mut priors);
                        for (i, &a) in acts.iter().enumerate() {
                            if !self.nodes[nid].children.iter().any(|&c| self.nodes[c as usize].action == a) {
                                let id = self.nodes.len() as u32;
                                self.nodes.push(Node::new(a, s.current, s.turn, 0, priors[i] as f32));
                                self.nodes[nid].children.push(id);
                            }
                        }
                    }
                    legal_children.clear();
                    legal_children.extend(
                        self.nodes[nid].children.iter().copied().filter(|&c| acts.contains(&self.nodes[c as usize].action)),
                    );
                    // Unvisited children take the mean value of their visited siblings.
                    let (mut rsum, mut vsum) = (0.0, 0u32);
                    for &ch in &legal_children {
                        let n = &mut self.nodes[ch as usize];
                        n.avail += 1;
                        rsum += n.reward;
                        vsum += n.visits;
                    }
                    let fpu = if vsum > 0 { rsum / vsum as f64 } else { 0.5 };
                    let mut best = (f64::MIN, legal_children[0]);
                    for &ch in &legal_children {
                        let n = &self.nodes[ch as usize];
                        let q = if n.visits == 0 { fpu } else { n.reward / n.visits as f64 };
                        let u = q + self.cfg.c_puct * n.prior as f64 * (n.avail as f64).sqrt() / (1.0 + n.visits as f64);
                        if u > best.0 {
                            best = (u, ch);
                        }
                    }
                    node = best.1;
                    let a = self.nodes[node as usize].action;
                    s.apply(a, &mut dice, &mut ()).expect("child action legal in this sample");
                    path.push(node);
                    if self.nodes[node as usize].visits == 0 {
                        break; // Newly expanded: roll out from here.
                    }
                    continue;
                }
                // UCT: untried actions first.
                untried.clear();
                untried.extend(acts.iter().enumerate().filter(|(_, a)| {
                    !self.nodes[node as usize].children.iter().any(|&c| self.nodes[c as usize].action == **a)
                }).map(|(i, _)| i));
                if !untried.is_empty() {
                    let (pick, prior) = match self.cfg.expansion {
                        Expansion::Random => (untried[self.rng.below(untried.len() as u32) as usize], 0.0),
                        Expansion::Prior => {
                            self.priors(&s, &acts, &mut scored, &mut priors);
                            let mut best = untried[0];
                            for &i in &untried[1..] {
                                if priors[i] > priors[best] {
                                    best = i;
                                }
                            }
                            (best, priors[best] as f32)
                        }
                    };
                    let a = acts[pick];
                    let id = self.nodes.len() as u32;
                    self.nodes.push(Node::new(a, s.current, s.turn, 1, prior));
                    // Mark the other legal siblings as available.
                    for i in 0..self.nodes[node as usize].children.len() {
                        let c = self.nodes[node as usize].children[i] as usize;
                        if acts.contains(&self.nodes[c].action) {
                            self.nodes[c].avail += 1;
                        }
                    }
                    self.nodes[node as usize].children.push(id);
                    s.apply(a, &mut dice, &mut ()).expect("tree action legal");
                    path.push(id);
                    break;
                }
                // All legal actions expanded: UCT over the ones legal in this sample.
                legal_children.clear();
                legal_children.extend(
                    self.nodes[node as usize].children.iter().copied().filter(|&c| acts.contains(&self.nodes[c as usize].action)),
                );
                let c = self.cfg.exploration;
                let mut best = (f64::MIN, legal_children[0]);
                for &ch in &legal_children {
                    let n = &mut self.nodes[ch as usize];
                    n.avail += 1;
                    let mean = n.reward / n.visits.max(1) as f64;
                    // (Under paranoid, opponents' nodes store 1 - my reward, so they minimise mine.)
                    let u = mean + c * ((n.avail as f64).ln() / n.visits.max(1) as f64).sqrt();
                    if u > best.0 {
                        best = (u, ch);
                    }
                }
                node = best.1;
                let a = self.nodes[node as usize].action;
                s.apply(a, &mut dice, &mut ()).expect("child action legal in this sample");
                path.push(node);
            }

            // Depth stats for the tree phase.
            let depth = path.len() as u32 - 1;
            let tree_turns = s.turn - root_turn;
            stats.max_tree_depth = stats.max_tree_depth.max(depth);
            stats.max_tree_turns = stats.max_tree_turns.max(tree_turns);
            sum_depth += depth as u64;
            sum_turns += tree_turns as u64;

            // Rollout. With minor powers, the horizon counts major powers' turns only, and
            // minors play their fixed policy.
            let stop_turn = s.turn + self.cfg.rollout_turns;
            let minors = s.scenario.as_ref().is_some_and(|sc| sc.majors() < sc.seats());
            let (mut major_turns, mut last_turn) = (0u32, s.turn);
            while !s.is_over() && if minors { major_turns < self.cfg.rollout_turns } else { s.turn < stop_turn } {
                if minors && s.is_minor(s.current) {
                    s.legal_actions_into(&mut scratch);
                    let a = crate::minor::choose(&s, &scratch);
                    s.apply(a, &mut dice, &mut ()).expect("minor action legal");
                    if s.turn != last_turn {
                        last_turn = s.turn;
                        major_turns += !s.is_minor(s.current) as u32;
                    }
                    continue;
                }
                let eps = self.cfg.rollout_epsilon > 0.0 && rrng.f64() < self.cfg.rollout_epsilon;
                let hold = self.rollout_holds(&s);
                let a = if eps || self.cfg.rollout_policy == RolloutPolicy::Random {
                    self.actions(&s, &mut acts, &mut scratch);
                    if hold {
                        acts.retain(|a| !is_trade(a));
                    }
                    acts[rrng.below(acts.len() as u32) as usize]
                } else {
                    s.legal_actions_into(&mut scratch);
                    if hold {
                        scratch.retain(|a| !is_trade(a));
                    }
                    match self.cfg.rollout_policy {
                        RolloutPolicy::Greedy => self.greedy.choose(&s, &scratch),
                        _ => AggressiveAgent.act(s.observe(s.current), &scratch, &quiet).action,
                    }
                };
                s.apply(a, &mut dice, &mut ()).expect("rollout action legal");
                if minors && s.turn != last_turn {
                    last_turn = s.turn;
                    major_turns += !s.is_minor(s.current) as u32;
                }
            }
            sum_horizon += (s.turn - root_turn) as u64;

            // Backpropagation.
            let mut r = self.evaluate(&s);
            if let Some(v) = &att {
                v.utilities(&r, &mut util);
                std::mem::swap(&mut r, &mut util);
            }
            let pen = if path.len() > 1 { root_penalty(&self.nodes[path[1] as usize].action) } else { 0.0 };
            for (depth, &id) in path.iter().enumerate() {
                if depth == 1 {
                    self.nodes[id as usize].reward -= pen;
                }
                let n = &mut self.nodes[id as usize];
                n.visits += 1;
                n.reward += match self.cfg.backup {
                    Backup::Maxn => r[n.player as usize],
                    Backup::Paranoid => {
                        if n.player == self.me {
                            r[self.me as usize]
                        } else {
                            1.0 - r[self.me as usize]
                        }
                    }
                };
            }
        }

        stats.iterations = it;
        stats.nodes = self.nodes.len();
        stats.mean_tree_depth = sum_depth as f64 / it as f64;
        stats.mean_tree_turns = sum_turns as f64 / it as f64;
        stats.mean_horizon_turns = sum_horizon as f64 / it as f64;
        stats.root_children = self.nodes[0].children.len();
        stats.time_us = t0.elapsed().as_micros() as u64;

        // Most-visited root child that is legal in the real state.
        let real_legal = root.legal_actions();
        let mut kids: Vec<u32> = self.nodes[0].children.clone();
        kids.retain(|&c| root.check(&self.nodes[c as usize].action).is_ok());
        kids.sort_by_key(|&c| std::cmp::Reverse(self.nodes[c as usize].visits));
        let action = kids.first().map(|&c| self.nodes[c as usize].action).unwrap_or(real_legal[0]);
        if self.cfg.reuse_tree {
            self.reuse = kids.first().map(|&c| (c, root_turn));
        }

        let trace = ctx.trace.then(|| Trace {
            summary: Some(format!(
                "{} — {} iterations, tree reaches {} turns ahead (mean {:.1}), rollouts to {:.1}",
                fmt_action(root, &action),
                it,
                stats.max_tree_turns,
                stats.mean_tree_turns,
                stats.mean_horizon_turns
            )),
            candidates: kids
                .iter()
                .take(8)
                .map(|&c| {
                    let n = &self.nodes[c as usize];
                    Candidate {
                        action: n.action,
                        score: n.reward / n.visits.max(1) as f64,
                        note: Some(format!("{} visits", n.visits)),
                    }
                })
                .collect(),
            plan: Some(self.principal_variation(root)),
            stats: Some(json!(stats)),
        });
        self.game_stats.push(stats);
        (action, trace)
    }

    /// Make node `c`'s subtree the whole tree, with `c` as the root.
    fn reroot(&mut self, c: u32) {
        let mut order = vec![c];
        let mut i = 0;
        while i < order.len() {
            let id = order[i] as usize;
            order.extend(self.nodes[id].children.iter().copied());
            i += 1;
        }
        let mut new_id = vec![u32::MAX; self.nodes.len()];
        for (k, &old) in order.iter().enumerate() {
            new_id[old as usize] = k as u32;
        }
        let nodes: Vec<Node> = order
            .iter()
            .map(|&old| {
                let n = &self.nodes[old as usize];
                Node {
                    action: n.action,
                    player: n.player,
                    turn: n.turn,
                    visits: n.visits,
                    avail: n.avail,
                    reward: n.reward,
                    prior: n.prior,
                    children: n.children.iter().map(|&ch| new_id[ch as usize]).collect(),
                }
            })
            .collect();
        self.nodes = nodes;
    }

    /// Follow a move we made without searching (a forced move) down the reusable subtree.
    fn advance_reuse(&mut self, a: &Action) {
        if let Some((node, turn)) = self.reuse {
            self.reuse = self.nodes[node as usize]
                .children
                .iter()
                .copied()
                .find(|&c| self.nodes[c as usize].action == *a)
                .map(|c| (c, turn));
        }
    }

    /// Most-visited line through the tree, labelled with turn and player.
    fn principal_variation(&self, root: &GameState) -> PlanNode {
        let mut steps = Vec::new();
        let mut node = 0usize;
        while let Some(&best) = self.nodes[node].children.iter().max_by_key(|&&c| self.nodes[c as usize].visits) {
            let n = &self.nodes[best as usize];
            if n.visits < 2 {
                break;
            }
            steps.push(PlanNode::leaf(
                format!("T{} P{}: {}", n.turn, n.player, fmt_action(root, &n.action)),
                Some(format!("visits {}, value {:.3}", n.visits, n.reward / n.visits as f64)),
            ));
            node = best as usize;
        }
        PlanNode { label: format!("Principal variation ({} steps)", steps.len()), detail: None, children: steps }
    }
}

impl Agent for MctsAgent {
    fn kind(&self) -> &'static str {
        "mcts"
    }
    fn config(&self) -> serde_json::Value {
        serde_json::to_value(&self.cfg).unwrap()
    }
    fn new_game(&mut self, seat: PlayerId, _state: &GameState, seed: u64) {
        self.me = seat;
        self.rng = Rng::new(seed);
        self.game_stats.clear();
        self.reuse = None;
    }
    fn act(&mut self, obs: Observation, legal: &[Action], ctx: &ActContext) -> Decision {
        self.greedy.humans = ctx.humans;
        // Offers: answered by the heuristic rule, without search.
        if matches!(obs.state.phase, Phase::Respond | Phase::AccessEnd) {
            if let Some(a) = crate::diplomacy::interlude_action(obs.state, legal, ctx.attitudes.as_deref(), ctx.humans) {
                return Decision::new(a);
            }
        }
        // Forced moves need no search.
        if legal.len() == 1 {
            self.advance_reuse(&legal[0]);
            return Decision::new(legal[0]);
        }
        let (action, trace) = self.search(obs.state, ctx);
        Decision { action, trace }
    }
}
