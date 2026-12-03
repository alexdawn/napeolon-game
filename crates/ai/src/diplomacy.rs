//! The heuristic agents' diplomacy (diplomacy round; `docs/europe.md`, "Diplomacy"): the value
//! of a deal to a power ("plan score"), answering offers, making offers, and the subsidy rule.
//! Shared by greedy (and so MCTS's rollouts and priors), wolf and hahn. Everything here is a
//! cheap function of the public state and attitudes.

use crate::attitudes::AttitudeView;
use crate::util::{border_pairs, friendliness};
use engine::politics::{Offer, TreatyKind};
use engine::{Action, GameState, Phase, PlayerId};

/// The least friendliness toward a proposer an agent accepts from (unless desperate).
pub const ACCEPT_FRIENDLINESS: f64 = -0.1;
/// The least friendliness, both ways, for a trade treaty (trade follows good relations).
pub const TRADE_FRIENDLINESS: f64 = 0.1;
/// The least value to the proposer for an agent to make an offer.
pub const PROPOSE_MARGIN: f64 = 1.0;
/// A hopeful offer to another AI (one it may refuse): the deal may be worth this much less
/// than nothing to the responder by the proposer's reckoning.
pub const HOPE_MARGIN: f64 = 1.0;
/// ... and the proposer must value it this much more than its best sure offer.
pub const HOPE_GAIN: f64 = 2.0;
/// Hopeful offers are tried on about one turn in this many where one is on the table.
pub const HOPE_EVERY: u64 = 4;

/// Units of `p` standing next to territory of `q` (garrisons and armies on `p`'s side of
/// their common border).
pub fn front_units(s: &GameState, p: PlayerId, q: PlayerId) -> u32 {
    s.owned_by(p).filter(|&t| s.map.neighbours(t).iter().any(|&m| s.owner[m as usize] == q)).map(|t| s.armies[t as usize]).sum()
}

/// Is `p` among the weakest: the fewest VP and below the median income of the living majors?
fn losing(s: &GameState, p: PlayerId) -> bool {
    let majors: Vec<PlayerId> = (0..s.num_players).filter(|&q| s.alive[q as usize] && !s.is_minor(q)).collect();
    if majors.len() < 3 {
        return false;
    }
    let mut inc: Vec<u32> = majors.iter().map(|&q| s.reinforcement(q)).collect();
    inc.sort_unstable();
    let median = inc[inc.len() / 2];
    let min_vp = majors.iter().map(|&q| s.vp(q)).min().unwrap_or(0);
    s.vp(p) == min_vp && s.reinforcement(p) < median
}

/// Is `p` desperate: losing badly, or facing the leader's larger force on a land front?
pub fn desperate(s: &GameState, p: PlayerId) -> bool {
    if losing(s, p) {
        return true;
    }
    match s.leader() {
        Some(l) if l != p => {
            let theirs = front_units(s, l, p);
            theirs > 0 && theirs as f64 > 1.5 * front_units(s, p, l).max(1) as f64
        }
        _ => false,
    }
}

/// A power's strength for diplomacy: income plus two per VP.
pub fn strength(s: &GameState, p: PlayerId) -> f64 {
    s.reinforcement(p) as f64 + 2.0 * s.vp(p) as f64
}

/// How much `me` minds `q` gaining: the leader a lot, a stronger power about as much as its
/// own gain, a weaker one less.
fn rival_weight(s: &GameState, me: PlayerId, q: PlayerId) -> f64 {
    match s.leader() {
        Some(l) if l == q && l != me => 1.5,
        _ if strength(s, q) > strength(s, me) => 0.9,
        _ => 0.4,
    }
}

/// The value of non-aggression with `q` to `me` for `rounds` rounds, in income units: the
/// security of the common front (`q`'s units on it) against the attacks it forecloses (`me`'s
/// units on it), less a premium for helping the leader.
fn peace_value(s: &GameState, me: PlayerId, q: PlayerId, rounds: u32) -> f64 {
    let (theirs, mine) = (front_units(s, q, me) as f64, front_units(s, me, q) as f64);
    let horizon = rounds.min(6) as f64 / 5.0;
    // The weaker side of a front gains security, the stronger loses the attacks it forecloses.
    if theirs + mine == 0.0 {
        // No land front: a treaty changes little (landings aside).
        return if s.leader() == Some(q) && q != me { -3.0 } else { 0.0 };
    }
    let front = 0.5 * (theirs - mine) * horizon;
    let leader = match s.leader() {
        Some(l) if l == q && l != me => 3.0,
        _ => 0.0,
    };
    // Facing the leader elsewhere: a quiet front here frees units for that one.
    let busy = match s.leader() {
        Some(l) if l != q && l != me && s.fighting(me, l) => 2.0,
        _ => 0.0,
    };
    // One quiet flank is worth having; each further treaty of peace is worth less (fewer
    // wars to profit from, and peace everywhere stalls the game).
    let others = (0..s.num_players)
        .filter(|&o| o != q && o != me && s.treaties_between(me, o).any(|t| t.kind != TreatyKind::Trade))
        .count() as f64;
    let v = front - leader + busy - 2.0 * others;
    // Late in the game peace is worth less (the last rounds decide the game): a positive value
    // shrinks over the last `LATE_ROUNDS` rounds before the round limit.
    if v > 0.0 { v * late_factor(s) } else { v }
}

