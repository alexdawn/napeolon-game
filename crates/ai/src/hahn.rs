//! Port of the heuristic agents in Franz Hahn, *Evaluating Heuristics in the Game Risk: An
//! Artificial Intelligence Perspective* (BSc paper, Maastricht University, 2010).
//!
//! The paper builds agents from one heuristic per phase and evaluates all 18 combinations round
//! robin. Its configurations are three digits (supply, attack, reinforce):
//!
//! | digit | supply (placing) | attack | reinforce (fortify) |
//! |---|---|---|---|
//! | 1 | Random Supply | Random Attack | Random Reinforce |
//! | 2 | Border Supply | Full Force Attack | Border Reinforce |
//! | 3 | BSR Supply | High Chance Attack | |
//!
//! The best were 331 and 332 (BSR Supply with High Chance Attack; the reinforce heuristic made
//! little difference). The default here is 332: `hahn:supply=bsr,attack=high,reinforce=border`.
//!
//! Definitions (from the paper):
//! - **BST** (Border Security Threat) of a border country x: the sum of armies in enemy countries
//!   adjacent to x. **BSR** = BST / armies on x. **NBSR** = BSR / sum of BSR over our border
//!   countries.
//! - **Random Supply** places each unit on a random owned country; **Border Supply** on a random
//!   border country; **BSR Supply** distributes the units over border countries in proportion
//!   to NBSR (the paper uses no threshold; fractional shares are rounded here by largest
//!   remainder, placing the largest share first).
//! - Attacks always continue until the target falls or the attacking units are gone (our
//!   blitz). **Random Attack** picks random origins, targets and unit counts; **Full Force
//!   Attack** attacks with every unit available, regardless of odds; **High Chance Attack**
//!   attacks with every unit only when the attacker has more units than the defender (the
//!   paper's rule of thumb from the battle-odds table: one unit more wins on average). Origins
//!   and targets are chosen at random among those allowed, until none are left.
//! - After a conquest the surviving attackers all move in.
//! - **Border Reinforce** moves units from inner countries onto border countries, favouring
//!   high BSR; **Random Reinforce** makes a random move.
//!
//! Differences from the paper, forced by our rules: the paper ignores cards (we trade the best
//! set whenever we can), and its simulator allowed any number of reinforcement moves where our
//! rules allow one (Border Reinforce moves the biggest inner stack to the connected border
//! country with the highest BSR).

