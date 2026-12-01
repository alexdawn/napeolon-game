//! Ships and naval combat odds for the naval ruleset (`docs/rules-naval.md`).
//!
//! Fleets fight; transports only carry armies and are sunk when their side has no fleet left
//! in a zone that holds enemy fleets. Combat is fought to the end: each round every fleet on
//! both sides rolls one die, each hit sinks one enemy fleet, and rounds repeat until a side
//! has no fleets (both can be wiped out in the same round).

use crate::action::PlayerId;
use crate::map::SeaId;
use crate::marshal::MarshalId;
use crate::units::Kinds;
use serde::{Deserialize, Serialize};

pub type ShipId = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShipKind {
    Fleet,
    Transport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ship {
    pub id: ShipId,
    pub owner: PlayerId,
    pub kind: ShipKind,
    pub zone: SeaId,
    /// Armies aboard (transports only): the total of `units`.
    pub cargo: u32,
    /// The cargo by type `[infantry, cavalry, artillery]` (all infantry without unit types).
    pub units: Kinds,
    /// The ship's group (`GameState::group_of`): ships of one owner in one sea with the same
    /// `group` move together with `MoveGroup`. A new ship is its own group (its id).
    pub group: ShipId,
    /// A marshal's army transport: the cargo is part of this marshal's army (he is aboard
    /// the army's transports, which always share a group and a sea).
    pub marshal: Option<MarshalId>,
    /// Sea zones it may still move this turn (0 in the turn it was built).
    pub moves_left: u8,
    /// Has moved this turn (a transport can only load before it moves).
    pub moved: bool,
    /// Turn in which cargo was last loaded (no unloading in that same turn).
    pub loaded_turn: u32,
}

impl Ship {
    /// A new, empty ship with no moves this turn, alone in its group.
    pub fn new(id: ShipId, owner: PlayerId, kind: ShipKind, zone: SeaId) -> Ship {
        Ship { id, owner, kind, zone, cargo: 0, units: [0; 3], group: id, marshal: None, moves_left: 0, moved: false, loaded_turn: 0 }
    }

    /// Set the cargo to `k` (keeping `cargo` the total).
    pub fn set_units(&mut self, k: Kinds) {
        self.units = k;
        self.cargo = k[0] + k[1] + k[2];
    }
}

/// Exact outcome probabilities of a naval battle fought to the end, by DP over
/// (attacker fleets, defender fleets) with binomial hits per round.
pub struct NavalOdds {
    max: usize,
    /// Per (a, d): P(attacker wins, i.e. has fleets left), P(both wiped out).
    table: Vec<(f64, f64)>,
}

impl NavalOdds {
    /// Table for up to `max` fleets a side, where a fleet hits with probability `p_hit`.
    pub fn new(max: usize, p_hit: f64) -> NavalOdds {
        let n = max + 1;
        // binom[k][h] = P(h hits from k dice).
        let binom: Vec<Vec<f64>> = (0..n)
            .map(|k| {
                let mut row = vec![0.0; k + 1];
                row[0] = 1.0;
                for _ in 0..k {
                    for h in (0..row.len()).rev() {
                        row[h] = row[h] * (1.0 - p_hit) + if h > 0 { row[h - 1] * p_hit } else { 0.0 };
                    }
                }
                row
            })
            .collect();
        let mut table = vec![(0.0, 0.0); n * n];
        for a in 0..n {
            for d in 0..n {
                table[a * n + d] = if a == 0 && d == 0 {
                    (0.0, 1.0)
                } else if d == 0 {
                    (1.0, 0.0)
                } else if a == 0 {
                    (0.0, 0.0)
                } else {
                    // One round: attacker scores ha hits, defender hd. The no-hit outcome loops
                    // back to (a, d), so condition on at least one hit.
                    let (mut win, mut draw, mut stay) = (0.0, 0.0, 0.0);
                    for (ha, &pa) in binom[a].iter().enumerate() {
                        for (hd, &pd) in binom[d].iter().enumerate() {
                            let p = pa * pd;
                            if ha == 0 && hd == 0 {
                                stay += p;
                                continue;
                            }
                            let (a2, d2) = (a - hd.min(a), d - ha.min(d));
                            let (w, dr) = table[a2 * n + d2];
                            win += p * w;
                            draw += p * dr;
                        }
                    }
                    (win / (1.0 - stay), draw / (1.0 - stay))
                };
            }
        }
        NavalOdds { max, table }
    }

    /// P(the attacker ends with fleets and the defender with none).
    pub fn p_win(&self, a: u32, d: u32) -> f64 {
        self.get(a, d).0
    }

    /// P(both sides lose every fleet).
    pub fn p_draw(&self, a: u32, d: u32) -> f64 {
        self.get(a, d).1
    }

    fn get(&self, a: u32, d: u32) -> (f64, f64) {
        let (a, d) = (a as usize, d as usize);
        assert!(a <= self.max && d <= self.max, "naval odds table holds up to {} fleets", self.max);
        self.table[a * (self.max + 1) + d]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    #[test]
    fn small_cases_exact() {
        let o = NavalOdds::new(10, 0.5);
        // 1 v 1: each round is "only A hits", "only D hits", "both" or "neither", 1/4 each;
        // conditioned on a decisive round, win = draw = loss = 1/3.
        assert!((o.p_win(1, 1) - 1.0 / 3.0).abs() < 1e-12);
        assert!((o.p_draw(1, 1) - 1.0 / 3.0).abs() < 1e-12);
        assert_eq!(o.p_win(3, 0), 1.0);
        assert_eq!(o.p_win(0, 3), 0.0);
        // Both sides roll the same dice, so P(lose a v d) = P(win d v a).
        for a in 1..6 {
            for d in 1..6 {
                let loss = 1.0 - o.p_win(a, d) - o.p_draw(a, d);
                assert!((loss - o.p_win(d, a)).abs() < 1e-12);
            }
        }
        assert!(o.p_win(4, 2) > 0.8 && o.p_win(2, 4) < 0.2);
    }

    #[test]
    fn matches_simulation() {
        let o = NavalOdds::new(10, 0.5);
        let mut rng = Rng::new(7);
        for &(a0, d0) in &[(1u32, 1u32), (3, 2), (2, 3), (5, 5)] {
            let (mut wins, mut draws, n) = (0, 0, 40_000);
            for _ in 0..n {
                let (mut a, mut d) = (a0, d0);
                while a > 0 && d > 0 {
                    let ha = (0..a).filter(|_| rng.die() >= 4).count() as u32;
                    let hd = (0..d).filter(|_| rng.die() >= 4).count() as u32;
                    a -= hd.min(a);
                    d -= ha.min(d);
                }
                wins += (a > 0) as u32;
                draws += (a == 0 && d == 0) as u32;
            }
            let (pw, pd) = (wins as f64 / n as f64, draws as f64 / n as f64);
            assert!((pw - o.p_win(a0, d0)).abs() < 0.012, "{a0}v{d0}: sim {pw} vs {}", o.p_win(a0, d0));
            assert!((pd - o.p_draw(a0, d0)).abs() < 0.012, "{a0}v{d0}: sim {pd} vs {}", o.p_draw(a0, d0));
        }
    }
}
