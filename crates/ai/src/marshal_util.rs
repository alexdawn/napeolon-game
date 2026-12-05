//! Rough-and-ready marshal play that any agent can call with its own attack rule (Napoleonic
//! ruleset, step 2). It is our extension of the baseline agents (hahn, wolf, aggressive): their
//! sources predate marshals, so they plug in their own target choice here.
//!
//! - `army_action`: attack with an army when the agent's rule accepts the target (best score
//!   over all armies); otherwise march an army one step closer to the nearest target its rule
//!   accepts; otherwise, under forage limits, march a starving army to the neighbour that
//!   relieves attrition most.
//! - `level_up`: supply when the army's territory is over its forage limit, movement when the
//!   nearest target is beyond this turn's reach, otherwise movement until maxed, then supply.
//! - `place_count`: no more than the territory can muster, and under forage no more than it
//!   can feed (at least 1, so the agent's pool still goes somewhere).
//!
//! Everything returns `None` / the unchanged count when marshals are off.

use engine::{Action, GameState, MarshalId, Skill, TerritoryId};

/// An agent's attack rule for armies: score of attacking `to` with `attackers` units, or
/// `None` if the agent wouldn't attack it.
pub trait TargetRule: Fn(&GameState, u32, TerritoryId) -> Option<f64> {}
impl<F: Fn(&GameState, u32, TerritoryId) -> Option<f64>> TargetRule for F {}

/// Attrition of `count` armies on a territory feeding `limit` (as the engine computes it).
fn attrition(s: &GameState, limit: u32, count: u32) -> u32 {
    if !s.rules.forage.enabled || count <= limit {
        return 0;
    }
    (count - limit).div_ceil(s.rules.forage.divisor.max(1)).min(count.saturating_sub(1))
}

/// Attrition change if army `id` marches `movers` units from `from` to own territory `to`
/// (its train goes with it).
pub fn march_attrition_delta(s: &GameState, id: MarshalId, to: TerritoryId) -> i64 {
    if !s.rules.forage.enabled {
        return 0;
    }
    let m = &s.marshals[id as usize];
    let Some(from) = m.territory else { return 0 };
    let movers = s.march_attackers(id);
    let train = s.train(m);
    let (lf, lt) = (s.forage_limit(from), s.forage_limit(to));
    let (af, at) = (s.armies[from as usize], s.armies[to as usize]);
    let before = attrition(s, lf, af) + attrition(s, lt, at);
    let after = attrition(s, lf.saturating_sub(train), af - movers) + attrition(s, lt + train, at + movers);
    after as i64 - before as i64
}

/// Steps from each own territory to the nearest own territory next to an enemy territory the
/// rule accepts for `attackers` (`u32::MAX` if none).
fn target_distance(s: &GameState, attackers: u32, rule: &dyn TargetRule) -> Vec<u32> {
    let me = s.current;
    let n = s.map.num_territories();
    let mut dist = vec![u32::MAX; n];
    let mut queue = Vec::new();
    if attackers > 0 {
        for t in s.owned_by(me) {
            // Not toward powers at peace with us through the next round (no target there).
            let near = s.map.neighbours(t).iter().any(|&e| {
                s.owner[e as usize] != me && !s.safe_from(me, s.owner[e as usize]) && rule(s, attackers, e).is_some()
            });
            if near {
                dist[t as usize] = 0;
                queue.push(t);
            }
        }
    }
    let mut i = 0;
    while i < queue.len() {
        let t = queue[i];
        i += 1;
        for &m in s.map.neighbours(t) {
            if s.owner[m as usize] == me && dist[m as usize] == u32::MAX {
                dist[m as usize] = dist[t as usize] + 1;
                queue.push(m);
            }
        }
    }
    dist
}

