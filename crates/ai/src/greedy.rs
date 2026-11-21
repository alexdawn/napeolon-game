//! One-step heuristic agent built on the exact battle odds. It is the first agent that writes
//! decision traces, and the first with tunable parameters.

use crate::util::{best_trade, fmt_action, is_border, region_share, threat};
use crate::{ActContext, Agent, Candidate, Decision, PlanNode, Trace};
use engine::{Action, BattleOdds, GameState, Observation, Phase, PlayerId, TerritoryId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GreedyConfig {
    /// Minimum P(conquer) to start a blitz.
    pub attack_threshold: f64,
    /// Weight on completing a region (times the region bonus).
    pub region_weight: f64,
    /// Weight on progress within a region (times bonus times share gained).
    pub progress_weight: f64,
    /// Weight on breaking an opponent's complete region (times bonus).
    pub break_weight: f64,
    /// Value of the first conquest of the turn, which earns a card.
    pub card_value: f64,
    /// Value of eliminating a player, who gives up their cards.
    pub elimination_value: f64,
    /// Cost per expected army lost, relative to the value of one territory.
    pub loss_cost: f64,
    /// Weight on defending threatened borders when placing.
    pub defence_weight: f64,
}

impl Default for GreedyConfig {
    fn default() -> Self {
        GreedyConfig {
            attack_threshold: 0.6,
            region_weight: 1.0,
            progress_weight: 0.5,
            break_weight: 0.7,
            card_value: 2.0,
            elimination_value: 4.0,
            loss_cost: 0.15,
            defence_weight: 0.5,
        }
    }
}

pub struct GreedyAgent {
    cfg: GreedyConfig,
    odds: BattleOdds,
    me: PlayerId,
}

struct Scored {
    action: Action,
    score: f64,
    note: String,
}

impl GreedyAgent {
    pub fn new(cfg: GreedyConfig) -> Self {
        GreedyAgent { cfg, odds: BattleOdds::new(80), me: 0 }
    }

    /// Value of conquering `to`, ignoring the cost of the battle.
    fn target_value(&self, s: &GameState, to: TerritoryId) -> (f64, Vec<String>) {
        let me = s.current;
        let r = s.map.region_of(to);
        let bonus = s.map.region_bonus(r) as f64;
        let members = s.map.region_members(r).len() as f64;
        let owner = s.owner[to as usize];
        let mut v = 1.0;
        let mut why = Vec::new();
        let share_after = region_share(s, me, r) + 1.0 / members;
        v += self.cfg.progress_weight * bonus * (1.0 / members);
        if share_after >= 0.999 {
            v += self.cfg.region_weight * bonus;
            why.push(format!("completes region (+{bonus})"));
        }
        if s.owns_region(owner, r) {
            v += self.cfg.break_weight * bonus;
            why.push("breaks enemy region".into());
        }
        if !s.conquered_this_turn {
            v += self.cfg.card_value;
            why.push("earns card".into());
        }
        if s.territory_count[owner as usize] == 1 {
            v += self.cfg.elimination_value + s.hands[owner as usize].len() as f64;
            why.push("eliminates player".into());
        }
        (v, why)
    }

    /// Score of blitzing `to` with `attackers` fighting armies.
    fn blitz_score(&self, s: &GameState, attackers: u32, to: TerritoryId) -> (f64, f64, Vec<String>) {
        let d = s.armies[to as usize];
        let p = self.odds.p_win(attackers, d);
        let (ea, _) = self.odds.expected_survivors(attackers, d);
        let expected_loss = attackers as f64 - ea;
        let (v, why) = self.target_value(s, to);
        (p * v - self.cfg.loss_cost * expected_loss, p, why)
    }

    fn attack_candidates(&self, s: &GameState, legal: &[Action]) -> Vec<Scored> {
        let mut out: Vec<Scored> = legal
            .iter()
            .filter_map(|a| match *a {
                Action::Blitz { from, to } => {
                    let (score, p, why) = self.blitz_score(s, s.armies[from as usize] - 1, to);
                    if p < self.cfg.attack_threshold {
                        return None;
                    }
                    Some(Scored { action: *a, score, note: format!("P(win)={p:.2} {}", why.join(", ")) })
                }
                _ => None,
            })
            .collect();
        out.push(Scored { action: Action::EndAttack, score: 0.0, note: "stop".into() });
        out
    }

    fn placement_candidates(&self, s: &GameState, count: u32) -> Vec<Scored> {
        let me = s.current;
        s.owned_by(me)
            .filter(|&t| is_border(s, t))
            .map(|t| {
                let a = s.armies[t as usize] + count;
                let best_attack = s
                    .map
                    .neighbours(t)
                    .iter()
                    .filter(|&&n| s.owner[n as usize] != me)
                    .map(|&n| self.blitz_score(s, a - 1, n).0)
                    .fold(0.0, f64::max);
                let thr = threat(s, t) as f64;
                let pressure = thr / (s.armies[t as usize] as f64 + 1.0);
                let score = best_attack + self.cfg.defence_weight * pressure.min(3.0);
                Scored {
                    action: Action::Place { territory: t, count },
                    score,
                    note: format!("attack {best_attack:.2}, pressure {:.2}", pressure.min(3.0)),
                }
            })
            .collect()
    }

    fn occupy_count(&self, s: &GameState, from: TerritoryId, to: TerritoryId, min: u32) -> u32 {
        let max = s.armies[from as usize] - 1;
        let tf = threat(s, from) as f64;
        let tt = threat(s, to) as f64;
        if tf == 0.0 {
            return max;
        }
        // Split what we can move in proportion to the threat each side faces.
        let movable = (s.armies[from as usize] + s.armies[to as usize]) as f64;
        let want = (movable * tt / (tf + tt)).round() as u32;
        want.clamp(min, max)
    }

    fn fortify(&self, s: &GameState) -> Option<Scored> {
        let me = s.current;
        // Biggest interior stack -> connected border with the highest threat ratio.
        let from = s
            .owned_by(me)
            .filter(|&t| !is_border(s, t) && s.armies[t as usize] > 1)
            .max_by_key(|&t| s.armies[t as usize])?;
        let comp = s.owned_components(me);
        let to = s
            .owned_by(me)
            .filter(|&t| t != from && is_border(s, t) && comp[t as usize] == comp[from as usize])
            .max_by(|&a, &b| {
                let ra = threat(s, a) as f64 / s.armies[a as usize] as f64;
                let rb = threat(s, b) as f64 / s.armies[b as usize] as f64;
                ra.partial_cmp(&rb).unwrap()
            })?;
        let action = Action::Fortify { from, to, count: s.armies[from as usize] - 1 };
        s.check(&action).ok()?;
        Some(Scored { action, score: 1.0, note: "interior stack to most threatened border".into() })
    }
}

fn finish(s: &GameState, mut cands: Vec<Scored>, ctx: &ActContext, plan: Option<PlanNode>) -> Decision {
    cands.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    let best = cands[0].action;
    let trace = ctx.trace.then(|| Trace {
        summary: Some(format!("{} — {}", fmt_action(s, &best), cands[0].note)),
        candidates: cands
            .iter()
            .take(6)
            .map(|c| Candidate { action: c.action, score: c.score, note: Some(c.note.clone()) })
            .collect(),
        plan,
        stats: None,
    });
    Decision { action: best, trace }
}

impl Agent for GreedyAgent {
    fn kind(&self) -> &'static str {
        "greedy"
    }
    fn config(&self) -> serde_json::Value {
        serde_json::to_value(&self.cfg).unwrap()
    }
    fn new_game(&mut self, seat: PlayerId, _state: &GameState, _seed: u64) {
        self.me = seat;
    }

    fn act(&mut self, obs: Observation, legal: &[Action], ctx: &ActContext) -> Decision {
        let s = obs.state;
        match s.phase {
            Phase::Reinforce | Phase::ForcedTrade => {
                if let Some(t) = best_trade(s, legal) {
                    return Decision::new(t);
                }
                finish(s, self.placement_candidates(s, s.pool), ctx, None)
            }
            Phase::PlaceAfterTrade => finish(s, self.placement_candidates(s, s.pool), ctx, None),
            Phase::SetupPlace => {
                // Favour regions where we already hold the biggest share.
                let me = s.current;
                let cands = s
                    .owned_by(me)
                    .map(|t| {
                        let r = s.map.region_of(t);
                        let share = region_share(s, me, r);
                        let border = is_border(s, t) as u32 as f64;
                        let score = share * s.map.region_bonus(r) as f64 + border
                            - 0.1 * s.armies[t as usize] as f64;
                        Scored {
                            action: Action::Place { territory: t, count: 1 },
                            score,
                            note: format!("region share {share:.2}"),
                        }
                    })
                    .collect();
                finish(s, cands, ctx, None)
            }
            Phase::Attack => {
                let cands = self.attack_candidates(s, legal);
                let plan = ctx.trace.then(|| {
                    let mut sorted: Vec<&Scored> = cands.iter().filter(|c| c.score > 0.0).collect();
                    sorted.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
                    PlanNode {
                        label: format!("Attack options above P(win) {:.2}", self.cfg.attack_threshold),
                        detail: None,
                        children: sorted
                            .iter()
                            .take(5)
                            .map(|c| PlanNode::leaf(fmt_action(s, &c.action), Some(c.note.clone())))
                            .collect(),
                    }
                });
                finish(s, cands, ctx, plan)
            }
            Phase::Occupy { from, to, min } => {
                Decision::new(Action::Occupy { count: self.occupy_count(s, from, to, min) })
            }
            Phase::Fortify => {
                let mut cands: Vec<Scored> = self.fortify(s).into_iter().collect();
                cands.push(Scored { action: Action::EndTurn, score: 0.0, note: "no useful move".into() });
                finish(s, cands, ctx, None)
            }
            Phase::GameOver => Decision::new(legal[0]),
        }
    }
}
