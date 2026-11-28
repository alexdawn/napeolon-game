//! The minor-power agent (`minor`): a cheap, fixed heuristic for a scenario's minor powers
//! (`docs/europe.md`, "Minor powers").
//!
//! - Reinforcements go to its own territories where they are needed most (enemy armies next
//!   door, a lost home territory or a goal target to strike from), staying within forage
//!   limits where it can.
//! - It attacks only to retake its own home territories, or to take one of its scenario
//!   goal's targets when weakly held (at least `goal.ratio` attackers per defender) and while
//!   it holds fewer than `goal.max_extra` territories beyond its home. It never expands
//!   otherwise, and it never fortifies.
//!
//! No search and no randomness: MCTS uses the same `choose` to model minor seats without
//! branching on them.

use crate::util::threat;
use crate::{ActContext, Agent, Decision};
use engine::{Action, GameState, Observation, Phase, PlayerId, TerritoryId};

/// Attackers per defender needed to try retaking a home territory.
pub const RETAKE_RATIO: f64 = 1.5;

#[derive(Default)]
pub struct MinorAgent;

/// Territories `p` may attack: lost home territories (with the ratio needed), and goal
/// targets while under the expansion cap. Rebel seats (uprisings) spare home territory held
/// by the nation they side with.
fn targets(s: &GameState, p: PlayerId) -> Vec<(TerritoryId, f64)> {
    let Some(sc) = &s.scenario else { return Vec::new() };
    let home = &sc.home[p as usize];
    let mut out: Vec<(TerritoryId, f64)> =
        home.iter().filter(|&&t| s.owner[t as usize] != p && !s.rebels_spare(p, t)).map(|&t| (t, RETAKE_RATIO)).collect();
    let extra = s.owned_by(p).filter(|t| !home.contains(t)).count() as u32;
    if extra < sc.goal_max_extra[p as usize] {
        let ratio = sc.goal_ratio[p as usize];
        out.extend(sc.goal_targets[p as usize].iter().filter(|&&t| s.owner[t as usize] != p).map(|&t| (t, ratio)));
    }
    out
}

/// The minor policy: the action a minor seat plays in `s`.
pub fn choose(s: &GameState, legal: &[Action]) -> Action {
    let p = s.current;
    let pick = |want: &dyn Fn(&Action) -> bool| legal.iter().copied().find(|a| want(a));
    match s.phase {
        Phase::Reinforce | Phase::PlaceAfterTrade | Phase::ForcedTrade => {
            if let Some(a) = pick(&|a| matches!(a, Action::TradeCards { .. })) {
                return a;
            }
            let goals = targets(s, p);
            let score = |t: TerritoryId| -> f64 {
                let a = s.armies[t as usize] as f64;
                let mut need = threat(s, t) as f64 * 0.5 - a;
                if goals.iter().any(|&(g, _)| s.map.adjacent(t, g)) {
                    need += 3.0;
                }
                if s.armies[t as usize] >= s.forage_limit(t) {
                    need -= 100.0; // already at its forage limit: attrition
                }
                need
            };
            let one = if s.pool > 1 { 1 } else { s.pool };
            legal
                .iter()
                .copied()
                .filter(|a| matches!(a, Action::Place { count, .. } if *count == one))
                .max_by(|a, b| {
                    let (Action::Place { territory: x, .. }, Action::Place { territory: y, .. }) = (a, b) else { unreachable!() };
                    score(*x).partial_cmp(&score(*y)).unwrap().then(y.cmp(x))
                })
                .unwrap_or(legal[0])
        }
        Phase::Attack => {
            let goals = targets(s, p);
            let mut best: Option<(f64, Action)> = None;
            for &a in legal {
                if let Action::Blitz { from, to } = a {
                    let Some(&(_, ratio)) = goals.iter().find(|g| g.0 == to) else { continue };
                    let att = s.attack_units(from) as f64;
                    let def = s.armies[to as usize].max(1) as f64;
                    let r = att / def;
                    if r >= ratio && best.is_none_or(|b| r > b.0) {
                        best = Some((r, a));
                    }
                }
            }
            best.map(|b| b.1).or_else(|| pick(&|a| *a == Action::EndAttack)).unwrap_or(legal[0])
        }
        Phase::Occupy { .. } => {
            // Move in about half (the middle option offered).
            let mut counts: Vec<Action> = legal.iter().copied().filter(|a| matches!(a, Action::Occupy { .. })).collect();
            counts.sort_by_key(|a| match a {
                Action::Occupy { count } => *count,
                _ => 0,
            });
            counts.get(counts.len() / 2).copied().unwrap_or(legal[0])
        }
        Phase::Fortify => pick(&|a| *a == Action::EndTurn).unwrap_or(legal[0]),
        Phase::Battle => pick(&|a| *a == Action::RetreatBattle).unwrap_or(legal[0]),
        Phase::Join => pick(&|a| *a == Action::ContinueBattle).unwrap_or(legal[0]),
        _ => legal[0],
    }
}

impl Agent for MinorAgent {
    fn kind(&self) -> &'static str {
        "minor"
    }
    fn act(&mut self, obs: Observation, legal: &[Action], _ctx: &ActContext) -> Decision {
        Decision::new(choose(obs.state, legal))
    }
}
