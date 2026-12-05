//! Unit types and typed combat (Napoleonic ruleset, step 4; `docs/rules-napoleonic.md`,
//! "Unit types: implemented (step 4)").
//!
//! A force is a composition `[infantry, cavalry, artillery]`. Combat is Shogun-style phased
//! fire with A&A dice: each unit rolls one d6 and hits on its value or less.
//! - **Opening salvo** (army battles and blitzes): both sides' artillery fire once.
//! - **Each round:** a ranged phase (artillery, both sides at once), casualties removed; then
//!   a melee phase (infantry and cavalry, both sides at once), casualties removed. Earlier
//!   fire thins later fire.
//! - Attack values: infantry 1 (2 when supported, one infantry per living artillery),
//!   cavalry 3, artillery 2. Defence values: infantry 2, cavalry 2, artillery 2.
//! - Casualties are taken cheapest first and keep cavalry longest: infantry, then artillery,
//!   then cavalry.

use crate::battle::Dice;
use crate::rules::UnitRules;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitKind {
    Infantry,
    Cavalry,
    Artillery,
}

pub const INF: usize = 0;
pub const CAV: usize = 1;
pub const ART: usize = 2;

impl UnitKind {
    pub fn index(self) -> usize {
        match self {
            UnitKind::Infantry => INF,
            UnitKind::Cavalry => CAV,
            UnitKind::Artillery => ART,
        }
    }
}

/// A force's units by kind: `[infantry, cavalry, artillery]`.
pub type Kinds = [u32; 3];

pub fn total(k: &Kinds) -> u32 {
    k[0] + k[1] + k[2]
}

pub fn add(a: &mut Kinds, b: &Kinds) {
    for i in 0..3 {
        a[i] += b[i];
    }
}

pub fn sub(a: &mut Kinds, b: &Kinds) {
    for i in 0..3 {
        a[i] -= b[i];
    }
}

/// Casualty order: infantry, then artillery, then cavalry.
pub const CASUALTY_ORDER: [usize; 3] = [INF, ART, CAV];

/// Order of the default mix for garrison moves (occupation and fortify given only a count):
/// infantry, then cavalry, then artillery (guns stay back).
pub const MOVE_ORDER: [usize; 3] = [INF, CAV, ART];

/// The `n` units of `k` that move by default, by `MOVE_ORDER`.
pub fn pick_moving(k: &Kinds, n: u32) -> Kinds {
    take_in_order(k, n, &MOVE_ORDER)
}

/// The `n` units of `k` lost as casualties, by `CASUALTY_ORDER`.
pub fn pick_casualties(k: &Kinds, n: u32) -> Kinds {
    take_in_order(k, n, &CASUALTY_ORDER)
}

/// `k` without the one unit that stays behind to hold a territory (the cheapest, as for a
/// casualty: an infantry if there is one, then an artillery, then a cavalry).
pub fn without_keeper(k: &Kinds) -> Kinds {
    let mut out = *k;
    sub(&mut out, &pick_casualties(k, 1));
    out
}

/// `k` cut down to `n` units, dropping the cheapest first (infantry, artillery, cavalry):
/// what an army commits when only `n` of its units may go.
pub fn keep_best(k: &Kinds, n: u32) -> Kinds {
    let mut out = *k;
    sub(&mut out, &pick_casualties(k, total(k).saturating_sub(n)));
    out
}

