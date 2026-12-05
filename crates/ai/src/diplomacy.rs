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
    front - leader + busy - 2.0 * others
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

/// Does the proposer `o.from` accept the responder's counter `o` (`o.countered`)? By the same
/// rule as any offer, with the payment now a cost to it: the deal less the payment improves
/// its plan and it is friendly enough toward the responder, or it is desperate and the deal is
/// not clearly bad.
pub fn accepts_counter(s: &GameState, o: &Offer, att: Option<&AttitudeView>) -> bool {
    let v = deal_value(s, o.from, o.to, o.deal, o.rounds) - o.payment as f64;
    let least = if o.deal == TreatyKind::Trade { TRADE_FRIENDLINESS } else { ACCEPT_FRIENDLINESS };
    let friendly = friendliness(s, o.from, o.to, att) >= least;
    (v > 0.0 && friendly) || (desperate(s, o.from) && v > -1.0)
}

/// Is counter `o` reasonable for a human proposer: worth something to it on its own merits by
/// the public rule (no "desperate" clause). AIs counter human offers only so.
pub fn counter_reasonable_for_human(s: &GameState, o: &Offer) -> bool {
    deal_value(s, o.from, o.to, o.deal, o.rounds) - (o.payment as f64) > 0.0
}

/// The responder's counter to offer `o` that it refuses as it stands, if one is nearly
/// acceptable: the same deal asking for just enough payment (whole points, from the
/// proposer's pool) and/or for fewer rounds, or another deal kind, that the responder would
/// accept and the proposer would too by the public rule (`accepts_counter`); to a human
/// proposer (`humans`, bit per seat) only terms good for it on their own merits. Of those,
/// the terms best for the proposer (the smallest ask), the original deal kind first.
pub fn counter_terms(s: &GameState, o: &Offer, att: Option<&AttitudeView>, humans: u32) -> Option<Action> {
    if !s.counters_on() || o.countered {
        return None;
    }
    let me = o.to;
    let least = |d: TreatyKind| if d == TreatyKind::Trade { TRADE_FRIENDLINESS } else { ACCEPT_FRIENDLINESS };
    let mut best: Option<(f64, Action)> = None;
    let mut kinds = vec![o.deal];
    kinds.extend(TreatyKind::ALL.into_iter().filter(|&d| d != o.deal));
    for (i, &deal) in kinds.iter().enumerate() {
        if friendliness(s, me, o.from, att) < least(deal) && !desperate(s, me) {
            continue;
        }
        let mut lengths = vec![o.rounds, o.rounds.div_ceil(2), 2];
        lengths.retain(|&r| (1..=o.rounds).contains(&r));
        lengths.dedup();
        for r in lengths {
            // Just enough payment to make it worth taking (at least the offer's).
            let mine = deal_value(s, me, o.from, deal, r);
            let need = if mine + o.payment as f64 > 0.0 { o.payment } else { ((-mine).floor() as u32 + 1).max(o.payment) };
            let c = Offer { deal, rounds: r, payment: need, countered: true, ..*o };
            if s.counter_blocked(deal, r, need).is_some() {
                continue;
            }
            let theirs = deal_value(s, o.from, me, deal, r) - need as f64;
            let ok = if humans & (1u32 << o.from) != 0 { counter_reasonable_for_human(s, &c) } else { accepts_counter(s, &c, att) };
            if !ok {
                continue;
            }
            // Prefer the original deal kind (a small bonus), then the proposer's value.
            let key = theirs + if i == 0 { 0.5 } else { 0.0 };
            if best.is_none_or(|b| key > b.0) {
                best = Some((key, Action::Counter { from: o.from, deal, rounds: r, payment: need }));
            }
        }
    }
    best.map(|b| b.1)
}

/// `Phase::Respond`: the acting seat's answer to the pending offer: accept by the shared rule,
/// else counter when nearly acceptable (`counter_terms`), else reject; a proposer answers a
/// counter by `accepts_counter`. `humans`: the human seats (bit per seat).
pub fn respond_action(s: &GameState, legal: &[Action], att: Option<&AttitudeView>, humans: u32) -> Option<Action> {
    if s.phase != Phase::Respond {
        return None;
    }
    let o = s.pending_offer()?;
    if o.countered {
        let a = Action::Respond { from: o.to, accept: accepts_counter(s, o, att) };
        return legal.contains(&a).then_some(a);
    }
    let accept = accepts(s, s.actor(), o, att);
    if !accept {
        if let Some(c) = counter_terms(s, o, att, humans) {
            return Some(c);
        }
    }
    let a = Action::Respond { from: o.from, accept };
    legal.contains(&a).then_some(a)
}