use crate::util::{best_trade, is_border, threat};
use crate::{ActContext, Agent, Decision};
use engine::{Action, GameState, Observation, Phase, PlayerId, Rng, TerritoryId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Supply {
    Random,
    Border,
    Bsr,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Attack {
    Random,
    Full,
    High,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Reinforce {
    Random,
    Border,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HahnConfig {
    pub supply: Supply,
    pub attack: Attack,
    pub reinforce: Reinforce,
}

impl Default for HahnConfig {
    fn default() -> Self {
        HahnConfig { supply: Supply::Bsr, attack: Attack::High, reinforce: Reinforce::Border }
    }
}

pub struct HahnAgent {
    cfg: HahnConfig,
    rng: Rng,
    /// Public attitudes, when this seat plays by them (see `attack`).
    att: Option<std::sync::Arc<crate::attitudes::AttitudeView>>,
    humans: u32,
}

impl HahnAgent {
    pub fn new(cfg: HahnConfig) -> Self {
        HahnAgent { cfg, rng: Rng::new(0), att: None, humans: 0 }
    }
}

/// With attitudes, Hahn skips targets whose `attack_mult` is below this.
pub const HAHN_SKIP_MULT: f64 = 0.4;

/// Border Security Ratio of an owned territory (0 for inner territories).
/// Unit types: the typed P(win) that stands in for "outnumbers" (High Chance Attack).
const TYPED_EVEN: f64 = 0.5;

pub fn bsr(s: &GameState, t: TerritoryId) -> f64 {
    threat(s, t) as f64 / s.armies[t as usize].max(1) as f64
}

impl HahnAgent {
    fn supply(&mut self, s: &GameState, pool: u32) -> Action {
        let me = s.current;
        let owned: Vec<TerritoryId> = s.owned_by(me).collect();
        let borders: Vec<TerritoryId> = owned.iter().copied().filter(|&t| is_border(s, t)).collect();
        let pick = |rng: &mut Rng, v: &[TerritoryId]| *rng.choose(v).unwrap();
        match self.cfg.supply {
            Supply::Random => Action::Place { territory: pick(&mut self.rng, &owned), count: 1 },
            Supply::Border => {
                let from = if borders.is_empty() { &owned } else { &borders };
                Action::Place { territory: pick(&mut self.rng, from), count: 1 }
            }
            Supply::Bsr => {
                let total: f64 = borders.iter().map(|&t| bsr(s, t)).sum();
                if borders.is_empty() || total <= 0.0 {
                    let from = if borders.is_empty() { &owned } else { &borders };
                    return Action::Place { territory: pick(&mut self.rng, from), count: pool };
                }
                // Largest-remainder rounding of pool * NBSR; place the largest share now.
                let shares: Vec<f64> = borders.iter().map(|&t| bsr(s, t) / total * pool as f64).collect();
                let mut alloc: Vec<u32> = shares.iter().map(|x| x.floor() as u32).collect();
                let mut left = pool - alloc.iter().sum::<u32>();
                let mut order: Vec<usize> = (0..borders.len()).collect();
                order.sort_by(|&a, &b| (shares[b] - shares[b].floor()).total_cmp(&(shares[a] - shares[a].floor())).then(a.cmp(&b)));
                for &i in &order {
                    if left == 0 {
                        break;
                    }
                    alloc[i] += 1;
                    left -= 1;
                }
                let i = (0..borders.len()).max_by(|&a, &b| alloc[a].cmp(&alloc[b]).then(b.cmp(&a))).unwrap();
                Action::Place { territory: borders[i], count: alloc[i].max(1) }
            }
        }
    }

    fn attack(&mut self, s: &GameState, legal: &[Action]) -> Action {
        match self.cfg.attack {
            Attack::Random => {
                let opts: Vec<Action> = legal
                    .iter()
                    .copied()
                    .filter(|a| matches!(a, Action::Attack { .. } | Action::Blitz { .. } | Action::EndAttack))
                    .collect();
                *self.rng.choose(&opts).unwrap_or(&Action::EndAttack)
            }
            Attack::Full | Attack::High => {
                let high = self.cfg.attack == Attack::High;
                let opts: Vec<Action> = legal
                    .iter()
                    .copied()
                    .filter(|a| match *a {
                        Action::Blitz { from, to } => {
                            !high
                                || crate::marshal_util::typed_blitz_p(s, from, to)
                                    .map_or(s.armies[from as usize] - 1 > s.armies[to as usize], |p| p > TYPED_EVEN)
                        }
                        _ => false,
                    })
                    .collect();
                if let Some(att) = &self.att {
                    // Attitudes: drop targets it is too friendly with, then pick at random
                    // weighted by attack_mult squared (keeps the random character).
                    let me = s.current;
                    let w: Vec<(Action, f64)> = opts
                        .iter()
                        .filter_map(|&a| match a {
                            Action::Blitz { to, .. } => {
                                let m = att.attack_mult(me, s.owner[to as usize]);
                                (m >= HAHN_SKIP_MULT).then_some((a, m * m))
                            }
                            _ => None,
                        })
                        .collect();
                    let total: f64 = w.iter().map(|x| x.1).sum();
                    if w.is_empty() {
                        return Action::EndAttack;
                    }
                    let mut r = self.rng.f64() * total;
                    for (a, x) in &w {
                        if r < *x {
                            return *a;
                        }
                        r -= x;
                    }
                    return w.last().unwrap().0;
                }
                // Random origin among those with a target, then a random target from it.
                let mut origins: Vec<TerritoryId> = opts
                    .iter()
                    .filter_map(|a| match a {
                        Action::Blitz { from, .. } => Some(*from),
                        _ => None,
                    })
                    .collect();
                origins.dedup();
                let Some(&origin) = self.rng.choose(&origins) else { return Action::EndAttack };
                let targets: Vec<Action> =
                    opts.into_iter().filter(|a| matches!(a, Action::Blitz { from, .. } if *from == origin)).collect();
                *self.rng.choose(&targets).unwrap()
            }
        }
    }

    fn reinforce(&mut self, s: &GameState, legal: &[Action]) -> Action {
        match self.cfg.reinforce {
            Reinforce::Random => *self.rng.choose(legal).unwrap(),
            Reinforce::Border => {
                let me = s.current;
                let Some(from) = s
                    .owned_by(me)
                    .filter(|&t| !is_border(s, t) && s.armies[t as usize] > 1)
                    .max_by_key(|&t| (s.armies[t as usize], std::cmp::Reverse(t)))
                else {
                    return Action::EndTurn;
                };
                let comp = s.owned_components(me);
                let to = s
                    .owned_by(me)
                    .filter(|&t| is_border(s, t) && comp[t as usize] == comp[from as usize])
                    .max_by(|&a, &b| bsr(s, a).total_cmp(&bsr(s, b)).then(b.cmp(&a)));
                match to {
                    Some(to) => {
                        let a = Action::Fortify { from, to, count: s.armies[from as usize] - 1 };
                        if s.check(&a).is_ok() {
                            a
                        } else {
                            Action::EndTurn
                        }
                    }
                    None => Action::EndTurn,
                }
            }
        }
    }
}

impl Agent for HahnAgent {
    fn kind(&self) -> &'static str {
        "hahn"
    }
    fn config(&self) -> serde_json::Value {
        serde_json::to_value(&self.cfg).unwrap()
    }
    fn new_game(&mut self, _seat: PlayerId, _state: &GameState, seed: u64) {
        self.rng = Rng::new(seed);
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
        // Marshal ruleset (our extension, not in the paper): armies attack by the agent's own
        // attack rule (High Chance: more attackers than defenders; Full Force and Random: any
        // target), through `marshal_util`.
        let high = self.cfg.attack == Attack::High;
        // With unit types, "outnumbers" becomes "typed P(win) above 1/2" (the paper's rule of
        // thumb read as odds), and targets are ranked by that chance.
        let rule = move |s: &GameState, att: u32, to: TerritoryId| {
            if let Some(p) = crate::marshal_util::typed_attack_p(s, att, to) {
                return (att > 0 && (!high || p > TYPED_EVEN)).then_some(p);
            }
            let d = s.armies[to as usize];
            (att > 0 && (!high || att > d)).then(|| att as f64 - d as f64)
        };
        // Battle ruleset: High Chance retreats once it no longer outnumbers the defenders;
        // Full Force and Random fight on.
        // Joining (our extension): High Chance joins until it outnumbers the defenders; Full
        // Force and Random commit everything.
        if let Some(j) = crate::marshal_util::join_action_typed(s, legal, move |p, _| !high || p <= TYPED_EVEN) {
            return Decision::new(j);
        }
        if let Some(b) = crate::marshal_util::battle_action_typed(s, legal, if high { TYPED_EVEN } else { 0.0 }) {
            return Decision::new(b);
        }
        if let Some(j) = crate::marshal_util::join_action(s, legal, move |a, d, _| !high || a <= d) {
            return Decision::new(j);
        }
        if let Some(b) = crate::marshal_util::battle_action(s, legal, move |a, d| high && a <= d) {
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
        let a = match s.phase {
            Phase::SetupPlace => self.supply(s, 1),
            Phase::Reinforce | Phase::PlaceAfterTrade => match self.supply(s, s.pool) {
                Action::Place { territory, count } => {
                    Action::Place { territory, count: crate::marshal_util::place_count(s, territory, count) }
                }
                other => other,
            },
            Phase::Attack => self.attack(s, legal),
            Phase::Occupy { from, .. } => Action::Occupy { count: s.armies[from as usize] - 1 },
            Phase::Fortify => self.reinforce(s, legal),
            _ => legal[0],
        };
        Decision::new(crate::util::legalize_placement(s, a, legal))
    }
}