/// A few typed mixes of at most `n` units from `avail`, for agents (the search stays small):
/// infantry first (guns stay back), cavalry forward, guns first, and everything that may go.
/// Deduplicated, never empty when `avail` has units and `n > 0`.
pub fn candidate_mixes(avail: &Kinds, n: u32) -> Vec<Kinds> {
    let mut out: Vec<Kinds> = Vec::new();
    for order in [[INF, CAV, ART], [CAV, INF, ART], [ART, INF, CAV]] {
        let k = take_in_order(avail, n, &order);
        if total(&k) > 0 && !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

pub fn take_in_order(k: &Kinds, n: u32, order: &[usize; 3]) -> Kinds {
    let mut out = [0; 3];
    let mut left = n;
    for &i in order {
        let t = left.min(k[i]);
        out[i] = t;
        left -= t;
    }
    out
}

/// Is `a` unit by unit within `b`?
pub fn within(a: &Kinds, b: &Kinds) -> bool {
    (0..3).all(|i| a[i] <= b[i])
}

/// Spread `hits` over several contributions by casualty order across the whole side: all
/// infantry first (from the largest holder of infantry), then artillery, then cavalry.
pub fn allocate(contribs: &[Kinds], hits: u32) -> Vec<Kinds> {
    let mut left: Vec<Kinds> = contribs.to_vec();
    let mut loss = vec![[0u32; 3]; contribs.len()];
    let mut h = hits;
    for &k in &CASUALTY_ORDER {
        while h > 0 {
            let Some(i) = (0..left.len()).filter(|&i| left[i][k] > 0).max_by_key(|&i| (left[i][k], std::cmp::Reverse(i))) else { break };
            left[i][k] -= 1;
            loss[i][k] += 1;
            h -= 1;
        }
    }
    loss
}

/// `n` dice hitting on `value` or less. Rolled through `Dice::fleet_hits` (hitting on
/// `7 - value` or more is the same chance), which real game dice roll on their dice stream.
pub(crate) fn roll<D: Dice + ?Sized>(dice: &mut D, n: u32, value: u32) -> u32 {
    if n == 0 || value == 0 {
        return 0;
    }
    dice.fleet_hits(n, (7 - value.min(6)) as u8)
}

/// Hits of the artillery of `side` (ranged phase or opening salvo).
pub fn ranged_hits<D: Dice + ?Sized>(side: &Kinds, _attacker: bool, dice: &mut D) -> u32 {
    roll(dice, side[ART], 2)
}

/// Combat values the rules can change (`UnitRules::infantry_attack`, `supported_attack`), and
/// the value of each side's marshal die in melee (`UnitRules::marshal_die`; 0: no die). The
/// default is the step-4 table with no marshal dice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combat {
    /// Attack value of an infantry with no artillery beside it.
    pub infantry_attack: u32,
    /// Attack value of an infantry paired with a living artillery (one per gun).
    pub supported_attack: u32,
    /// Value of the attacking side's marshal die in the melee phase (0: none).
    pub att_die: u32,
    /// Value of the defending side's marshal die in the melee phase (0: none).
    pub def_die: u32,
}

impl Default for Combat {
    fn default() -> Self {
        Combat { infantry_attack: 1, supported_attack: 2, att_die: 0, def_die: 0 }
    }
}

impl Combat {
    /// The rules' values, no marshal dice.
    pub fn from_rules(r: &UnitRules) -> Self {
        Combat { infantry_attack: r.infantry_attack, supported_attack: r.supported_attack, att_die: 0, def_die: 0 }
    }

    /// With the marshal dice of a battle (`UnitRules::marshal_die`): the attacking side's
    /// marshal rolls at cavalry's attack value (3), the defending side's at its defence (2).
    pub fn with_marshals(mut self, r: &UnitRules, att: bool, def: bool) -> Self {
        if r.marshal_die {
            self.att_die = if att { 3 } else { 0 };
            self.def_die = if def { 2 } else { 0 };
        }
        self
    }

    /// The same values without marshal dice (a free round of a retreat).
    pub fn without_dice(self) -> Self {
        Combat { att_die: 0, def_die: 0, ..self }
    }
}

/// Hits of the infantry and cavalry of `side` (melee phase), with the side's marshal die if
/// `c` gives it one.
pub fn melee_hits<D: Dice + ?Sized>(side: &Kinds, attacker: bool, c: &Combat, dice: &mut D) -> u32 {
    if attacker {
        let supported = side[INF].min(side[ART]);
        roll(dice, supported, c.supported_attack) + roll(dice, side[INF] - supported, c.infantry_attack) + roll(dice, side[CAV], 3) + roll(dice, 1, c.att_die)
    } else {
        roll(dice, side[INF], 2) + roll(dice, side[CAV], 2) + roll(dice, 1, c.def_die)
    }
}

/// One side's fire in a combat phase by firing type `[infantry, cavalry, artillery, marshal]`:
/// the dice rolled and the dice that hit (for the battle event's `phases`); the marshal slot is
/// the side's marshal die in melee (`Combat::att_die` / `def_die`). Rolls exactly the dice
/// [`ranged_hits`] (`ranged`) or [`melee_hits`] rolls, in the same order, so the hits add up to
/// theirs on the same dice stream. Keep the two in step.
pub fn fire_by_type<D: Dice + ?Sized>(side: &Kinds, attacker: bool, ranged: bool, c: &Combat, dice: &mut D) -> ([u32; 4], [u32; 4]) {
    let mut n = [0u32; 4];
    let mut h = [0u32; 4];
    if ranged {
        n[ART] = side[ART];
        h[ART] = roll(dice, side[ART], 2);
        return (n, h);
    }
    let die = if attacker { c.att_die } else { c.def_die };
    if attacker {
        let supported = side[INF].min(side[ART]);
        n[INF] = side[INF];
        h[INF] = roll(dice, supported, c.supported_attack) + roll(dice, side[INF] - supported, c.infantry_attack);
        n[CAV] = side[CAV];
        h[CAV] = roll(dice, side[CAV], 3);
    } else {
        n[INF] = side[INF];
        h[INF] = roll(dice, side[INF], 2);
        n[CAV] = side[CAV];
        h[CAV] = roll(dice, side[CAV], 2);
    }
    if die > 0 {
        n[3] = 1;
        h[3] = roll(dice, 1, die);
    }
    (n, h)
}

/// Hits of a free round of fire (a retreating enemy doesn't fire back): every unit of the
/// winner fires once at its value (attack values if the winner attacked); no marshal die.
pub fn free_round_hits<D: Dice + ?Sized>(side: &Kinds, attacker: bool, c: &Combat, dice: &mut D) -> u32 {
    ranged_hits(side, attacker, dice) + melee_hits(side, attacker, &c.without_dice(), dice)
}

/// Pursuit: each of the winner's cavalry rolls `r.pursuit_dice` dice, hitting on
/// `r.pursuit_value` or less.
pub fn pursuit_hits<D: Dice + ?Sized>(side: &Kinds, r: &UnitRules, dice: &mut D) -> u32 {
    roll(dice, side[CAV] * r.pursuit_dice, r.pursuit_value)
}

/// Cavalry screen: hits of the free round and pursuit that the retreating side's cavalry
/// cancel (each rolls one die, cancelling a hit on `r.cavalry_screen` or less), at most `hits`.
pub fn screen_hits<D: Dice + ?Sized>(retreating: &Kinds, r: &UnitRules, hits: u32, dice: &mut D) -> u32 {
    if hits == 0 {
        return 0;
    }
    roll(dice, retreating[CAV], r.cavalry_screen).min(hits)
}

/// Retreat hits on `retreating` from `winner`: (free round, pursuit), after the retreating
/// cavalry's screen (which cancels free-round hits first). `attacker` says whether the winner
/// attacked (its free round fires at attack values).
pub fn retreat_hits<D: Dice + ?Sized>(winner: &Kinds, attacker: bool, retreating: &Kinds, r: &UnitRules, dice: &mut D) -> (u32, u32) {
    let free = free_round_hits(winner, attacker, &Combat::from_rules(r), dice);
    let pursuit = pursuit_hits(winner, r, dice);
    let screened = screen_hits(retreating, r, free + pursuit, dice);
    let f = free.saturating_sub(screened);
    (f, pursuit - (screened - (free - f)))
}

/// Hits on the defender when both sides would be wiped out in the same phase: the defender
/// keeps its last unit (a territory is never left empty, and the attacker can't occupy with
/// no one left).
pub fn cap_mutual(ha: u32, hd: u32, att_units: u32, def_units: u32) -> u32 {
    if hd >= att_units && ha >= def_units && def_units > 0 { def_units - 1 } else { ha }
}

/// One phase between two single forces: both fire, then casualties come off. Returns the
/// losses (attacker, defender).
pub fn exchange<D: Dice + ?Sized>(att: &mut Kinds, def: &mut Kinds, ranged: bool, c: &Combat, dice: &mut D) -> (Kinds, Kinds) {
    let (ha, hd) = if ranged {
        (ranged_hits(att, true, dice), ranged_hits(def, false, dice))
    } else {
        (melee_hits(att, true, c, dice), melee_hits(def, false, c, dice))
    };
    let ha = cap_mutual(ha, hd, total(att), total(def));
    let la = pick_casualties(att, hd);
    let ld = pick_casualties(def, ha);
    sub(att, &la);
    sub(def, &ld);
    (la, ld)
}

/// A battle between two single forces fought to the end (a skirmish, or a battle with no
/// retreat): opening salvo if `salvo`, then rounds of ranged and melee phases. Returns the
/// rounds fought; `att` and `def` are left with the survivors. A round with no units able to
/// hit on either side ends the battle (stalemate: the defender holds).
pub fn fight_to_end<D: Dice + ?Sized>(att: &mut Kinds, def: &mut Kinds, salvo: bool, c: &Combat, dice: &mut D) -> u32 {
    if salvo {
        exchange(att, def, true, c, dice);
    }
    let mut rounds = 0;
    while total(att) > 0 && total(def) > 0 {
        rounds += 1;
        exchange(att, def, true, c, dice);
        if total(att) == 0 || total(def) == 0 {
            break;
        }
        exchange(att, def, false, c, dice);
        if rounds > 500 {
            break;
        }
    }
    rounds
}

/// Simulated battles per estimate in [`p_win`].
pub const SIMS: u32 = 256;

thread_local! {
    static ODDS: std::cell::RefCell<std::collections::HashMap<(Kinds, Kinds, bool, Combat), (f64, f64, f64)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Estimated chance that `att` destroys `def` fighting to the end (opening salvo first if
/// `salvo`): see [`estimate`].
pub fn p_win(att: &Kinds, def: &Kinds, salvo: bool) -> f64 {
    estimate(att, def, salvo).0
}

/// `(P(att destroys def), expected attacker losses)` fighting to the end (opening salvo first
/// if `salvo`), from [`SIMS`] simulated battles on a fixed seed derived from the forces, so
/// the answer is deterministic and draws nothing from any game's dice. Cached per thread.
pub fn estimate(att: &Kinds, def: &Kinds, salvo: bool) -> (f64, f64) {
    let (p, la, _) = estimate_losses(att, def, salvo);
    (p, la)
}

/// [`estimate`] with the expected defender losses too: `(P(win), attacker losses, defender
/// losses)`.
pub fn estimate_losses(att: &Kinds, def: &Kinds, salvo: bool) -> (f64, f64, f64) {
    estimate_losses_with(att, def, salvo, &Combat::default())
}

/// [`p_win`] under combat values `c` (rule options, marshal dice).
pub fn p_win_with(att: &Kinds, def: &Kinds, salvo: bool, c: &Combat) -> f64 {
    estimate_losses_with(att, def, salvo, c).0
}

/// [`estimate`] under combat values `c`.
pub fn estimate_with(att: &Kinds, def: &Kinds, salvo: bool, c: &Combat) -> (f64, f64) {
    let (p, la, _) = estimate_losses_with(att, def, salvo, c);
    (p, la)
}

/// [`estimate_losses`] under combat values `c`. With the default values the seed and so the
/// answers are those of the step-4 estimate.
pub fn estimate_losses_with(att: &Kinds, def: &Kinds, salvo: bool, c: &Combat) -> (f64, f64, f64) {
    if total(def) == 0 {
        return (1.0, 0.0, 0.0);
    }
    if total(att) == 0 {
        return (0.0, 0.0, 0.0);
    }
    let key = (*att, *def, salvo, *c);
    if let Some(p) = ODDS.with(|c| c.borrow().get(&key).copied()) {
        return p;
    }
    let mut seed = 0x5EED_0000_0000_0004u64;
    for v in att.iter().chain(def.iter()) {
        seed = crate::rng::mix(seed, *v as u64);
    }
    if *c != Combat::default() {
        for v in [c.infantry_attack, c.supported_attack, c.att_die, c.def_die] {
            seed = crate::rng::mix(seed, v as u64);
        }
    }
    let mut dice = SimDice(crate::rng::Rng::new(crate::rng::mix(seed, salvo as u64)));
    let (mut wins, mut lost, mut killed) = (0u32, 0u64, 0u64);
    for _ in 0..SIMS {
        let (mut a, mut d) = (*att, *def);
        fight_to_end(&mut a, &mut d, salvo, c, &mut dice);
        if total(&d) == 0 {
            wins += 1;
        }
        lost += (total(att) - total(&a)) as u64;
        killed += (total(def) - total(&d)) as u64;
    }
    let n = SIMS as f64;
    let r = (wins as f64 / n, lost as f64 / n, killed as f64 / n);
    ODDS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 500_000 {
            c.clear();
        }
        c.insert(key, r);
    });
    r
}

struct SimDice(crate::rng::Rng);
impl Dice for SimDice {
    fn roll(&mut self, _: u8, _: u8) -> (u8, u8) {
        unreachable!("typed combat rolls single dice")
    }
    fn below(&mut self, n: u32) -> u32 {
        self.0.below(n)
    }
    fn fleet_hits(&mut self, n: u32, hit_on: u8) -> u32 {
        (0..n).filter(|_| self.0.die() >= hit_on).count() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Always(u32);
    impl Dice for Always {
        fn roll(&mut self, _: u8, _: u8) -> (u8, u8) {
            (0, 0)
        }
        fn below(&mut self, _: u32) -> u32 {
            self.0
        }
        fn fleet_hits(&mut self, n: u32, hit_on: u8) -> u32 {
            // A&A die `self.0 + 1` hits on `value = 7 - hit_on` or less.
            if self.0 + 1 <= 7 - hit_on as u32 { n } else { 0 }
        }
    }

    /// `fire_by_type` rolls what `ranged_hits` / `melee_hits` roll, hit for hit.
    #[test]
    fn fire_by_type_matches_the_phase_hits() {
        let combats = [
            Combat::default(),
            Combat { infantry_attack: 2, supported_attack: 3, att_die: 3, def_die: 2 },
            Combat { infantry_attack: 1, supported_attack: 2, att_die: 0, def_die: 2 },
        ];
        for seed in 0..200u64 {
            let mut r = crate::rng::Rng::new(seed);
            let side = [r.below(9), r.below(5), r.below(5)];
            for c in &combats {
                for (attacker, ranged) in [(true, true), (false, true), (true, false), (false, false)] {
                    let mut d1 = SimDice(crate::rng::Rng::new(seed + 1000));
                    let mut d2 = SimDice(crate::rng::Rng::new(seed + 1000));
                    let want = if ranged { ranged_hits(&side, attacker, &mut d1) } else { melee_hits(&side, attacker, c, &mut d1) };
                    let (n, h) = fire_by_type(&side, attacker, ranged, c, &mut d2);
                    assert_eq!(h.iter().sum::<u32>(), want);
                    assert!((0..4).all(|k| h[k] <= n[k]));
                    let die = if attacker { c.att_die } else { c.def_die };
                    assert_eq!(n[3], u32::from(!ranged && die > 0), "the marshal die is logged");
                    assert_eq!(d1.0.below(1 << 30), d2.0.below(1 << 30), "same dice consumed");
                }
            }
        }
    }

    #[test]
    fn orders_and_allocation() {
        assert_eq!(pick_moving(&[2, 1, 1], 3), [2, 1, 0]);
        assert_eq!(without_keeper(&[0, 1, 1]), [0, 1, 0]);
        assert_eq!(keep_best(&[3, 1, 2], 4), [1, 1, 2]);
        assert_eq!(candidate_mixes(&[2, 1, 1], 2), vec![[2, 0, 0], [1, 1, 0], [1, 0, 1]]);
        assert_eq!(pick_casualties(&[2, 1, 1], 3), [2, 0, 1]);
        let loss = allocate(&[[1, 2, 0], [3, 0, 1]], 5);
        assert_eq!(loss, vec![[1, 0, 0], [3, 0, 1]]);
        assert_eq!(allocate(&[[0, 2, 0]], 5), vec![[0, 2, 0]]);
    }

    #[test]
    fn phased_fire_thins_later_fire() {
        // Every die rolls 1: every unit hits. Salvo: 1 artillery each side kills one infantry.
        let (mut a, mut d) = ([3, 0, 1], [3, 0, 1]);
        exchange(&mut a, &mut d, true, &Combat::default(), &mut Always(0));
        assert_eq!((a, d), ([2, 0, 1], [2, 0, 1]));
        // Melee: 2 attacker infantry hit (both, value 2 with support for one), 2 defenders hit.
        exchange(&mut a, &mut d, false, &Combat::default(), &mut Always(0));
        assert_eq!((a, d), ([0, 0, 1], [0, 0, 1]));
        // Every die rolls 6: nothing ever hits, so the battle stalls and the defender holds.
        let (mut a, mut d) = ([3, 0, 0], [1, 0, 0]);
        fight_to_end(&mut a, &mut d, true, &Combat::default(), &mut Always(5));
        assert_eq!(total(&d), 1);
    }

    #[test]
    fn pursuit_and_screen() {
        let mut r = UnitRules { pursuit_dice: 2, pursuit_value: 3, cavalry_screen: 0, ..Default::default() };
        // Every die rolls 1: the winner's 2 infantry and 1 cavalry hit in the free round
        // (3 hits) and its cavalry hits twice in pursuit.
        assert_eq!(retreat_hits(&[2, 1, 0], true, &[4, 2, 0], &r, &mut Always(0)), (3, 2));
        // A screen of 6: each of the 2 retreating cavalry cancels a hit, free-round hits first.
        r.cavalry_screen = 6;
        assert_eq!(retreat_hits(&[2, 1, 0], true, &[4, 2, 0], &r, &mut Always(0)), (1, 2));
        assert_eq!(retreat_hits(&[0, 1, 0], true, &[4, 4, 0], &r, &mut Always(0)), (0, 0));
        // Every die rolls 4: the screen (6) still cancels, pursuit at 3 misses.
        assert_eq!(retreat_hits(&[2, 1, 0], true, &[4, 1, 0], &r, &mut Always(3)), (0, 0));
    }

    #[test]
    fn simulated_odds_are_sane() {
        let p = p_win(&[10, 0, 0], &[3, 0, 0], true);
        assert!(p > 0.8, "{p}");
        assert_eq!(p, p_win(&[10, 0, 0], &[3, 0, 0], true));
        // Guns and horse beat the same number of foot.
        assert!(p_win(&[6, 3, 3], &[12, 0, 0], true) > p_win(&[12, 0, 0], &[12, 0, 0], true));
    }
}
