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

    /// Hits scored by `fleets` dice that each hit on `hit_on` or higher (naval combat).
    /// The default draws through `below`; `RngDice` rolls on its dice stream instead.
    fn fleet_hits(&mut self, fleets: u32, hit_on: u8) -> u32 {
        (0..fleets).filter(|_| self.below(6) + 1 >= hit_on as u32).count() as u32
    }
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

    fn fleet_hits(&mut self, fleets: u32, hit_on: u8) -> u32 {
        (0..fleets).filter(|_| self.rng.die() >= hit_on).count() as u32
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
    ///
    /// Beyond the table size: when the other side fits in half the table, the battle is the
    /// table's `max` battle with the extra armies added to the big side (exact while the big
    /// side still rolls its full dice, which it does unless it loses nearly all of `max`).
    /// Otherwise both sides are scaled down as in `p_win` and the survivors scaled back up.
    pub fn expected_survivors(&self, a: u32, d: u32) -> (f64, f64) {
        let max = self.max as u32;
        if a <= max && d <= max {
            let i = self.idx(a, d);
            return (self.e_att[i], self.e_def[i]);
        }
        if d <= max / 2 && a > max {
            let i = self.idx(max, d);
            return (self.e_att[i] + (a - max) as f64, self.e_def[i]);
        }
        if a <= max / 2 && d > max {
            let i = self.idx(a, max);
            return (self.e_att[i], self.e_def[i] + (d - max) as f64);
        }
        let s = self.max as f64 / a.max(d) as f64;
        let (a2, d2) = (((a as f64) * s).round() as u32, ((d as f64) * s).round().max(1.0) as u32);
        let i = self.idx(a2, d2);
        (self.e_att[i] / s, self.e_def[i] / s)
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

/// Precomputed final-outcome distributions for blitz battles up to `max` x `max`. Each cell is
/// built on first use (thread-safe) and stored both as a CDF (binary search) and as a Walker
/// alias table (O(1) sampling). Share one sampler between threads via `&` or `Arc`.
pub struct BlitzSampler {
    odds: BattleOdds,
    cells: Vec<std::sync::OnceLock<BlitzCell>>,
}

struct BlitzCell {
    /// Final `(attackers_left, defenders_left)`.
    outcomes: Box<[(u32, u32)]>,
    cdf: Box<[f64]>,
    alias_prob: Box<[f64]>,
    alias_idx: Box<[u32]>,
}

impl BlitzSampler {
    pub fn new(max: usize) -> Self {
        let odds = BattleOdds::new(max);
        let cells = (0..(max + 1) * (max + 1)).map(|_| std::sync::OnceLock::new()).collect();
        BlitzSampler { odds, cells }
    }

    pub fn odds(&self) -> &BattleOdds {
        &self.odds
    }

    /// Build every cell now, instead of on first use (e.g. before timing anything).
    pub fn warm(&self) {
        let m = self.odds.max() as u32;
        for a in 1..=m {
            for d in 1..=m {
                self.cell(a, d);
            }
        }
    }

    fn cell(&self, a: u32, d: u32) -> &BlitzCell {
        let i = a as usize * (self.odds.max() + 1) + d as usize;
        self.cells[i].get_or_init(|| {
            let dist = self.odds.outcome_distribution(a, d);
            let outcomes: Box<[(u32, u32)]> = dist.iter().map(|x| (x.0, x.1)).collect();
            let mut acc = 0.0;
            let mut cdf: Box<[f64]> = dist.iter().map(|x| { acc += x.2; acc }).collect();
            *cdf.last_mut().unwrap() = 1.0;
            let (alias_prob, alias_idx) = alias_table(&dist.iter().map(|x| x.2).collect::<Vec<_>>());
            BlitzCell { outcomes, cdf, alias_prob, alias_idx }
        })
    }

    fn in_range(&self, a: u32, d: u32) -> bool {
        (a as usize) <= self.odds.max() && (d as usize) <= self.odds.max()
    }

    /// Sample the remaining armies `(attackers_left, defenders_left)` with a uniform `u` in [0, 1), by binary search on the CDF.
    #[inline]
    pub fn sample_cdf(&self, a: u32, d: u32, u: f64) -> (u32, u32) {
        let c = self.cell(a, d);
        let i = c.cdf.partition_point(|&x| x <= u).min(c.cdf.len() - 1);
        c.outcomes[i]
    }

    /// Sample with the alias method using one 64-bit random word.
    #[inline]
    pub fn sample_alias(&self, a: u32, d: u32, bits: u64) -> (u32, u32) {
        let c = self.cell(a, d);
        let n = c.outcomes.len() as u64;
        let i = (((bits >> 32) * n) >> 32) as usize;
        let u = (bits & 0xFFFF_FFFF) as f64 * (1.0 / 4_294_967_296.0);
        if u < c.alias_prob[i] { c.outcomes[i] } else { c.outcomes[c.alias_idx[i] as usize] }
    }
}

/// Walker/Vose alias table for a discrete distribution.
fn alias_table(p: &[f64]) -> (Box<[f64]>, Box<[u32]>) {
    let n = p.len();
    let mut prob = vec![0.0; n];
    let mut alias = vec![0u32; n];
    let mut scaled: Vec<f64> = p.iter().map(|x| x * n as f64).collect();
    let (mut small, mut large): (Vec<usize>, Vec<usize>) = (0..n).partition(|&i| scaled[i] < 1.0);
    while !small.is_empty() && !large.is_empty() {
        let s = small.pop().unwrap();
        let l = *large.last().unwrap();
        prob[s] = scaled[s];
        alias[s] = l as u32;
        scaled[l] -= 1.0 - scaled[s];
        if scaled[l] < 1.0 {
            large.pop();
            small.push(l);
        }
    }
    for i in large.into_iter().chain(small) {
        prob[i] = 1.0;
    }
    (prob.into(), alias.into())
}

/// How a `SampledDice` resolves blitzes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlitzMethod {
    /// Roll by roll, each roll drawn from the exact single-roll table (one random draw per roll).
    RollTable,
    /// One draw from the cached outcome distribution, by binary search on the CDF.
    Cdf,
    /// One draw from the cached outcome distribution, by the alias method.
    Alias,
}

/// Fast dice for simulation inside search. All methods are statistically identical to
/// `RngDice` (see tests) but draw fewer random numbers.
pub struct SampledDice<'a> {
    pub sampler: &'a BlitzSampler,
    pub rng: Rng,
    pub method: BlitzMethod,
}

