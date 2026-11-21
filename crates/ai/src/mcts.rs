//! Plain multiplayer Monte Carlo Tree Search: the simple baseline.
//!
//! - **Multiplayer:** every node stores reward from the point of view of the player who chose
//!   the move into it, and UCT picks children by that player's reward. That is MaxN-style
//!   ("everyone maximises their own share"). `backup = "paranoid"` makes opponents minimise
//!   the searching player's reward instead.
//! - **Chance:** open loop. Nodes are keyed by action sequence, not by state. Every iteration
//!   re-simulates from the root with freshly sampled dice, so a node's statistics average over
//!   battle outcomes. Children not legal in the current sample are skipped (availability counts).
//! - **Rollouts:** play the `aggressive` policy for `rollout_turns` player-turns, then score
//!   the position with a cheap evaluation (shares of territory, armies and income).
//! - **Actions:** `coarse_actions` cuts the branching factor. It places the whole pool at once
//!   on border territories, uses blitzes only (with P(win) at least `min_blitz_p`), keeps only
//!   the best card trade, and only fortifies interior stacks to borders.
//!
//! No tree reuse, transposition table or parallelism yet. Those come later as separate,
//! measurable steps.

use crate::baseline::AggressiveAgent;
use crate::util::{best_trade, fmt_action, is_border};
use crate::{ActContext, Agent, Candidate, Decision, PlanNode, Trace};
use engine::battle::{BlitzMethod, BlitzSampler, SampledDice};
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MctsConfig {
    /// Iterations per decision (reproducible budget).
    pub iterations: u64,
    /// Optional wall-clock cap per decision, in ms (not reproducible; for interactive play).
    pub time_ms: Option<u64>,
    /// UCT exploration constant (rewards are in [0, 1]).
    pub exploration: f64,
    /// Player-turns of `aggressive` rollout after leaving the tree, before evaluating.
    pub rollout_turns: u32,
    pub backup: Backup,
    pub coarse_actions: bool,
    pub min_blitz_p: f64,
    /// Evaluation weights on each player's share of territories, armies, income.
    pub w_territory: f64,
    pub w_armies: f64,
    pub w_income: f64,
}

impl Default for MctsConfig {
    fn default() -> Self {
        MctsConfig {
            iterations: 500,
            time_ms: None,
            exploration: 0.7,
            rollout_turns: 4,
            backup: Backup::Maxn,
            coarse_actions: true,
            min_blitz_p: 0.3,
            w_territory: 1.0,
            w_armies: 1.0,
            w_income: 1.0,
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
    children: Vec<u32>,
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
}

pub struct MctsAgent {
    cfg: MctsConfig,
    rng: Rng,
    me: PlayerId,
    nodes: Vec<Node>,
    /// Totals over the game, for analysis.
    pub game_stats: Vec<SearchStats>,
}

impl MctsAgent {
    pub fn new(cfg: MctsConfig) -> Self {
        MctsAgent { cfg, rng: Rng::new(0), me: 0, nodes: Vec::new(), game_stats: Vec::new() }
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
        let trade = best_trade(s, scratch);
        for &a in scratch.iter() {
            let keep = match a {
                Action::TradeCards { .. } => Some(a) == trade,
                Action::Place { territory, count } => {
                    let full = s.phase == Phase::SetupPlace || count == s.pool;
                    full && is_border(s, territory)
                }
                Action::Attack { .. } => false,
                Action::Blitz { from, to } => {
                    odds.p_win(s.armies[from as usize] - 1, s.armies[to as usize]) >= self.cfg.min_blitz_p
                }
                Action::Fortify { from, to, count } => {
                    count == s.armies[from as usize] - 1 && !is_border(s, from) && is_border(s, to)
                }
                Action::EndAttack | Action::EndTurn | Action::Occupy { .. } => true,
            };
            if keep {
                out.push(a);
            }
        }
        if out.is_empty() {
            out.extend_from_slice(scratch);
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
        let st = s.stats();
        let tot = |v: &[u32]| v.iter().sum::<u32>().max(1) as f64;
        let (tt, ta, ti) = (tot(&st.territories), tot(&st.armies), tot(&st.income));
        let wsum = self.cfg.w_territory + self.cfg.w_armies + self.cfg.w_income;
        (0..np)
            .map(|p| {
                if !st.alive[p] {
                    return 0.0;
                }
                (self.cfg.w_territory * st.territories[p] as f64 / tt
                    + self.cfg.w_armies * st.armies[p] as f64 / ta
                    + self.cfg.w_income * st.income[p] as f64 / ti)
                    / wsum
            })
            .collect()
    }

    fn search(&mut self, root: &GameState, ctx: &ActContext) -> (Action, Option<Trace>) {
        let t0 = Instant::now();
        let deadline = self.cfg.time_ms.map(Duration::from_millis).or(ctx.budget.time).map(|d| t0 + d);
        let iterations = ctx.budget.iterations.unwrap_or(self.cfg.iterations).max(1);
        let root_turn = root.turn;
        self.nodes.clear();
        self.nodes.push(Node {
            action: Action::EndTurn,
            player: root.current,
            turn: root_turn,
            visits: 0,
            avail: 0,
            reward: 0.0,
            children: Vec::new(),
        });
        let mut stats = SearchStats::default();
        let (mut sum_depth, mut sum_turns, mut sum_horizon) = (0u64, 0u64, 0u64);
        let (mut acts, mut scratch, mut legal_children) = (Vec::new(), Vec::new(), Vec::new());
        let mut path: Vec<u32> = Vec::new();
        let quiet = ActContext::default();

        let mut it = 0;
        while it < iterations {
            if let Some(d) = deadline {
                if it > 0 && Instant::now() >= d {
                    break;
                }
            }
            it += 1;
            let mut s = root.clone();
            let mut dice = SampledDice { sampler: sampler(), rng: Rng::new(self.rng.next_u64()), method: BlitzMethod::Alias };
            path.clear();
            path.push(0);
            let mut node = 0u32;

            // Selection / expansion.
            while !s.is_over() {
                self.actions(&s, &mut acts, &mut scratch);
                // Untried actions first.
                let untried: Vec<Action> = acts
                    .iter()
                    .copied()
                    .filter(|a| !self.nodes[node as usize].children.iter().any(|&c| self.nodes[c as usize].action == *a))
                    .collect();
                if !untried.is_empty() {
                    let a = untried[self.rng.below(untried.len() as u32) as usize];
                    let child = Node {
                        action: a,
                        player: s.current,
                        turn: s.turn,
                        visits: 0,
                        avail: 1,
                        reward: 0.0,
                        children: Vec::new(),
                    };
                    let id = self.nodes.len() as u32;
                    self.nodes.push(child);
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

            // Rollout.
            let stop_turn = s.turn + self.cfg.rollout_turns;
            while !s.is_over() && s.turn < stop_turn {
                s.legal_actions_into(&mut scratch);
                let a = AggressiveAgent.act(s.observe(s.current), &scratch, &quiet).action;
                s.apply(a, &mut dice, &mut ()).expect("rollout action legal");
            }
            sum_horizon += (s.turn - root_turn) as u64;

            // Backpropagation.
            let r = self.evaluate(&s);
            for &id in &path {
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
    }
    fn act(&mut self, obs: Observation, legal: &[Action], ctx: &ActContext) -> Decision {
        // Forced moves need no search.
        if legal.len() == 1 {
            return Decision::new(legal[0]);
        }
        let (action, trace) = self.search(obs.state, ctx);
        Decision { action, trace }
    }
}
