//! Combat: the `Dice` source used by the rules, exact single-roll probabilities, and a
//! Markov-chain / DP battle oracle (P(win), expected survivors, outcome distribution).

use crate::rng::{streams, Rng};

/// Losses from one roll: `(attacker_losses, defender_losses)`.
pub type RollLosses = (u8, u8);

/// Where the rules get their randomness from. The game runner passes real dice, and a search
/// agent can pass its own implementation, e.g. one that samples precomputed outcome
/// distributions or forces a particular outcome bucket.
pub trait Dice {
    /// Resolve a single roll with `att` attacking dice (1..=3) against `def` defending dice (1..=2).
    fn roll(&mut self, att: u8, def: u8) -> RollLosses;

    /// Resolve a full battle (keep rolling at maximum dice until the attacker has no armies left
    /// to attack with, or the defender has none). `attackers` counts only the armies that can
    /// fight, i.e. it excludes the one that must stay behind.
    /// Returns `(attacker_losses, defender_losses, rolls)`.
    fn blitz(&mut self, attackers: u32, defenders: u32) -> (u32, u32, u32) {
        let (mut a, mut d, mut rolls) = (attackers, defenders, 0);
        while a > 0 && d > 0 {
            let (al, dl) = self.roll(a.min(3) as u8, d.min(2) as u8);
            a -= al as u32;
            d -= dl as u32;
            rolls += 1;
        }
        (attackers - a, defenders - d, rolls)
    }

    /// Uniform integer in `0..n` (card draws).
    fn below(&mut self, n: u32) -> u32;
}

/// Physical dice backed by an `Rng`. Card draws use a separate stream, so the number of
/// cards drawn doesn't change later dice rolls.
#[derive(Clone, Debug)]
pub struct RngDice {
    pub rng: Rng,
    pub cards: Rng,
}

impl RngDice {
    pub fn new(mut rng: Rng) -> Self {
        let cards = Rng::new(rng.next_u64() ^ 0xC4A2_D5E1_0000_0003);
        RngDice { rng, cards }
    }

    /// The real dice for a game, from the game seed's DICE and CARDS streams.
    pub fn for_game(seed: u64) -> Self {
        RngDice { rng: Rng::stream(seed, streams::DICE), cards: Rng::stream(seed, streams::CARDS) }
    }
}

impl Dice for RngDice {
    #[inline]
    fn roll(&mut self, att: u8, def: u8) -> RollLosses {
        let mut a = [0u8; 3];
        let mut d = [0u8; 2];
        for x in a.iter_mut().take(att as usize) {
            *x = self.rng.die();
        }
        for x in d.iter_mut().take(def as usize) {
            *x = self.rng.die();
        }
        let a = &mut a[..att as usize];
        let d = &mut d[..def as usize];
        a.sort_unstable_by(|x, y| y.cmp(x));
        d.sort_unstable_by(|x, y| y.cmp(x));
        let mut losses = (0, 0);
        for (x, y) in a.iter().zip(d.iter()) {
            if x > y {
                losses.1 += 1;
            } else {
                losses.0 += 1;
            }
        }
        losses
    }

    fn below(&mut self, n: u32) -> u32 {
        self.cards.below(n)
    }
}

/// Exact distribution of one roll, found by enumerating every combination of dice.
/// Returns `(attacker_losses, defender_losses, probability)` for each possible outcome.
pub fn roll_distribution(att: u8, def: u8) -> Vec<(u8, u8, f64)> {
    assert!((1..=3).contains(&att) && (1..=2).contains(&def));
    let n = (att + def) as u32;
    let total = 6u32.pow(n);
    let pairs = att.min(def);
    let mut counts = vec![0u32; pairs as usize + 1]; // index = defender losses
    for code in 0..total {
        let mut c = code;
        let mut a: Vec<u8> = (0..att).map(|_| { let v = (c % 6) as u8 + 1; c /= 6; v }).collect();
        let mut d: Vec<u8> = (0..def).map(|_| { let v = (c % 6) as u8 + 1; c /= 6; v }).collect();
        a.sort_unstable_by(|x, y| y.cmp(x));
        d.sort_unstable_by(|x, y| y.cmp(x));
        let dl = a.iter().zip(d.iter()).filter(|(x, y)| x > y).count();
        counts[dl] += 1;
    }
    counts
        .iter()
        .enumerate()
        .filter(|(_, &c)| c > 0)
        .map(|(dl, &c)| (pairs - dl as u8, dl as u8, c as f64 / total as f64))
        .collect()
}