impl Dice for SampledDice<'_> {
    #[inline]
    fn roll(&mut self, att: u8, def: u8) -> RollLosses {
        let r = self.rng.f64();
        let table = self.sampler.odds.roll_table(att, def);
        let mut acc = 0.0;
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
        let cached = self.method != BlitzMethod::RollTable && self.sampler.in_range(attackers, defenders);
        if !cached {
            // Default roll-by-roll loop, using `roll` above.
            let (mut a, mut d, mut rolls) = (attackers, defenders, 0);
            while a > 0 && d > 0 {
                let (al, dl) = self.roll(a.min(3) as u8, d.min(2) as u8);
                a -= al as u32;
                d -= dl as u32;
                rolls += 1;
            }
            return (attackers - a, defenders - d, rolls);
        }
        let (a, d) = match self.method {
            BlitzMethod::Cdf => self.sampler.sample_cdf(attackers, defenders, self.rng.f64()),
            _ => self.sampler.sample_alias(attackers, defenders, self.rng.next_u64()),
        };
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

    /// Chi-square goodness of fit of each blitz method against the exact outcome distribution.
    #[test]
    fn sampled_dice_match_exact_distribution() {
        let sampler = BlitzSampler::new(30);
        for &(a, d) in &[(1u32, 1u32), (3, 2), (8, 6), (20, 15)] {
            let exact = sampler.odds().outcome_distribution(a, d);
            let n = 200_000;
            let mut methods: Vec<(&str, Box<dyn Dice + '_>)> = vec![
                ("rolled", Box::new(RngDice::new(Rng::new(a as u64 * 31 + d as u64)))),
            ];
            for m in [BlitzMethod::RollTable, BlitzMethod::Cdf, BlitzMethod::Alias] {
                methods.push((
                    "sampled",
                    Box::new(SampledDice { sampler: &sampler, rng: Rng::new(7 + a as u64 + d as u64), method: m }),
                ));
            }
            for (name, dice) in methods.iter_mut() {
                let mut counts = std::collections::HashMap::new();
                for _ in 0..n {
                    let (al, dl, _) = dice.blitz(a, d);
                    *counts.entry((a - al, d - dl)).or_insert(0u64) += 1;
                }
                // Pool outcomes with expected count < 5 into one bin.
                let (mut chi2, mut bins, mut pooled_e, mut pooled_o) = (0.0, 0, 0.0, 0.0);
                for &(x, y, p) in &exact {
                    let e = p * n as f64;
                    let o = *counts.get(&(x, y)).unwrap_or(&0) as f64;
                    if e < 5.0 {
                        pooled_e += e;
                        pooled_o += o;
                    } else {
                        chi2 += (o - e).powi(2) / e;
                        bins += 1;
                    }
                }
                if pooled_e > 0.0 {
                    chi2 += (pooled_o - pooled_e).powi(2) / pooled_e.max(1e-9);
                    bins += 1;
                }
                let dof = (bins - 1).max(1) as f64;
                // Generous bound (~ mean + 6 sd) so the test is not flaky but catches real bias.
                let bound = dof + 6.0 * (2.0 * dof).sqrt() + 10.0;
                assert!(chi2 < bound, "{name} {a}v{d}: chi2 {chi2:.1} over {dof} dof");
                let total: u64 = counts.values().sum();
                assert_eq!(total, n);
            }
        }
    }

    #[test]
    fn alias_table_reproduces_probabilities() {
        let p = [0.1, 0.5, 0.05, 0.35];
        let (prob, alias) = alias_table(&p);
        let n = p.len() as f64;
        for (j, &pj) in p.iter().enumerate() {
            // P(j) = (prob[j] + sum over i aliasing to j of (1 - prob[i])) / n
            let mut q = prob[j];
            for i in 0..p.len() {
                if alias[i] as usize == j && i != j {
                    q += 1.0 - prob[i];
                }
            }
            assert!((q / n - pj).abs() < 1e-12, "outcome {j}");
        }
    }

    #[test]
    fn expected_survivors_beyond_the_table() {
        // A small table against a big one standing in for the exact answer.
        let (small, big) = (BattleOdds::new(40), BattleOdds::new(240));
        for &(a, d) in &[(60u32, 5u32), (200, 20), (15, 100), (5, 200), (100, 60), (230, 200), (60, 90)] {
            let (ea, ed) = small.expected_survivors(a, d);
            let (xa, xd) = big.expected_survivors(a, d);
            // Losses within 10% of the exact losses (or 1 army).
            let tol = |x: f64| (0.1 * x).max(1.0);
            assert!((ea - xa).abs() <= tol(a as f64 - xa), "{a}v{d} attacker {ea} vs {xa}");
            assert!((ed - xd).abs() <= tol(d as f64 - xd), "{a}v{d} defender {ed} vs {xd}");
        }
        // The old clamp charged a 1000-army blitz on 3 defenders about 920 losses.
        let o = BattleOdds::new(80);
        assert!(1000.0 - o.expected_survivors(1000, 3).0 < 5.0);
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