/// Rounds before the limit over which peace loses its value.
pub const LATE_ROUNDS: f64 = 10.0;

/// 1 until `LATE_ROUNDS` before the round limit, then falling to 0.2.
pub fn late_factor(s: &GameState) -> f64 {
    let left = (s.rules.max_rounds + 1).saturating_sub(s.round) as f64;
    (left / LATE_ROUNDS).clamp(0.2, 1.0)
}

/// Uses of military access through `q`'s land for `p`: `q`'s territories next to `p`'s that
/// border a power `p` could attack (capped).
fn access_uses(s: &GameState, p: PlayerId, q: PlayerId) -> f64 {
    if !s.marshals.iter().any(|m| m.owner == p && m.territory.is_some() && m.movement >= 2) {
        return 0.0;
    }
    let n = s
        .owned_by(q)
        .filter(|&t| s.map.neighbours(t).iter().any(|&m| s.owner[m as usize] == p))
        .filter(|&t| {
            s.map.neighbours(t).iter().any(|&m| {
                let o = s.owner[m as usize];
                o != p && o != q && !s.at_peace(p, o) && s.alive[o as usize]
            })
        })
        .count();
    n.min(3) as f64
}

/// The value of a treaty of `deal` with `q` to `me` for `rounds` rounds ("plan score" change,
/// in income units), before any payment.
pub fn deal_value(s: &GameState, me: PlayerId, q: PlayerId, deal: TreatyKind, rounds: u32) -> f64 {
    let peace = if s.at_peace(me, q) { 0.0 } else { peace_value(s, me, q, rounds) };
    match deal {
        TreatyKind::Peace => peace,
        TreatyKind::Trade => {
            let gain = s.rules.nations.trade_income as f64 * rounds as f64;
            peace + gain * (1.0 - rival_weight(s, me, q))
        }
        TreatyKind::Access => peace + 1.0 * access_uses(s, me, q) - 1.0 * access_uses(s, q, me),
    }
}

/// Does `me` accept `o`? When the deal (with its payment) improves its plan and it is friendly
/// enough toward the proposer, or it is desperate and the deal is not clearly bad.
pub fn accepts(s: &GameState, me: PlayerId, o: &Offer, att: Option<&AttitudeView>) -> bool {
    let v = deal_value(s, me, o.from, o.deal, o.rounds) + o.payment as f64;
    let least = if o.deal == TreatyKind::Trade { TRADE_FRIENDLINESS } else { ACCEPT_FRIENDLINESS };
    let friendly = friendliness(s, me, o.from, att) >= least;
    (v > 0.0 && friendly) || (desperate(s, me) && v > -1.0)
}

/// Is `o` reasonable for a human responder: worth something to it on its own merits by the
/// public rule (no "you are desperate, take this" clause), from a power it isn't hostile to?
/// AIs make human seats no other offers (`propose_action`).
pub fn reasonable_for_human(s: &GameState, o: &Offer, att: Option<&AttitudeView>) -> bool {
    let v = deal_value(s, o.to, o.from, o.deal, o.rounds) + o.payment as f64;
    let least = if o.deal == TreatyKind::Trade { TRADE_FRIENDLINESS } else { ACCEPT_FRIENDLINESS };
    v > 0.0 && friendliness(s, o.to, o.from, att) >= least
}

/// Might another AI take `o`, by the proposer's hopeful reckoning: the deal is worth no less
/// than `-HOPE_MARGIN` to it (a modest ask that the responder may refuse), and it isn't hostile.
fn hopeful(s: &GameState, o: &Offer, att: Option<&AttitudeView>) -> bool {
    let v = deal_value(s, o.to, o.from, o.deal, o.rounds) + o.payment as f64;
    let least = if o.deal == TreatyKind::Trade { TRADE_FRIENDLINESS } else { ACCEPT_FRIENDLINESS };
    v > -HOPE_MARGIN && friendliness(s, o.to, o.from, att) >= least
}