/// Precomputed battle odds for blitz battles of up to `max` x `max` armies.
///
/// `attackers` here counts the armies that can fight, which is the territory's armies minus 1.
/// The tables are filled by a DP over the absorbing Markov chain, which gives the same answer as
/// `(I - Q)^-1 R` but is simpler and cheaper.
#[derive(Clone, Debug)]
pub struct BattleOdds {
    max: usize,
    /// p_win[a][d] = P(attacker eliminates the defender), starting from a attackers vs d defenders.
    p_win: Vec<f64>,
    /// Expected attacker survivors (of the `a` attacking armies).
    e_att: Vec<f64>,
    /// Expected defender survivors.
    e_def: Vec<f64>,
    /// Single-roll tables indexed by [att_dice-1][def_dice-1].
    rolls: [[Vec<(u8, u8, f64)>; 2]; 3],
}

impl BattleOdds {
    pub fn new(max: usize) -> Self {
        let rolls = [
            [roll_distribution(1, 1), roll_distribution(1, 2)],
            [roll_distribution(2, 1), roll_distribution(2, 2)],
            [roll_distribution(3, 1), roll_distribution(3, 2)],
        ];
        let w = max + 1;
        let mut p_win = vec![0.0; w * w];
        let mut e_att = vec![0.0; w * w];
        let mut e_def = vec![0.0; w * w];
        for a in 0..=max {
            for d in 0..=max {
                let i = a * w + d;
                if d == 0 {
                    p_win[i] = 1.0;
                    e_att[i] = a as f64;
                    e_def[i] = 0.0;
                    continue;
                }
                if a == 0 {
                    p_win[i] = 0.0;
                    e_att[i] = 0.0;
                    e_def[i] = d as f64;
                    continue;
                }
                let (ad, dd) = (a.min(3), d.min(2));
                let (mut pw, mut ea, mut ed) = (0.0, 0.0, 0.0);
                for &(al, dl, p) in &rolls[ad - 1][dd - 1] {
                    let j = (a - al as usize) * w + (d - dl as usize);
                    pw += p * p_win[j];
                    ea += p * e_att[j];
                    ed += p * e_def[j];
                }
                p_win[i] = pw;
                e_att[i] = ea;
                e_def[i] = ed;
            }
        }
        BattleOdds { max, p_win, e_att, e_def, rolls }
    }

    pub fn max(&self) -> usize {
        self.max
    }

    #[inline]
    fn idx(&self, a: u32, d: u32) -> usize {
        let (a, d) = (a as usize, d as usize);
        assert!(a <= self.max && d <= self.max, "battle {a}v{d} exceeds table size {}", self.max);
        a * (self.max + 1) + d
    }

    /// P(attacker conquers) for `a` attacking armies (excluding the one left behind) vs `d`.
    /// Beyond the table size, falls back to a normal approximation of the ratio.
    pub fn p_win(&self, a: u32, d: u32) -> f64 {
        if a as usize <= self.max && d as usize <= self.max {
            self.p_win[self.idx(a, d)]
        } else {
            // Scale down preserving the ratio; good enough for large battles.
            let s = (self.max as f64) / (a.max(d) as f64);
            let (a2, d2) = (((a as f64) * s).round() as u32, ((d as f64) * s).round().max(1.0) as u32);
            self.p_win[self.idx(a2, d2)]
        }
    }

    /// `(expected attacker survivors, expected defender survivors)`.
    pub fn expected_survivors(&self, a: u32, d: u32) -> (f64, f64) {
        let i = self.idx(a.min(self.max as u32), d.min(self.max as u32));
        (self.e_att[i], self.e_def[i])
    }

    pub fn roll_table(&self, att: u8, def: u8) -> &[(u8, u8, f64)] {
        &self.rolls[att as usize - 1][def as usize - 1]
    }

    /// Full distribution of final states `(attackers_left, defenders_left, p)` for a blitz.
    /// This is the absorbing-state row of the Markov chain. It costs O(a*d) per call and is not
    /// cached.
    pub fn outcome_distribution(&self, a: u32, d: u32) -> Vec<(u32, u32, f64)> {
        let (a, d) = (a as usize, d as usize);
        let w = d + 1;
        // prob mass over transient states, processed in order of decreasing a+d.
        let mut mass = vec![0.0f64; (a + 1) * w];
        mass[a * w + d] = 1.0;
        let mut out = Vec::new();
        for total in (1..=a + d).rev() {
            for aa in (0..=a).rev() {
                if aa > total {
                    continue;
                }
                let dd = total - aa;
                if dd > d {
                    continue;
                }
                let m = mass[aa * w + dd];
                if m == 0.0 {
                    continue;
                }
                if aa == 0 || dd == 0 {
                    out.push((aa as u32, dd as u32, m));
                    continue;
                }
                for &(al, dl, p) in self.roll_table(aa.min(3) as u8, dd.min(2) as u8) {
                    mass[(aa - al as usize) * w + (dd - dl as usize)] += m * p;
                }
            }
        }
        out.sort_by(|x, y| (x.0, x.1).cmp(&(y.0, y.1)));
        out
    }
}

