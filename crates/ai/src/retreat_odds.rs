//! Battle odds under a retreat policy (battle ruleset, `docs/rules-napoleonic.md` step 3).
//!
//! An army battle is fought in rounds of `rolls_per_round` dice rolls; after each round the
//! attacker retreats if its fight-to-the-end P(win) is below a threshold (the policy of
//! `marshal_util::retreat_below`). `RetreatOdds` is a DP over (attackers, defenders) at round
//! boundaries giving, for that policy, P(attacker wins) and the expected attacker losses,
//! including the cost of retreating (a free round of up to 3 dice hitting on `free_hit`, plus
//! pursuit dice for `pursuit_share` of the defenders, hitting on `pursuit_hit`; the defenders
//! stand in for the winner's army units, which overstates pursuit when a garrison defends).
//! The defender's own retreat rule is ignored (it ends battles the attacker would win anyway).

use engine::battle::roll_distribution;
use engine::{rules::BattleRules, GameState, MarshalId, TerritoryId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Largest side the tables cover; bigger battles are scaled down keeping the ratio.
const MAX: usize = 60;

pub struct RetreatOdds {
    /// P(attacker wins) and expected attacker losses, at a round boundary, by (a, d).
    p_win: Vec<f64>,
    loss: Vec<f64>,
}

fn idx(a: usize, d: usize) -> usize {
    a * (MAX + 1) + d
}

impl RetreatOdds {
    fn build(threshold: f64, r: &BattleRules) -> Self {
        let fight = crate::greedy::odds();
        let rolls: Vec<Vec<Vec<(u8, u8, f64)>>> =
            (1..=3).map(|a| (1..=2).map(|d| roll_distribution(a, d)).collect()).collect();
        let n = (MAX + 1) * (MAX + 1);
        let (mut p_win, mut loss) = (vec![0.0; n], vec![0.0; n]);
        let hit = |on: u8| (7 - on.clamp(1, 6)) as f64 / 6.0;
        // Distribution after one round from (a, d): a map of (a', d') -> p.
        let round = |a: usize, d: usize| -> Vec<(usize, usize, f64)> {
            let mut cur = vec![(a, d, 1.0)];
            for _ in 0..r.rolls_per_round.max(1) {
                let mut next: Vec<(usize, usize, f64)> = Vec::new();
                for &(x, y, p) in &cur {
                    if x == 0 || y == 0 {
                        next.push((x, y, p));
                        continue;
                    }
                    for &(al, dl, q) in &rolls[x.min(3) - 1][y.min(2) - 1] {
                        next.push((x - al as usize, y - dl as usize, p * q));
                    }
                }
                next.sort_by_key(|x| (x.0, x.1));
                next.dedup_by(|b, a| {
                    if a.0 == b.0 && a.1 == b.1 {
                        a.2 += b.2;
                        true
                    } else {
                        false
                    }
                });
                cur = next;
            }
            cur
        };
        // States only lose units, so fill in order of increasing a + d.
        for total in 0..=2 * MAX {
            for a in 0..=MAX.min(total) {
                let d = total - a;
                if d > MAX {
                    continue;
                }
                let i = idx(a, d);
                if d == 0 {
                    p_win[i] = 1.0;
                    continue;
                }
                if a == 0 {
                    continue;
                }
                if fight.p_win(a as u32, d as u32) < threshold {
                    // Retreat now: free round plus pursuit, capped at the army.
                    let free = d.min(3) as f64 * hit(r.free_hit);
                    let pursuit = (d as f64 * r.pursuit_share).ceil() * hit(r.pursuit_hit);
                    loss[i] = (free + pursuit).min(a as f64);
                    continue;
                }
                let (mut pw, mut el) = (0.0, 0.0);
                for (x, y, p) in round(a, d) {
                    // (x, y) has a smaller total unless nothing happened, which can't be.
                    let j = idx(x, y);
                    pw += p * p_win[j];
                    el += p * ((a - x) as f64 + loss[j]);
                }
                p_win[i] = pw;
                loss[i] = el;
            }
        }
        RetreatOdds { p_win, loss }
    }

    /// Cached tables for a retreat threshold under `rules`.
    pub fn get(threshold: f64, rules: &BattleRules) -> Arc<RetreatOdds> {
        static CACHE: OnceLock<Mutex<HashMap<(u64, String), Arc<RetreatOdds>>>> = OnceLock::new();
        let key = (threshold.to_bits(), format!("{rules:?}"));
        let mut c = CACHE.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap();
        c.entry(key).or_insert_with(|| Arc::new(RetreatOdds::build(threshold, rules))).clone()
    }

    /// `(P(win), expected attacker losses)` for `a` attackers against `d` defenders.
    pub fn estimate(&self, a: u32, d: u32) -> (f64, f64) {
        let (a, d) = (a as usize, d as usize);
        if a <= MAX && d <= MAX {
            return (self.p_win[idx(a, d)], self.loss[idx(a, d)]);
        }
        let s = MAX as f64 / a.max(d) as f64;
        let (a2, d2) = (((a as f64 * s).round() as usize).min(MAX), ((d as f64 * s).round() as usize).clamp(1, MAX));
        let (p, l) = (self.p_win[idx(a2, d2)], self.loss[idx(a2, d2)]);
        (p, l / s)
    }
}

/// Units each side would bring if army `marshal` attacked `to` now: the army's attackers plus
/// its owner's other armies next to `to`, against `to`'s total plus the defender's armies next
/// to it (as the engine's joining rule commits them, one unit kept home per territory).
pub fn battle_sides(s: &GameState, marshal: MarshalId, to: TerritoryId) -> (u32, u32) {
    let me = s.marshals[marshal as usize].owner;
    let defender = s.owner[to as usize];
    let mut a = s.march_attackers(marshal);
    let mut d = s.armies[to as usize];
    if s.rules.battles.join {
        let mut budget: HashMap<TerritoryId, u32> = HashMap::new();
        if let Some(from) = s.marshals[marshal as usize].territory {
            budget.insert(from, s.armies[from as usize].saturating_sub(1).saturating_sub(a));
        }
        for m in &s.marshals {
            let Some(t) = m.territory else { continue };
            if t == to || m.id == marshal || !s.map.adjacent(t, to) || (m.owner != me && m.owner != defender) {
                continue;
            }
            let left = budget.entry(t).or_insert(s.armies[t as usize].saturating_sub(1));
            let c = m.units.min(*left);
            *left -= c;
            if m.owner == me {
                a += c;
            } else {
                d += c;
            }
        }
    }
    (a, d)
}

/// `(P(win), expected attacker losses)` of army `marshal` attacking `to` under the retreat
/// threshold `retreat_p`, with joining armies counted.
pub fn battle_estimate(s: &GameState, marshal: MarshalId, to: TerritoryId, retreat_p: f64) -> (f64, f64) {
    let (a, d) = battle_sides(s, marshal, to);
    RetreatOdds::get(retreat_p, &s.rules.battles).estimate(a, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retreat_odds_bracket_fight_to_the_end() {
        let r = BattleRules::default();
        let never = RetreatOdds::get(0.0, &r);
        let careful = RetreatOdds::get(0.3, &r);
        let fight = crate::greedy::odds();
        for (a, d) in [(5, 3), (10, 10), (8, 12), (20, 6), (3, 9)] {
            let (p0, l0) = never.estimate(a, d);
            assert!((p0 - fight.p_win(a, d)).abs() < 1e-9, "no retreat = fight to the end");
            let (ef, _) = fight.expected_survivors(a, d);
            assert!((l0 - (a as f64 - ef)).abs() < 1e-6);
            let (p1, l1) = careful.estimate(a, d);
            assert!(p1 <= p0 + 1e-12, "retreating never wins more");
            if p0 < 0.5 {
                // In battles the attacker usually loses, retreating saves units. (Where it usually
                // wins, the free round and pursuit after a bad round can cost slightly more.)
                assert!(l1 < l0, "{a}v{d}: retreating loses {l1}, fighting on {l0}");
            } else {
                assert!(l1 < l0 + 0.1, "{a}v{d}: {l1} vs {l0}");
            }
        }
        // Hopeless: retreat at once, paying only the free round and pursuit.
        let (p, l) = careful.estimate(10, 40);
        assert_eq!(p, 0.0);
        assert!(l < 6.0, "free round 1.5 + pursuit 10 dice at 1/3: {l}");
    }
}
