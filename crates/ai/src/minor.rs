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
//! Turtle mode (rule `scenario_rules.minor_turtle`): reinforcements favour the capital while
//! it is threatened, and in the fortify phase units move from a quiet territory (keeping 2
//! there) to the home province in most danger, within its forage (a fortress capital,
//! `scenario_rules.minor_fortress`, holds and feeds more).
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

/// The minor's capital (`GameState::capital_of`).
pub fn capital(s: &GameState, p: PlayerId) -> Option<TerritoryId> {
    s.capital_of(p)
}

/// Turtle fortify: the move (all it can) from a quiet own territory to the own home
/// province that most needs it (threat over garrison, the capital counting double), if the
/// source faces clearly less danger than the destination.
fn turtle_fortify(s: &GameState, legal: &[Action]) -> Option<Action> {
    let p = s.current;
    let sc = s.scenario.as_ref()?;
    let home = &sc.home[p as usize];
    let cap = capital(s, p);
    let danger = |t: TerritoryId| {
        let d = threat(s, t) as f64 / s.armies[t as usize].max(1) as f64;
        if Some(t) == cap { d * 2.0 + 0.5 } else { d }
    };
    let mut best: Option<(f64, u32, Action)> = None;
    for &a in legal {
        let (from, to, count) = match a {
            Action::Fortify { from, to, count } => (from, to, count),
            _ => continue,
        };
        // From a quiet territory, keeping 2 there (unless it is outside home), into a home
        // province within its forage.
        let keeps = s.armies[from as usize] - count;
        if !home.contains(&to)
            || threat(s, from) > 0
            || (keeps < 2 && home.contains(&from))
            || s.armies[to as usize] + count > s.forage_limit(to) + 1
        {
            continue;
        }
        let gain = danger(to) - danger(from);
        if gain <= 0.3 {
            continue;
        }
        if best.is_none_or(|b| gain > b.0 || (gain == b.0 && count > b.1)) {
            best = Some((gain, count, a));
        }
    }
    best.map(|b| b.2)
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
            let turtle = s.rules.scenario_rules.minor_turtle;
            let capital = capital(s, p);
            let score = |t: TerritoryId| -> f64 {
                let a = s.armies[t as usize] as f64;
                let mut need = threat(s, t) as f64 * 0.5 - a;
                if goals.iter().any(|&(g, _)| s.map.adjacent(t, g)) {
                    need += 3.0;
                }
                // Turtle: the capital is the keep while it is threatened.
                if turtle && Some(t) == capital && threat(s, t) > 0 {
                    need += 2.0;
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
        Phase::Fortify if s.rules.scenario_rules.minor_turtle => turtle_fortify(s, legal)
            .or_else(|| pick(&|a| *a == Action::EndTurn))
            .unwrap_or(legal[0]),
        Phase::Fortify => pick(&|a| *a == Action::EndTurn).unwrap_or(legal[0]),
        // Garrison battles: press on while the odds hold.
        Phase::Battle if s.battle_p_win() >= 0.3 => pick(&|a| *a == Action::ContinueBattle).unwrap_or(legal[0]),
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