/// A deterministic coin for hopeful offers: varies with the turn and the pair.
fn hope_coin(s: &GameState, me: PlayerId, to: PlayerId) -> bool {
    let h = engine::rng::mix(s.turn as u64 * 131 + me as u64 * 17 + to as u64, 0x0FFE);
    h % HOPE_EVERY == 0
}

/// `Phase::Respond`: the acting seat's answer to the pending offer.
pub fn respond_action(s: &GameState, legal: &[Action], att: Option<&AttitudeView>) -> Option<Action> {
    if s.phase != Phase::Respond {
        return None;
    }
    let o = s.pending_offer()?;
    let a = Action::Respond { from: o.from, accept: accepts(s, s.actor(), o, att) };
    legal.contains(&a).then_some(a)
}

/// The offer an agent makes this turn, if any (at most one a turn, in the reinforce phase):
/// the deal of most value to it that the other side would accept (by the same rule, which is
/// public), without a payment if possible, else with a quarter of the pool as a sweetener.
/// To another AI it sometimes tries its luck instead (offer risk): on about one turn in four,
/// a deal worth `HOPE_GAIN` more to it than its best sure one that the responder might still
/// take (`hopeful`), which may be refused. To a human seat (`humans`, bit per seat) only offers
/// reasonable on their own merits (`reasonable_for_human`): never a risky or lopsided ask.
pub fn propose_action(s: &GameState, legal: &[Action], att: Option<&AttitudeView>, humans: u32) -> Option<Action> {
    if !s.diplomacy_on() || s.nations.offered != 0 || !matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade) {
        return None;
    }
    let me = s.current;
    let rounds = s.rules.nations.offer_rounds;
    let mut best: Option<(f64, Action)> = None;
    let mut hope: Option<(f64, Action)> = None;
    for a in legal {
        let Action::Offer { to, deal, rounds: r, payment } = *a else { continue };
        let least = if deal == TreatyKind::Trade { TRADE_FRIENDLINESS } else { ACCEPT_FRIENDLINESS };
        if r != rounds || friendliness(s, me, to, att) < least {
            continue;
        }
        let v = deal_value(s, me, to, deal, r) - payment as f64;
        if v < PROPOSE_MARGIN {
            continue;
        }
        let o = Offer { from: me, to, deal, rounds: r, payment, round: s.round };
        if humans & (1u32 << to) != 0 {
            // A human seat: only what is good for it too, whatever the rule would let pass.
            if !reasonable_for_human(s, &o, att) {
                continue;
            }
        } else if !accepts(s, to, &o, att) {
            if hopeful(s, &o, att) && hope.is_none_or(|b| v > b.0) {
                hope = Some((v, *a));
            }
            continue;
        }
        if best.is_none_or(|b| v > b.0) {
            best = Some((v, *a));
        }
    }
    // Try one's luck with another AI now and then, when the ask is worth clearly more.
    if let Some((hv, Action::Offer { to, .. })) = hope {
        if hv >= best.map_or(PROPOSE_MARGIN, |b| b.0 + HOPE_GAIN) && hope_coin(s, me, to) {
            return hope.map(|h| h.1);
        }
    }
    best.map(|b| b.1)
}

/// Is `p` exposed to `l` without a land front: a sea with coasts of both, and no land border
/// (so money is its way to fight `l`) and no land front with any other major, or `l` is its
/// rival by `nations.passive_unrest`?
pub fn exposed_by_sea(s: &GameState, p: PlayerId, l: PlayerId) -> bool {
    if s.passive_rule(p).is_some_and(|(r, _)| r == l) {
        return true;
    }
    if border_pairs(s, p, l) > 0 {
        return false;
    }
    // A power with a land war of its own keeps its money for it.
    let at_war = (0..s.num_players).any(|q| q != p && !s.is_minor(q) && s.alive[q as usize] && !s.at_peace(p, q) && border_pairs(s, p, q) > 0);
    if at_war {
        return false;
    }
    (0..s.map.num_seas() as engine::SeaId).any(|z| {
        let c = s.map.sea_coasts(z);
        c.iter().any(|&t| s.owner[t as usize] == p) && c.iter().any(|&t| s.owner[t as usize] == l)
    })
}