/// The army action to play now, if any (see the module docs). Only returns legal actions.
pub fn army_action(s: &GameState, legal: &[Action], rule: impl TargetRule) -> Option<Action> {
    if !s.marshals_on() {
        return None;
    }
    let me = s.current;
    let mine = || s.marshals.iter().filter(|m| m.owner == me && m.moves_left > 0 && m.territory.is_some());
    // 1. The best attack any army can make.
    let mut best: Option<(f64, Action)> = None;
    for m in mine() {
        let from = m.territory.unwrap();
        let attackers = s.march_attackers(m.id);
        for &to in s.map.neighbours(from) {
            // Own land, or land it may not attack (a march there would be a guest's stay).
            if s.owner[to as usize] == me || s.attack_blocked(me, to) || s.can_stay(me, to) {
                continue;
            }
            if let Some(score) = rule(s, attackers, to) {
                let a = Action::MarchArmy { marshal: m.id, to };
                if legal.contains(&a) && best.is_none_or(|b| score > b.0) {
                    best = Some((score, a));
                }
            }
        }
    }
    if let Some((_, a)) = best {
        return Some(a);
    }
    // 2. A step towards the nearest target, or out of starvation.
    for m in mine() {
        let from = m.territory.unwrap();
        let attackers = s.march_attackers(m.id);
        let dist = target_distance(s, attackers, &rule);
        let here = dist[from as usize];
        let step = s
            .map
            .neighbours(from)
            .iter()
            .copied()
            .filter(|&t| s.owner[t as usize] == me && dist[t as usize] < here)
            .min_by_key(|&t| (dist[t as usize], march_attrition_delta(s, m.id, t), t));
        let step = step.or_else(|| {
            // No target in reach: relieve attrition if starving.
            s.map
                .neighbours(from)
                .iter()
                .copied()
                .filter(|&t| s.owner[t as usize] == me && march_attrition_delta(s, m.id, t) < 0)
                .min_by_key(|&t| (march_attrition_delta(s, m.id, t), t))
        });
        if let Some(to) = step {
            let a = Action::MarchArmy { marshal: m.id, to };
            if legal.contains(&a) {
                return Some(a);
            }
        }
    }
    None
}