/// Dice that resolve a blitz with one draw from the exact outcome distribution instead of
/// rolling round by round. The results are statistically identical to `RngDice` (see the
/// tests). This is meant for fast simulation inside search.
pub struct OracleDice<'a> {
    pub odds: &'a BattleOdds,
    pub rng: Rng,
}

impl Dice for OracleDice<'_> {
    fn roll(&mut self, att: u8, def: u8) -> RollLosses {
        let r = self.rng.f64();
        let mut acc = 0.0;
        let table = self.odds.roll_table(att, def);
        for &(al, dl, p) in table {
            acc += p;
            if r < acc {
                return (al, dl);
            }
        }
        let last = table[table.len() - 1];
        (last.0, last.1)
    }

    fn blitz(&mut self, attackers: u32, defenders: u32) -> (u32, u32, u32) {
        if attackers as usize > self.odds.max() || defenders as usize > self.odds.max() {
            // Fall back to rolling.
            let mut d = RngDice::new(self.rng.clone());
            let r = d.blitz(attackers, defenders);
            self.rng = d.rng;
            return r;
        }
        let dist = self.odds.outcome_distribution(attackers, defenders);
        let r = self.rng.f64();
        let mut acc = 0.0;
        for &(a, d, p) in &dist {
            acc += p;
            if r < acc {
                return (attackers - a, defenders - d, 0);
            }
        }
        let (a, d, _) = *dist.last().unwrap();
        (attackers - a, defenders - d, 0)
    }

    fn below(&mut self, n: u32) -> u32 {
        self.rng.below(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    #[test]
    fn known_roll_probabilities() {
        // Published values for 3 attacking dice vs 2 defending.
        let t = roll_distribution(3, 2);
        let get = |al, dl| t.iter().find(|x| x.0 == al && x.1 == dl).unwrap().2;
        assert!(approx(get(0, 2), 2890.0 / 7776.0, 1e-12));
        assert!(approx(get(1, 1), 2611.0 / 7776.0, 1e-12));
        assert!(approx(get(2, 0), 2275.0 / 7776.0, 1e-12));
        // 1v1: attacker wins 15/36
        let t = roll_distribution(1, 1);
        assert!(approx(t.iter().find(|x| x.1 == 1).unwrap().2, 15.0 / 36.0, 1e-12));
        for a in 1..=3 {
            for d in 1..=2 {
                let s: f64 = roll_distribution(a, d).iter().map(|x| x.2).sum();
                assert!(approx(s, 1.0, 1e-12));
            }
        }
    }

    #[test]
    fn odds_table_properties() {
        let o = BattleOdds::new(30);
        // Monotone in attackers, anti-monotone in defenders.
        for d in 1..20 {
            for a in 1..20 {
                assert!(o.p_win(a + 1, d) >= o.p_win(a, d) - 1e-12);
                assert!(o.p_win(a, d + 1) <= o.p_win(a, d) + 1e-12);
            }
        }
        // Known value: 1 attacking army (2 on territory) vs 1 defender = 15/36.
        assert!(approx(o.p_win(1, 1), 15.0 / 36.0, 1e-12));
        // Outcome distribution sums to 1 and agrees with p_win.
        let dist = o.outcome_distribution(10, 7);
        let total: f64 = dist.iter().map(|x| x.2).sum();
        assert!(approx(total, 1.0, 1e-9));
        let win: f64 = dist.iter().filter(|x| x.1 == 0).map(|x| x.2).sum();
        assert!(approx(win, o.p_win(10, 7), 1e-9));
        let ea: f64 = dist.iter().map(|x| x.0 as f64 * x.2).sum();
        assert!(approx(ea, o.expected_survivors(10, 7).0, 1e-9));
    }

    #[test]
    fn simulation_matches_oracle() {
        let o = BattleOdds::new(20);
        let mut dice = RngDice::new(Rng::new(99));
        let n = 200_000;
        let (a, d) = (8u32, 6u32);
        let wins = (0..n).filter(|_| dice.blitz(a, d).1 == d).count();
        let p = wins as f64 / n as f64;
        let expected = o.p_win(a, d);
        let se = (expected * (1.0 - expected) / n as f64).sqrt();
        assert!((p - expected).abs() < 5.0 * se, "sim {p} vs exact {expected}");
    }

    #[test]
    fn oracle_dice_match_rolled_dice() {
        let o = BattleOdds::new(20);
        let mut od = OracleDice { odds: &o, rng: Rng::new(5) };
        let n = 100_000;
        let (a, d) = (5u32, 5u32);
        let mean_att_loss: f64 = (0..n).map(|_| od.blitz(a, d).0 as f64).sum::<f64>() / n as f64;
        let exact = a as f64 - o.expected_survivors(a, d).0;
        assert!((mean_att_loss - exact).abs() < 0.03, "{mean_att_loss} vs {exact}");
    }
}