/// The heuristic agents' subsidy rule (`nations.subsidies` / `subsidies_general`): pay only
/// when it serves the payer's plan. The payer is not the leader and is exposed to it with no
/// land front of its own (`exposed_by_sea`; Britain against France); it pays a power fighting
/// the leader on land (`GameState::fighting`) that it is not hostile to, the friendliest first,
/// then the longer front, then the poorer power, about a quarter of its income.
pub fn subsidy_action(s: &GameState, legal: &[Action], att: Option<&AttitudeView>) -> Option<Action> {
    let p = s.current;
    let room = s.subsidy_room(p);
    if room == 0 {
        return None;
    }
    let l = s.leader()?;
    if l == p || !exposed_by_sea(s, p, l) {
        return None;
    }
    let best = s
        .subsidy_targets(p)
        .into_iter()
        .filter(|&q| q != l && s.fighting(q, l))
        .map(|q| (q, friendliness(s, p, q, att), border_pairs(s, q, l)))
        .filter(|&(_, f, _)| f >= 0.0)
        .max_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap()
                .then(a.2.cmp(&b.2))
                .then(s.reinforcement(b.0).cmp(&s.reinforcement(a.0)))
                .then(b.0.cmp(&a.0))
        })?;
    // A quarter of the income (half of the old half-income room), at most the room.
    let amount = (s.reinforcement(p) / 2).div_ceil(2).clamp(1, room);
    let a = Action::Subsidy { to: best.0, amount };
    (legal.contains(&a) || s.check(&a).is_ok()).then_some(a)
}

/// The cost of breaking the treaties with `q` to `me`, in greedy's target-value units: the
/// unrest (points to appease, or a revolt if it reaches the threshold), the friendliness lost
/// with every power, the trade lost, and the partner's units on the front (it hits back).
pub fn break_cost(s: &GameState, me: PlayerId, q: PlayerId) -> f64 {
    let r = &s.rules.nations;
    let trade = s.treaties_between(me, q).filter(|t| t.kind == TreatyKind::Trade).map(|t| t.until.saturating_sub(s.round) as f64).sum::<f64>()
        * r.trade_income as f64;
    // Unrest at the threshold after breaking means a revolt at the end of this turn (the pool
    // is spent: no appeasing until next turn).
    let revolt = match s.unrest_rule(me) {
        Some((u, _)) if s.unrest[me as usize] + r.break_unrest >= u.threshold => 10.0,
        _ => 0.0,
    };
    // The partner can hit back: its units on the common front.
    let counter = 0.3 * front_units(s, q, me) as f64;
    r.break_unrest as f64 + 20.0 * r.break_beta + trade + revolt + counter
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::greedy::{GreedyAgent, GreedyConfig};
    use engine::{Map, RngDice, RulesConfig};
    use std::sync::Arc;

    /// Offer risk: to other AIs, greedy sometimes asks for more than the public rule grants (and
    /// is refused); to human seats only offers good for them on their own merits.
    #[test]
    fn hopeful_offers_go_to_ais_only() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
        let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
        let n = map.scenario(Some("1805")).unwrap().seats() as u8;
        let rules = Arc::new(RulesConfig::preset("napoleonic-europe").unwrap());
        let g = GreedyAgent::new(GreedyConfig::default());
        let (mut hopeful, mut to_humans) = (0, 0);
        for seed in 0..16u64 {
            let mut s = GameState::new(map.clone(), rules.clone(), n, seed);
            let mut dice = RngDice::for_game(seed);
            while !s.is_over() && s.round < 30 {
                let legal = s.legal_actions();
                if s.phase == Phase::Reinforce && s.nations.offered == 0 {
                    if let Some(Action::Offer { to, deal, rounds, payment }) = propose_action(&s, &legal, None, 0) {
                        let o = Offer { from: s.current, to, deal, rounds, payment, round: s.round };
                        if !accepts(&s, to, &o, None) {
                            hopeful += 1;
                            assert!(hopeful_ok(&s, &o), "a hopeful offer is a modest ask");
                        }
                    }
                    if let Some(Action::Offer { to, deal, rounds, payment }) = propose_action(&s, &legal, None, u32::MAX) {
                        let o = Offer { from: s.current, to, deal, rounds, payment, round: s.round };
                        assert!(reasonable_for_human(&s, &o, None), "only reasonable offers to humans");
                        to_humans += 1;
                    }
                }
                let a = g.choose(&s, &legal);
                s.apply(a, &mut dice, &mut ()).unwrap();
            }
        }
        assert!(hopeful > 0, "no hopeful offers in 16 games ({to_humans} sure ones)");
        assert!(to_humans > 0, "no offers to humans at all");
    }

    fn hopeful_ok(s: &GameState, o: &Offer) -> bool {
        hopeful(s, o, None)
    }
}