/// The worth of territory `t` to a power taking it, in greedy's target-value units: 1, plus 5
/// for a victory city, plus its scaled province points per unit of income.
pub fn territory_worth(s: &GameState, t: engine::TerritoryId) -> f64 {
    let vp = if s.vp_cities().contains(&t) { 5.0 } else { 0.0 };
    let pts = s.scenario.as_ref().map_or(0.0, |sc| sc.points.get(t as usize).copied().unwrap_or(0) as f64);
    let scale = s.income_scale().unwrap_or(1) as f64;
    1.0 + vp + pts / scale
}

/// `Phase::AccessEnd`: the guest's choice. Stay regardless only when the gain clearly beats
/// the cost: the army beats the host's units there with p >= 0.85 and the territory's worth
/// times p is more than twice the cost of a breach (`break_cost`) plus the army's expected
/// losses; otherwise leave.
pub fn access_end_action(s: &GameState, legal: &[Action]) -> Option<Action> {
    if s.phase != Phase::AccessEnd {
        return None;
    }
    let id = s.pending_access_end()?;
    let leave = Action::AccessEnd { marshal: id, stay: false };
    let stay = Action::AccessEnd { marshal: id, stay: true };
    if !legal.contains(&stay) {
        return Some(leave);
    }
    let m = &s.marshals[id as usize];
    let t = m.territory?;
    let host = s.owner[t as usize];
    let mut def = s.kinds_at(t);
    engine::units::sub(&mut def, &m.kinds());
    let (p, loss) = engine::units::estimate(&m.kinds(), &def, true);
    let gain = p * territory_worth(s, t);
    let cost = break_cost(s, m.owner, host) + 0.5 * loss;
    Some(if p >= 0.85 && gain > 2.0 * cost { stay } else { leave })
}

/// The heuristic agents' answers in the phases where the acting seat isn't the current
/// player (`Phase::Respond`, `Phase::AccessEnd`).
pub fn interlude_action(s: &GameState, legal: &[Action], att: Option<&AttitudeView>, humans: u32) -> Option<Action> {
    respond_action(s, legal, att, humans).or_else(|| access_end_action(s, legal))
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
        let o = Offer { from: me, to, deal, rounds: r, payment, round: s.round, countered: false };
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

/// Should host `me` end its treaties with `q` because of `q`'s overstaying guests
/// (`nations.overstay_host_unrest`: their unrest is `me`'s)? When the unrest still to come
/// (each overstaying guest army, every round left of the access treaty), plus a revolt if it
/// would reach the threshold, is worth more than breaking (`break_cost`) and the chance that
/// a guest stays regardless (its army against our units there at p >= 0.5 doubles the cost).
pub fn overstay_break(s: &GameState, me: PlayerId, q: PlayerId) -> bool {
    let r = &s.rules.nations;
    if !r.overstay_host_unrest || !r.breakable || !s.stay_on() || s.unrest_rule(me).is_none() {
        return false;
    }
    let left = s.treaties_between(me, q).filter(|t| t.kind == TreatyKind::Access).map(|t| t.until.saturating_sub(s.round)).max().unwrap_or(0);
    let mut per_turn = 0.0;
    let mut risky = false;
    for m in s.marshals.iter().filter(|m| m.owner == q && m.territory.is_some_and(|t| s.owner[t as usize] == me)) {
        if !s.overstay(m).0 {
            continue;
        }
        per_turn += r.guest_unrest as f64;
        let t = m.territory.expect("guest");
        let mut def = s.kinds_at(t);
        engine::units::sub(&mut def, &m.kinds());
        if engine::units::estimate(&m.kinds(), &def, true).0 >= 0.5 {
            risky = true;
        }
    }
    if per_turn == 0.0 {
        return false;
    }
    let coming = per_turn * left as f64;
    let revolt = match s.unrest_rule(me) {
        Some((u, _)) if s.unrest[me as usize] as f64 + coming >= u.threshold as f64 => 10.0,
        _ => 0.0,
    };
    let cost = break_cost(s, me, q) * if risky { 2.0 } else { 1.0 };
    coming + revolt > cost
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
                        let o = Offer { from: s.current, to, deal, rounds, payment, round: s.round, countered: false };
                        if !accepts(&s, to, &o, None) {
                            hopeful += 1;
                            assert!(hopeful_ok(&s, &o), "a hopeful offer is a modest ask");
                        }
                    }
                    if let Some(Action::Offer { to, deal, rounds, payment }) = propose_action(&s, &legal, None, u32::MAX) {
                        let o = Offer { from: s.current, to, deal, rounds, payment, round: s.round, countered: false };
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