/// The level to spend now, if any (see the module docs). Only returns legal actions.
pub fn level_up(s: &GameState, legal: &[Action], rule: impl TargetRule) -> Option<Action> {
    if !s.marshals_on() {
        return None;
    }
    let r = &s.rules.marshals;
    let m = s.marshals.iter().find(|m| {
        m.owner == s.current && m.pending > 0 && m.territory.is_some() && (m.movement < r.movement_max || m.supply < r.supply_max)
    })?;
    let t = m.territory?;
    let (can_move, can_supply) = (m.movement < r.movement_max, m.supply < r.supply_max);
    let starving = s.rules.forage.enabled && s.armies[t as usize] > s.forage_limit(t);
    let far = {
        let d = target_distance(s, s.march_attackers(m.id), &rule)[t as usize];
        d != u32::MAX && d >= m.movement as u32
    };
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

/// Clamp a placement of `count` on `t` to what `t` can muster, and under forage to what it
/// can feed (at least 1). Unchanged when marshals are off.
pub fn place_count(s: &GameState, t: TerritoryId, count: u32) -> u32 {
    let count = if s.city_recruiting() && s.place_cap(t) > 0 { count.min(s.place_cap(t)) } else { count };
    if !s.marshals_on() || count == 0 {
        return count;
    }
    let mut cap = s.muster_room(t);
    if s.rules.forage.enabled {
        cap = cap.min(s.forage_limit(t).saturating_sub(s.armies[t as usize]));
    }
    count.min(cap).max(1)
}

/// Battle ruleset: continue or retreat in the current army battle, by the agent's rule
/// (`retreat(attackers, defenders)` says when to go). Only in `Phase::Battle`.
pub fn battle_action(s: &GameState, legal: &[Action], retreat: impl Fn(u32, u32) -> bool) -> Option<Action> {
    if s.phase != engine::Phase::Battle {
        return None;
    }
    let (a, d) = s.battle_strength();
    let act = if retreat(a, d) { Action::RetreatBattle } else { Action::ContinueBattle };
    legal.contains(&act).then_some(act)
}

/// A retreat rule by battle odds: go when P(attacker wins, fighting on to the end) is below
/// `p` (the odds ignore later retreats).
pub fn retreat_below(p: f64) -> impl Fn(u32, u32) -> bool {
    move |a, d| crate::greedy::odds().p_win(a, d) < p
}

/// Battle ruleset, `join` phase: commit the next army by the agent's rule, or start the
/// battle. `join(attackers, defenders, extra)` says whether `extra` more units are worth
/// committing given the current sides (defenders include the defender's expected joiners).
/// Armies are offered largest first.
pub fn join_action(s: &GameState, legal: &[Action], join: impl Fn(u32, u32, u32) -> bool) -> Option<Action> {
    if s.phase != engine::Phase::Join {
        return None;
    }
    let (a, _) = s.battle_strength();
    let d = expected_defenders(s);
    let best = legal
        .iter()
        .filter_map(|x| match *x {
            Action::JoinBattle { marshal } => Some((marshal, s.marshals[marshal as usize].units)),
            _ => None,
        })
        .max_by_key(|&(m, u)| (u, std::cmp::Reverse(m)));
    if let Some((m, u)) = best {
        if join(a, d, u) {
            return Some(Action::JoinBattle { marshal: m });
        }
    }
    legal.contains(&Action::ContinueBattle).then_some(Action::ContinueBattle)
}

/// Unit types: the attacker's typed P(win) (`units::p_win`, opening salvo first) attacking
/// `to` with `att` infantry, or `None` with unit types off. For the baseline agents, whose
/// armies are all infantry (they never raise other types); the defender is whatever stands
/// on `to`, by type.
pub fn typed_attack_p(s: &GameState, att: u32, to: TerritoryId) -> Option<f64> {
    s.units_on().then(|| engine::units::p_win_with(&[att, 0, 0], &s.defence_kinds(to), true, &s.march_combat(to)))
}

/// Unit types: the typed P(win) of a garrison blitz from `from` to `to` (every free garrison
/// unit, by type), or `None` with unit types off.
pub fn typed_blitz_p(s: &GameState, from: TerritoryId, to: TerritoryId) -> Option<f64> {
    s.units_on().then(|| engine::units::p_win_with(&s.attack_kinds(from), &s.defence_kinds(to), true, &s.combat()))
}

/// Unit types: `battle_action` by the typed odds of the current battle (`battle_p_win`):
/// retreat when below `p`. `None` with unit types off or outside `Phase::Battle`.
pub fn battle_action_typed(s: &GameState, legal: &[Action], p: f64) -> Option<Action> {
    if !s.units_on() || s.phase != engine::Phase::Battle {
        return None;
    }
    let act = if s.battle_p_win() < p { Action::RetreatBattle } else { Action::ContinueBattle };
    legal.contains(&act).then_some(act)
}

/// Unit types: `join_action` by typed odds. `join(p, with)` gets the typed P(win) now
/// (defenders including the armies the defender's standing rule adds) and with the largest
/// joinable army committed. `None` with unit types off or outside `Phase::Join`.
pub fn join_action_typed(s: &GameState, legal: &[Action], join: impl Fn(f64, f64) -> bool) -> Option<Action> {
    if !s.units_on() || s.phase != engine::Phase::Join {
        return None;
    }
    let (a, mut d) = s.battle_kinds();
    for (m, _, c) in s.defender_joiners() {
        engine::units::add(&mut d, &s.commit_kinds(m, c));
    }
    let best = legal
        .iter()
        .filter_map(|x| match *x {
            Action::JoinBattle { marshal } => Some((marshal, s.marshals[marshal as usize].units)),
            _ => None,
        })
        .max_by_key(|&(m, u)| (u, std::cmp::Reverse(m)));
    if let Some((m, _)) = best {
        let mut with = a;
        engine::units::add(&mut with, &s.commit_kinds(m, s.spare_units(m)));
        let c = s.battle_combat();
        if join(engine::units::p_win_with(&a, &d, true, &c), engine::units::p_win_with(&with, &d, true, &c)) {
            return Some(Action::JoinBattle { marshal: m });
        }
    }
    legal.contains(&Action::ContinueBattle).then_some(Action::ContinueBattle)
}

/// Defenders of the declared battle including the armies the defender's standing rule adds.
pub fn expected_defenders(s: &GameState) -> u32 {
    let Some(b) = &s.battle else { return 0 };
    let joined: u32 = if s.phase == engine::Phase::Join { s.defender_joiners().iter().map(|x| x.2).sum() } else { 0 };
    s.armies[b.to as usize] + b.walls + b.defenders.iter().map(|x| x.2).sum::<u32>() + joined
}

/// A joining rule by battle odds: join while P(win) is below `enough`, if the extra units
/// raise it by at least `gain`.
pub fn join_for_odds(enough: f64, gain: f64) -> impl Fn(u32, u32, u32) -> bool {
    move |a, d, extra| {
        let o = crate::greedy::odds();
        let p = o.p_win(a, d);
        p < enough && o.p_win(a + extra, d) - p >= gain
    }
}

