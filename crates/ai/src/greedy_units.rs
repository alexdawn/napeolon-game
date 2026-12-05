//! Unit-type heuristics for `greedy` (Napoleonic ruleset, step 4; `docs/rules-napoleonic.md`).
//!
//! - **Raising:** for each army with units near an enemy, compare what `RAISE_POINTS`
//!   reinforcement points buy (that many infantry, or as many cavalry or artillery as they pay
//!   for), within the army's room (cap, rows, and under forage what its territory feeds). Each
//!   option is judged by the simulated chance of the army winning an attack against an
//!   all-infantry defender sized so that the infantry option wins about half the time. If
//!   cavalry or artillery beats infantry by at least `RAISE_MARGIN`, raise it there; otherwise
//!   greedy places infantry as usual. One bundle per decision, so a large pool is split over
//!   several raises and the rows fill gradually.
//! - **Retreats in the raise comparison:** each option also gets the value of its cavalry in
//!   retreats, which a fight to the end leaves out: with chance `raise_retreat` the enemy
//!   retreats (pursuit: the option's cavalry times the expected pursuit hits per cavalry),
//!   and with the same chance the army retreats (screen: the hits its cavalry cancel, at most
//!   a third of the defenders' units). Hits are turned into P(win) by the slope of the
//!   infantry option's P(win) per defending unit around the half-way defender.
//! - **Battle odds** for army attacks, joining and retreats come from the typed estimate
//!   (`engine::units::estimate`) instead of the Risk table.
//! - **Moves** (occupy, fortify) use the default mix: infantry first, guns kept back.
//!
//! All of this only runs with unit types on.

use crate::greedy::GreedyAgent;
use engine::units::{self, Kinds, ART, CAV, INF};
use engine::{Action, GameState, Phase, TerritoryId, UnitKind};

/// Points compared per raise decision (6 infantry, 3 cavalry or artillery at cost 2).
pub const RAISE_POINTS: u32 = 6;
/// A typed bundle must beat the infantry bundle's P(win) by this much.
pub const RAISE_MARGIN: f64 = 0.02;
/// Steps (through any territory) within which an enemy makes an army worth raising for.
const NEAR: u32 = 2;

fn near_enemy(s: &GameState, t: TerritoryId, steps: u32) -> bool {
    let me = s.current;
    let mut frontier = vec![t];
    let mut seen = vec![false; s.map.num_territories()];
    seen[t as usize] = true;
    for _ in 0..steps {
        let mut next = Vec::new();
        for &u in &frontier {
            for &n in s.map.neighbours(u) {
                if s.owner[n as usize] != me {
                    return true;
                }
                if !seen[n as usize] {
                    seen[n as usize] = true;
                    next.push(n);
                }
            }
        }
        frontier = next;
    }
    false
}

