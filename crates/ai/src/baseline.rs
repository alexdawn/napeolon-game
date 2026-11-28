//! Baseline agents (ported in spirit from the old python repo). They are reference points for
//! ratings and give the benchmarks something cheap to play.

use crate::marshal_util;
use crate::util::{best_trade, is_border, threat};
use crate::{ActContext, Agent, Decision};
use engine::{Action, GameState, Observation, Phase, PlayerId, Rng, TerritoryId};

/// Uniform over the canonical legal actions.
#[derive(Default)]
pub struct RandomAgent {
    rng: Option<Rng>,
}

impl Agent for RandomAgent {
    fn kind(&self) -> &'static str {
        "random"
    }
    fn new_game(&mut self, _seat: PlayerId, _state: &GameState, seed: u64) {
        self.rng = Some(Rng::new(seed));
    }
    fn act(&mut self, _obs: Observation, legal: &[Action], _ctx: &ActContext) -> Decision {
        let rng = self.rng.get_or_insert_with(|| Rng::new(0));
        Decision::new(*rng.choose(legal).unwrap())
    }
}

/// Reinforces its weakest territory and never attacks or fortifies.
pub struct PassiveAgent;

impl Agent for PassiveAgent {
    fn kind(&self) -> &'static str {
        "passive"
    }
    fn act(&mut self, obs: Observation, legal: &[Action], _ctx: &ActContext) -> Decision {
        let s = obs.state;
        if let Some(t) = best_trade(s, legal) {
            return Decision::new(t);
        }
        let a = match s.phase {
            Phase::SetupPlace | Phase::Reinforce | Phase::PlaceAfterTrade => {
                let t = s.owned_by(s.current).min_by_key(|&t| (s.armies[t as usize], t)).unwrap();
                let count = if s.phase == Phase::SetupPlace { 1 } else { s.pool };
                Action::Place { territory: t, count }
            }
            Phase::Attack => Action::EndAttack,
            Phase::Occupy { min, .. } => Action::Occupy { count: min },
            Phase::Fortify => Action::EndTurn,
            _ => legal[0],
        };
        Decision::new(crate::util::legalize_placement(s, a, legal))
    }
}

/// Stacks its largest border territory and blitzes anything it outnumbers.
pub struct AggressiveAgent;

impl Agent for AggressiveAgent {
    fn kind(&self) -> &'static str {
        "aggressive"
    }
    fn act(&mut self, obs: Observation, legal: &[Action], _ctx: &ActContext) -> Decision {
        let s = obs.state;
        let p = s.current;
        if let Some(t) = best_trade(s, legal) {
            return Decision::new(t);
        }
        // Marshal ruleset (our extension): armies attack what aggressive would, best odds first.
        // With unit types, "outnumbers" becomes "typed P(win) above 1/2", ranked by that
        // chance, and "outnumbered two to one" (retreat) becomes "typed P(win) below 0.1".
        let rule = |s: &GameState, att: u32, to: TerritoryId| {
            if let Some(p) = marshal_util::typed_attack_p(s, att, to) {
                return (p > 0.5).then_some(p);
            }
            (att > s.armies[to as usize]).then(|| att as f64 / s.armies[to as usize] as f64)
        };
        // Joining: aggressive commits everything it can.
        if let Some(j) = marshal_util::join_action(s, legal, |_, _, _| true) {
            return Decision::new(j);
        }
        if let Some(b) = marshal_util::battle_action_typed(s, legal, 0.1) {
            return Decision::new(b);
        }
        if let Some(b) = marshal_util::battle_action(s, legal, |a, d| a * 2 < d) {
            return Decision::new(b);
        }
        if let Some(l) = marshal_util::level_up(s, legal, rule) {
            return Decision::new(l);
        }
        if s.phase == Phase::Attack {
            if let Some(a) = marshal_util::army_action(s, legal, rule) {
                return Decision::new(a);
            }
        }
        let a = match s.phase {
            Phase::SetupPlace | Phase::Reinforce | Phase::PlaceAfterTrade => {
                // Border territories; with none (possible on maps with seas), all of them.
                let any_border = s.owned_by(p).any(|t| is_border(s, t));
                let t = s
                    .owned_by(p)
                    .filter(|&t| !any_border || is_border(s, t))
                    .max_by_key(|&t| (s.armies[t as usize], std::cmp::Reverse(t)))
                    .unwrap();
                let count = if s.phase == Phase::SetupPlace { 1 } else { marshal_util::place_count(s, t, s.pool) };
                Action::Place { territory: t, count }
            }
            Phase::Attack => legal
                .iter()
                .filter_map(|a| match *a {
                    Action::Blitz { from, to } => match marshal_util::typed_blitz_p(s, from, to) {
                        Some(p) => (p > 0.5).then(|| ((p * 1000.0) as u32, *a)),
                        None => (s.armies[from as usize] - 1 > s.armies[to as usize])
                            .then(|| ((s.armies[from as usize] * 100) / s.armies[to as usize], *a)),
                    },
                    _ => None,
                })
                .max_by_key(|x| x.0)
                .map(|x| x.1)
                .unwrap_or(Action::EndAttack),
            Phase::Occupy { from, .. } => Action::Occupy { count: s.armies[from as usize] - 1 },
            Phase::Fortify => {
                // Move the biggest interior stack to the most threatened connected border.
                legal
                    .iter()
                    .filter_map(|a| match *a {
                        Action::Fortify { from, to, count }
                            if count == s.armies[from as usize] - 1
                                && !is_border(s, from)
                                && is_border(s, to) =>
                        {
                            Some(((count, threat(s, to)), *a))
                        }
                        _ => None,
                    })
                    .max_by_key(|x| x.0)
                    .map(|x| x.1)
                    .unwrap_or(Action::EndTurn)
            }
            _ => legal[0],
        };
        Decision::new(crate::util::legalize_placement(s, a, legal))
    }
}