impl GreedyAgent {
    /// The raise greedy plays now, if any (see the module notes).
    pub(crate) fn raise_action(&self, s: &GameState, legal: &[Action]) -> Option<Action> {
        if !s.units_on() || !self.cfg.raise || !matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade) {
            return None;
        }
        if s.pool < RAISE_POINTS || !legal.iter().any(|a| matches!(a, Action::Place { .. })) {
            return None;
        }
        let r = &s.rules;
        let mut best: Option<(f64, Action)> = None;
        for m in s.marshals.iter().filter(|m| m.owner == s.current && m.units > 0) {
            let Some(t) = m.territory else { continue };
            if !near_enemy(s, t, NEAR) {
                continue;
            }
            let mut room = r.marshals.army_cap.saturating_sub(m.units);
            if r.forage.enabled {
                room = room.min(s.forage_limit(t).saturating_sub(s.armies[t as usize]));
            }
            if room == 0 {
                continue;
            }
            let army = m.kinds();
            let option = |kind: usize| -> Kinds {
                let unit = [UnitKind::Infantry, UnitKind::Cavalry, UnitKind::Artillery][kind];
                let mut n = (RAISE_POINTS / s.unit_cost(unit)).min(room);
                match kind {
                    CAV => n = n.min(r.units.cavalry_row.saturating_sub(m.cavalry)),
                    ART => n = n.min(r.units.artillery_row.saturating_sub(m.artillery)),
                    _ => {}
                }
                let mut k = army;
                k[kind] += n;
                k
            };
            let inf = option(INF);
            let c = s.combat_with(true, false);
            // Defender size where the infantry option wins about half the time.
            let (mut lo, mut hi) = (1u32, 80u32);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if units::p_win_with(&inf, &[mid, 0, 0], true, &c) < 0.5 {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            let def = [lo, 0, 0];
            // P(win) per defending unit near the half-way point.
            let slope = ((units::p_win_with(&inf, &[lo.saturating_sub(2).max(1), 0, 0], true, &c)
                - units::p_win_with(&inf, &[lo + 2, 0, 0], true, &c))
                / (lo + 2 - lo.saturating_sub(2).max(1)) as f64)
                .max(0.0);
            let ur = &r.units;
            let retreat_value = |k: &Kinds| -> f64 {
                let c = k[CAV] as f64;
                let pursuit = c * ur.pursuit_dice as f64 * ur.pursuit_value.min(6) as f64 / 6.0;
                let screen = (c * ur.cavalry_screen.min(6) as f64 / 6.0).min(lo as f64 / 3.0);
                self.cfg.raise_retreat * (pursuit + screen) * slope
            };
            let value = |k: &Kinds| units::p_win_with(k, &def, true, &c) + retreat_value(k);
            let base = value(&inf);
            for (kind, unit) in [(ART, UnitKind::Artillery), (CAV, UnitKind::Cavalry)] {
                let k = option(kind);
                if k == army {
                    continue;
                }
                let gain = value(&k) - base;
                if gain >= RAISE_MARGIN && best.as_ref().is_none_or(|b| gain > b.0) {
                    let a = Action::Raise { territory: t, unit, count: k[kind] - army[kind] };
                    if s.check(&a).is_ok() {
                        best = Some((gain, a));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// `blitz_score` for an attacking force by type: the typed estimate with unit types on,
    /// the Risk table for its total otherwise (all infantry).
    pub(crate) fn blitz_score_kinds(&self, s: &GameState, att: &Kinds, to: TerritoryId) -> (f64, f64) {
        if !s.units_on() {
            return self.blitz_score(s, units::total(att), to, None);
        }
        let (p, loss) = units::estimate_with(att, &s.defence_kinds(to), true, &s.march_combat(to));
        let v = self.target_value(s, to, None);
        (p * v - self.cfg.loss_cost * loss, p)
    }

    /// Join phase with unit types: commit the largest army within reach while the typed
    /// P(win) is below `join_enough` and the army raises it by at least `join_gain`.
    pub(crate) fn join_typed(&self, s: &GameState, legal: &[Action]) -> Option<Action> {
        if s.phase != Phase::Join {
            return None;
        }
        let (a, mut d) = s.battle_kinds();
        for (m, _, c) in s.defender_joiners() {
            units::add(&mut d, &s.commit_kinds(m, c));
        }
        let best = legal
            .iter()
            .filter_map(|x| match *x {
                Action::JoinBattle { marshal } => Some((marshal, s.marshals[marshal as usize].units)),
                _ => None,
            })
            .max_by_key(|&(m, u)| (u, std::cmp::Reverse(m)));
        if let Some((m, _)) = best {
            let c = s.battle_combat();
            let p = units::p_win_with(&a, &d, true, &c);
            let mut with = a;
            units::add(&mut with, &s.commit_kinds(m, s.spare_units(m)));
            if p < self.cfg.join_enough && units::p_win_with(&with, &d, true, &c) - p >= self.cfg.join_gain {
                return Some(Action::JoinBattle { marshal: m });
            }
        }
        legal.contains(&Action::ContinueBattle).then_some(Action::ContinueBattle)
    }

    /// Battle phase with unit types: retreat when the typed P(win) drops below `retreat_p`.
    pub(crate) fn battle_typed(&self, s: &GameState, legal: &[Action]) -> Option<Action> {
        if s.phase != Phase::Battle {
            return None;
        }
        let act = if s.battle_p_win() < self.cfg.retreat_p { Action::RetreatBattle } else { Action::ContinueBattle };
        legal.contains(&act).then_some(act)
    }
}
