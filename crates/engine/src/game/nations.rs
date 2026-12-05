//! Nation mechanics of phase 5b on the game state (`crate::politics`; `docs/europe.md`,
//! "Nations (phase 5b)"): loyalist uprisings and liberation, revolts against one's own
//! government picked by resistance, Spain's decay and the reform after defeat, subsidies.
//! The domestic-unrest track itself stays in `game.rs` (it is the generalised round 4 rule).

use super::GameState;
use crate::action::{Action, Event, EventSink, PlayerId};
use crate::battle::Dice;
use crate::map::TerritoryId;
use crate::marshal::MarshalId;
use crate::politics::{Offer, Politics, ReformKind, Treaty, TreatyKind, UnlockReason, MAX_OFFER_ROUNDS};
use crate::scenario::ReformDef;
use crate::units::Kinds;

/// Per-seat state of the nation mechanics (`GameState::nations`). Empty without a scenario.
#[derive(Clone, Debug, Default)]
pub struct NationState {
    pub decay_reformed: Vec<bool>,
    pub defeat_unlocked: Vec<bool>,
    pub defeat_reformed: Vec<bool>,
    /// Subsidies waiting for the recipient's next turn.
    pub subsidy_pending: Vec<u32>,
    /// Subsidies paid by the current player this turn.
    pub subsidy_paid: u32,
    /// Treaties in force (the starting ones with `nations.treaties`, and accepted offers).
    /// Expired ones are dropped at the start of each turn.
    pub treaties: Vec<Treaty>,
    /// The offer waiting for its answer (`Phase::Respond`; at most one).
    pub offers: Vec<Offer>,
    /// The phase the proposer's turn resumes in after the answer.
    pub resume: Option<super::Phase>,
    /// Seats the current player made an offer to this turn (bit per seat).
    pub offered: u32,
    /// Per seat: treaties it broke (`nations.breakable`); each lowers the others'
    /// friendliness toward it by `break_beta`.
    pub betrayals: Vec<u32>,
    /// Unrest for passivity: the current player acted against its rival this turn.
    pub opposed: bool,
    /// Per seat: its last turn was passive while its rival led (the rise comes at its next
    /// turn start).
    pub passive_due: Vec<bool>,
    /// Standing access: friendliness each host lost toward each guest for overstaying
    /// (`seats * seats`, `[host * seats + guest]`).
    pub grievance: Vec<f64>,
    /// Access ends with a choice (`nations.access_end_choice`): guest armies that lost their
    /// access and must choose to leave or stay regardless (`Phase::AccessEnd`), in order.
    pub ousted: Vec<MarshalId>,
    /// The phase the turn resumes in after the access decisions.
    pub access_resume: Option<super::Phase>,
}

impl NationState {
    pub fn new(seats: usize, scenario: bool) -> NationState {
        if !scenario {
            return NationState::default();
        }
        NationState {
            decay_reformed: vec![false; seats],
            defeat_unlocked: vec![false; seats],
            defeat_reformed: vec![false; seats],
            subsidy_pending: vec![0; seats],
            subsidy_paid: 0,
            treaties: Vec::new(),
            offers: Vec::new(),
            resume: None,
            offered: 0,
            betrayals: vec![0; seats],
            opposed: false,
            passive_due: vec![false; seats],
            grievance: vec![0.0; seats * seats],
            ousted: Vec::new(),
            access_resume: None,
        }
    }
}

impl GameState {
    /// The scenario's compiled politics block, if a scenario is played.
    pub fn politics(&self) -> Option<&Politics> {
        self.scenario.as_ref().map(|sc| &sc.politics)
    }

    /// Are `p` and `q` at peace by a treaty this round (`nations.treaties`, or an accepted
    /// offer)? Neither may then attack, march into or land on the other's territory (unless it
    /// breaks the treaty first, `nations.breakable`).
    pub fn at_peace(&self, p: PlayerId, q: PlayerId) -> bool {
        let r = self.round.max(1);
        self.nations.treaties.iter().any(|t| t.until >= r && t.between(p, q))
    }

    /// Is `p` safe from `q` until after its next turn: a treaty between them holds through the
    /// next round too (so `q` can't attack before `p` moves again without breaking it)? For
    /// agents: such a neighbour is no threat and no target.
    pub fn safe_from(&self, p: PlayerId, q: PlayerId) -> bool {
        let r = self.round.max(1);
        p != q && self.nations.treaties.iter().any(|t| t.until > r && t.between(p, q))
    }

    /// The treaties in force between `p` and `q`.
    pub fn treaties_between(&self, p: PlayerId, q: PlayerId) -> impl Iterator<Item = &Treaty> + '_ {
        let r = self.round.max(1);
        self.nations.treaties.iter().filter(move |t| t.until >= r && t.between(p, q))
    }

    /// Is a treaty of `kind` in force between `p` and `q`?
    pub fn has_treaty(&self, p: PlayerId, q: PlayerId, kind: TreatyKind) -> bool {
        self.treaties_between(p, q).any(|t| t.kind == kind)
    }

    /// May `p`'s armies march through territory owned by `q` (a military access treaty)?
    pub fn has_access(&self, p: PlayerId, q: PlayerId) -> bool {
        p != q && self.has_treaty(p, q, TreatyKind::Access)
    }

    /// Living trade partners of `p` (`nations.diplomacy`).
    pub fn trade_partners(&self, p: PlayerId) -> u32 {
        let r = self.round.max(1);
        self.nations
            .treaties
            .iter()
            .filter(|t| t.kind == TreatyKind::Trade && t.until >= r && t.involves(p) && self.alive[t.partner(p) as usize])
            .count() as u32
    }

    /// The starting treaties (`nations.treaties`), set when the game is dealt.
    pub(super) fn init_treaties(&mut self) {
        if !self.rules.nations.treaties {
            return;
        }
        let Some(pol) = self.politics() else { return };
        let ts: Vec<Treaty> = pol
            .treaties
            .iter()
            .enumerate()
            .map(|(i, &(a, b, until))| Treaty { a, b, kind: TreatyKind::Peace, until, start: Some(i as u8) })
            .collect();
        self.nations.treaties = ts;
    }

    /// The name of a treaty: a starting treaty's own ("the Third Coalition"), else its kind.
    pub fn treaty_name(&self, t: &Treaty) -> String {
        match (t.start, self.scenario.as_ref()) {
            (Some(i), Some(sc)) => sc.def.politics.as_ref().and_then(|p| p.treaties.get(i as usize)).map_or_else(|| t.kind.name().to_string(), |d| d.name.clone()),
            _ => t.kind.name().to_string(),
        }
    }

    /// The leading major power: the most VP (victory cities; 0 for all without them), then the
    /// highest income, then the most armies (ties to the lower seat).
    pub fn leader(&self) -> Option<PlayerId> {
        (0..self.num_players)
            .filter(|&q| self.alive[q as usize] && !self.is_minor(q))
            .max_by_key(|&q| (self.vp(q), self.reinforcement(q), self.army_total(q), std::cmp::Reverse(q)))
    }

    /// Is `q` fighting `r`: living major powers with a land border and no treaty between them?
    pub fn fighting(&self, q: PlayerId, r: PlayerId) -> bool {
        q != r
            && self.alive[q as usize]
            && self.alive[r as usize]
            && !self.at_peace(q, r)
            && self.owned_by(q).any(|t| self.map.neighbours(t).iter().any(|&m| self.owner[m as usize] == r))
    }

    /// Does `p` have an army with units outside its home territories?
    pub fn army_abroad(&self, p: PlayerId) -> bool {
        let Some(sc) = &self.scenario else { return false };
        self.marshals.iter().any(|m| m.owner == p && m.units > 0 && m.territory.is_some_and(|t| !sc.home[p as usize].contains(&t)))
    }

    // ------------------------------------------------------------------ passivity

    /// `p`'s rival and the rise for passivity (`nations.passive_unrest`, with an unrest track).
    pub fn passive_rule(&self, p: PlayerId) -> Option<(PlayerId, u32)> {
        if !self.rules.nations.passive_unrest || self.unrest_rule(p).is_none() {
            return None;
        }
        self.politics()?.passive.get(p as usize).copied().flatten()
    }

    /// Before an action of the current player is applied: does it act against its rival
    /// (attack, march or landing on the rival's territory, a subsidy to a power fighting the
    /// rival, a fleet entering a sea with the rival's fleets)?
    pub(super) fn note_opposition(&mut self, a: &Action) {
        let p = self.current;
        let Some((r, _)) = self.passive_rule(p) else { return };
        if self.nations.opposed {
            return;
        }
        let owned_by_r = |t: TerritoryId| (t as usize) < self.owner.len() && self.owner[t as usize] == r;
        let fleets_of_r = |z: crate::map::SeaId| self.ships.iter().any(|s| s.owner == r && s.zone == z && s.kind == crate::naval::ShipKind::Fleet);
        let hit = match *a {
            Action::Attack { to, .. } | Action::Blitz { to, .. } | Action::MarchArmy { to, .. } | Action::MarchThrough { to, .. } => owned_by_r(to),
            Action::Unload { to, .. } | Action::UnloadGroup { to, .. } => owned_by_r(to),
            Action::Subsidy { to, .. } => self.fighting(to, r),
            Action::MoveShip { to, .. } | Action::MoveGroup { to, .. } => fleets_of_r(to),
            _ => false,
        };
        if hit {
            self.nations.opposed = true;
        }
    }

    /// End of `p`'s turn: was it passive while its rival led? (The rise comes next turn.)
    pub(super) fn passive_check(&mut self, p: PlayerId) {
        let Some((r, _)) = self.passive_rule(p) else { return };
        let due = self.leader() == Some(r) && !self.nations.opposed && !self.army_abroad(p);
        self.nations.passive_due[p as usize] = due;
    }

    /// The passivity part of `p`'s unrest rise now (0 unless due).
    pub fn passive_rise(&self, p: PlayerId) -> u32 {
        match self.passive_rule(p) {
            Some((_, rise)) if self.nations.passive_due.get(p as usize).copied().unwrap_or(false) => rise,
            _ => 0,
        }
    }

    // ------------------------------------------------------------------ breaking treaties

    /// The powers `p` may break treaties with now (`nations.breakable`).
    pub fn breakable_partners(&self, p: PlayerId) -> Vec<PlayerId> {
        if !self.rules.nations.breakable || self.unrest_rule(p).is_none() {
            return Vec::new();
        }
        let r = self.round.max(1);
        let mut v: Vec<PlayerId> =
            self.nations.treaties.iter().filter(|t| t.until >= r && t.involves(p)).map(|t| t.partner(p)).filter(|&q| self.alive[q as usize]).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// The friendliness every other power loses toward `q` for its broken treaties.
    pub fn betrayal_penalty(&self, q: PlayerId) -> f64 {
        self.nations.betrayals.get(q as usize).copied().unwrap_or(0) as f64 * self.rules.nations.break_beta
    }

    pub(super) fn break_treaty<S: EventSink>(&mut self, with: PlayerId, sink: &mut S) {
        self.break_between(self.current, with, sink);
        self.enter_access_end();
    }

    /// `p` breaks every treaty with `with` (a `break_treaty`, or a guest staying regardless):
    /// unrest and a betrayal for `p`, then guests without access leave (`p`'s at once; with
    /// `access_end_choice`, `with`'s choose).
    pub(super) fn break_between<S: EventSink>(&mut self, p: PlayerId, with: PlayerId, sink: &mut S) {
        let r = self.round.max(1);
        let mut kinds = Vec::new();
        self.nations.treaties.retain(|t| {
            let hit = t.until >= r && t.between(p, with);
            if hit {
                kinds.push(t.kind);
            }
            !hit
        });
        let unrest = if self.unrest_rule(p).is_some() { self.rules.nations.break_unrest } else { 0 };
        self.unrest[p as usize] += unrest;
        self.nations.betrayals[p as usize] += 1;
        let level = self.unrest[p as usize];
        sink.emit(|| Event::TreatyBroken { player: p, with, kinds, unrest, level });
        // Standing access: guests of either side in the other's land leave (the breaker's at
        // once; the other side's choose with `access_end_choice`).
        self.expel_guests_breaking(Some(p), sink);
    }

    // ------------------------------------------------------------------ offers

    pub fn diplomacy_on(&self) -> bool {
        self.rules.nations.diplomacy && self.scenario.is_some()
    }

    /// The offer waiting for its answer (`Phase::Respond`), if any.
    pub fn pending_offer(&self) -> Option<&Offer> {
        self.nations.offers.first()
    }

    /// Why `p` may not offer `deal` to `to` now (phase aside), if it may not.
    pub fn offer_blocked(&self, p: PlayerId, to: PlayerId, deal: TreatyKind, rounds: u32, payment: u32) -> Option<&'static str> {
        if !self.diplomacy_on() {
            Some("offers are off (nations.diplomacy)")
        } else if self.is_minor(p) || (to as usize) >= self.alive.len() || to == p || !self.alive[to as usize] || self.is_minor(to) {
            Some("offers are between living major powers")
        } else if self.nations.offered & (1u32 << to) != 0 {
            Some("one offer to each power a turn")
        } else if self.has_treaty(p, to, deal) {
            Some("that treaty is already in force")
        } else if deal == TreatyKind::Trade && self.rules.nations.trade_income == 0 {
            Some("no trade treaties (nations.trade_income 0)")
        } else if deal == TreatyKind::Trade
            && self.rules.nations.trade_max > 0
            && (self.trade_partners(p) >= self.rules.nations.trade_max || self.trade_partners(to) >= self.rules.nations.trade_max)
        {
            Some("a power at its limit of trade treaties (nations.trade_max)")
        } else if rounds == 0 || rounds > MAX_OFFER_ROUNDS {
            Some("bad treaty length")
        } else if payment > self.pool {
            Some("not enough in the pool for that payment")
        } else {
            None
        }
    }

    /// The canonical offers (`legal_actions`): each deal to each power, for `offer_rounds`,
    /// without payment, and with a payment of a quarter of the pool (rounded up) when the pool
    /// has points.
    pub(super) fn push_offers(&self, out: &mut Vec<Action>) {
        if !self.diplomacy_on() || self.is_minor(self.current) {
            return;
        }
        let p = self.current;
        let rounds = self.rules.nations.offer_rounds.clamp(1, MAX_OFFER_ROUNDS);
        let sweet = self.pool.div_ceil(4);
        for to in 0..self.num_players {
            for deal in TreatyKind::ALL {
                if self.offer_blocked(p, to, deal, rounds, 0).is_some() {
                    continue;
                }
                out.push(Action::Offer { to, deal, rounds, payment: 0 });
                if sweet > 0 {
                    out.push(Action::Offer { to, deal, rounds, payment: sweet });
                }
            }
        }
    }

    /// An offer puts the game in `Phase::Respond`: the responder (`GameState::actor`) answers
    /// at once, then the proposer's turn goes on in the phase it was in.
    pub(super) fn make_offer<S: EventSink>(&mut self, to: PlayerId, deal: TreatyKind, rounds: u32, payment: u32, sink: &mut S) {
        let p = self.current;
        self.nations.offered |= 1u32 << to;
        self.nations.offers.push(Offer { from: p, to, deal, rounds, payment, round: self.round, countered: false });
        self.nations.resume = Some(self.phase);
        self.phase = super::Phase::Respond;
        sink.emit(|| Event::OfferMade { player: p, to, deal, rounds, payment });
    }

    /// The responder answers the pending offer. Accepted: the treaty holds for its rounds and
    /// the payment leaves the proposer's pool for the responder (received at its next turn).
    pub(super) fn answer_offer<S: EventSink>(&mut self, accept: bool, sink: &mut S) {
        let Some(o) = self.nations.offers.pop() else { return };
        let (until, payment) = if accept {
            let until = self.round.max(1) + o.rounds;
            self.nations.treaties.push(Treaty { a: o.from, b: o.to, kind: o.deal, until, start: None });
            self.pool -= o.payment;
            self.nations.subsidy_pending[o.to as usize] += o.payment;
            (until, o.payment)
        } else {
            (0, 0)
        };
        self.phase = self.nations.resume.take().unwrap_or(super::Phase::Attack);
        if self.pool == 0 && matches!(self.phase, super::Phase::Reinforce | super::Phase::PlaceAfterTrade) {
            self.phase = super::Phase::Attack;
        }
        let (player, from) = if o.countered { (o.from, o.to) } else { (o.to, o.from) };
        let counter = o.countered;
        sink.emit(|| Event::OfferAnswered { player, from, deal: o.deal, accepted: accept, until, payment, counter });
    }

    // ------------------------------------------------------------------ counter offers

    /// Counter offers are on (`nations.counter_offers`, with offers).
    pub fn counters_on(&self) -> bool {
        self.rules.nations.counter_offers && self.diplomacy_on()
    }

    /// Why the responder may not counter the pending offer with these terms, if it may not:
    /// one counter per offer, other terms than the offer's, a treaty not yet in force, a
    /// payment the proposer's pool covers.
    pub fn counter_blocked(&self, deal: TreatyKind, rounds: u32, payment: u32) -> Option<&'static str> {
        let Some(o) = self.pending_offer() else { return Some("no offer is waiting") };
        if !self.counters_on() {
            Some("counter offers are off (nations.counter_offers)")
        } else if o.countered {
            Some("one counter per offer")
        } else if (deal, rounds, payment) == (o.deal, o.rounds, o.payment) {
            Some("a counter changes the terms")
        } else if self.has_treaty(o.from, o.to, deal) {
            Some("that treaty is already in force")
        } else if deal == TreatyKind::Trade && self.rules.nations.trade_income == 0 {
            Some("no trade treaties (nations.trade_income 0)")
        } else if deal == TreatyKind::Trade
            && self.rules.nations.trade_max > 0
            && (self.trade_partners(o.from) >= self.rules.nations.trade_max || self.trade_partners(o.to) >= self.rules.nations.trade_max)
        {
            Some("a power at its limit of trade treaties (nations.trade_max)")
        } else if rounds == 0 || rounds > MAX_OFFER_ROUNDS {
            Some("bad treaty length")
        } else if payment > self.pool {
            Some("the proposer's pool can't cover that payment")
        } else {
            None
        }
    }

    /// The canonical counters (`legal_actions`): the same deal asking for a payment (a quarter
    /// or half of the proposer's pool, rounded up) and/or for half the rounds, and the other
    /// deal kinds on the offer's terms.
    pub(super) fn push_counters(&self, out: &mut Vec<Action>) {
        let Some(o) = self.pending_offer().copied() else { return };
        if !self.counters_on() || o.countered {
            return;
        }
        let mut terms = Vec::new();
        let short = (o.rounds / 2).max(1);
        for pay in [o.payment, self.pool.div_ceil(4).max(o.payment), self.pool.div_ceil(2).max(o.payment)] {
            for r in [o.rounds, short] {
                terms.push((o.deal, r, pay));
            }
        }
        for deal in TreatyKind::ALL {
            terms.push((deal, o.rounds, o.payment));
        }
        let mut seen = Vec::new();
        for (deal, rounds, payment) in terms {
            if seen.contains(&(deal, rounds, payment)) || self.counter_blocked(deal, rounds, payment).is_some() {
                continue;
            }
            seen.push((deal, rounds, payment));
            out.push(Action::Counter { from: o.from, deal, rounds, payment });
        }
    }

    /// The responder counters the pending offer: its terms replace the offer's, and the
    /// proposer answers them.
    pub(super) fn counter_offer<S: EventSink>(&mut self, deal: TreatyKind, rounds: u32, payment: u32, sink: &mut S) {
        let Some(o) = self.nations.offers.first_mut() else { return };
        o.deal = deal;
        o.rounds = rounds;
        o.payment = payment;
        o.countered = true;
        let (player, to) = (o.to, o.from);
        sink.emit(|| Event::OfferCountered { player, to, deal, rounds, payment });
    }

    // ------------------------------------------------------------------ military access

    /// Marches through access territory for the current player's armies: two marches, through
    /// `via` (held by a power granting access) to a neighbour `to` of `via` other than the
    /// start (own: a move; enemy and not at peace: an attack).
    pub(super) fn push_marches_through(&self, out: &mut Vec<Action>) {
        if !self.diplomacy_on() {
            return;
        }
        let p = self.current;
        if !self.nations.treaties.iter().any(|t| t.kind == TreatyKind::Access && t.involves(p)) {
            return;
        }
        for m in self.marshals.iter().filter(|m| m.owner == p && m.moves_left >= 2 && m.units > 0) {
            let Some(from) = m.territory else { continue };
            for &via in self.map.neighbours(from) {
                if !self.has_access(p, self.owner[via as usize]) {
                    continue;
                }
                for &to in self.map.neighbours(via) {
                    if self.check_march_through(m.id, via, to).is_ok() {
                        out.push(Action::MarchThrough { marshal: m.id, via, to });
                    }
                }
            }
        }
    }

    pub(super) fn check_march_through(&self, marshal: MarshalId, via: TerritoryId, to: TerritoryId) -> Result<(), &'static str> {
        let p = self.current;
        let n = self.owner.len();
        let Some(m) = self.marshals.get(marshal as usize).filter(|m| m.owner == p) else { return Err("not your marshal") };
        let Some(from) = m.territory else { return Err("marshal is away") };
        if !self.diplomacy_on() || !self.marshals_on() {
            Err("marches through need offers (nations.diplomacy) and marshals")
        } else if m.moves_left < 2 {
            Err("a march through takes two marches")
        } else if (via as usize) >= n || (to as usize) >= n || !self.map.adjacent(from, via) || !self.map.adjacent(via, to) || to == from {
            Err("march from the army's territory through a neighbour to one of its neighbours")
        } else if !self.has_access(p, self.owner[via as usize]) {
            Err("no military access through that territory")
        } else if self.can_stay(p, to) {
            if self.march_attackers(marshal) == 0 {
                Err("no units to march with")
            } else {
                Ok(())
            }
        } else if self.owner[to as usize] != p && (self.march_attackers(marshal) == 0 || self.attack_blocked(p, to)) {
            Err("the march can't attack there (no units to spare, or at peace with its owner)")
        } else if self.owner[to as usize] != p && self.has_access(p, self.owner[to as usize]) {
            Err("can't end a march through in access territory")
        } else {
            Ok(())
        }
    }

    // ------------------------------------------------------------------ standing access

    /// Standing access is on (`nations.access_stay`, with offers, marshals and unit types).
    pub fn stay_on(&self) -> bool {
        self.rules.nations.access_stay && self.diplomacy_on() && self.units_on()
    }

    /// May `p`'s armies end a march on `t` as guests (land of a power granting `p` access)?
    pub fn can_stay(&self, p: PlayerId, t: TerritoryId) -> bool {
        self.stay_on() && self.owner[t as usize] != p && self.has_access(p, self.owner[t as usize])
    }

    /// Is army `m` a guest: standing on territory another power holds?
    pub fn is_guest(&self, m: &crate::marshal::Marshal) -> bool {
        m.territory.is_some_and(|t| self.owner[t as usize] != m.owner)
    }

    /// Guest armies on `t`.
    pub fn guests_at(&self, t: TerritoryId) -> impl Iterator<Item = &crate::marshal::Marshal> + '_ {
        let o = self.owner[t as usize];
        self.marshals.iter().filter(move |m| m.territory == Some(t) && m.owner != o)
    }

    /// Units of guest armies on `t` (part of `armies[t]`).
    pub fn guest_units_at(&self, t: TerritoryId) -> u32 {
        if !self.rules.nations.access_stay {
            return 0;
        }
        self.guests_at(t).map(|m| m.units).sum()
    }

    /// Units on `t` of its holder (garrison and its own armies; `armies[t]` less the guests).
    pub fn own_units_at(&self, t: TerritoryId) -> u32 {
        self.armies[t as usize] - self.guest_units_at(t)
    }

    /// May `p` not attack (or march or land on) `t`: at peace with its holder, or with the
    /// nation of a guest army standing there (the treaty protects that army)?
    pub fn attack_blocked(&self, p: PlayerId, t: TerritoryId) -> bool {
        let o = self.owner[t as usize];
        o != p && (self.at_peace(p, o) || (self.rules.nations.access_stay && self.guests_at(t).any(|m| m.owner != p && self.at_peace(p, m.owner))))
    }

    /// Is `t` under threat for a guest of `guest` there: a living major power other than the
    /// host and the guest, at war with either (no treaty), holds a neighbour of `t`? Then the
    /// guest may stay without unrest or ill will.
    pub fn guest_threatened(&self, t: TerritoryId, guest: PlayerId) -> bool {
        let host = self.owner[t as usize];
        self.map.neighbours(t).iter().any(|&u| {
            let q = self.owner[u as usize];
            q != host && q != guest && self.alive[q as usize] && !self.is_minor(q) && (!self.at_peace(q, host) || !self.at_peace(q, guest))
        })
    }

    /// Friendliness `host` lost toward `guest` for overstaying (standing access).
    pub fn grievance(&self, host: PlayerId, guest: PlayerId) -> f64 {
        let n = self.num_players as usize;
        self.nations.grievance.get(host as usize * n + guest as usize).copied().unwrap_or(0.0)
    }

    /// Would guest army `m` overstay where it stands now: (at or over the forage limit,
    /// over it), both false when the territory is threatened (`guest_threatened`).
    pub fn overstay(&self, m: &crate::marshal::Marshal) -> (bool, bool) {
        let Some(t) = m.territory else { return (false, false) };
        if !self.is_guest(m) || self.guest_threatened(t, m.owner) {
            return (false, false);
        }
        let (a, limit) = (self.armies[t as usize], self.forage_limit(t));
        (a >= limit, a > limit)
    }

    /// Send every guest army that no longer has access to the nearest territory of its own
    /// (start of every turn, and right after a treaty is broken).
    pub(super) fn expel_guests<S: EventSink>(&mut self, sink: &mut S) {
        self.expel_guests_breaking(None, sink);
    }

    /// `expel_guests` after `breaker` broke a treaty (`None`: access expired). With
    /// `access_end_choice`, guests other than the breaker's are queued to choose (`AccessLost`)
    /// instead (`enter_access_end` starts the decisions); a breaker's guest already queued
    /// keeps its choice.
    pub(super) fn expel_guests_breaking<S: EventSink>(&mut self, breaker: Option<PlayerId>, sink: &mut S) {
        if !self.rules.nations.access_stay {
            return;
        }
        let ids: Vec<MarshalId> = self.marshals.iter().filter(|m| self.lost_access(m)).map(|m| m.id).collect();
        let choice = self.rules.nations.access_end_choice && self.stay_on();
        for id in ids {
            if self.nations.ousted.contains(&id) {
                continue;
            }
            let p = self.marshals[id as usize].owner;
            if choice && breaker != Some(p) && self.alive[p as usize] {
                let t = self.marshals[id as usize].territory.expect("guest");
                let host = self.owner[t as usize];
                self.nations.ousted.push(id);
                sink.emit(|| Event::AccessLost { player: p, host, marshal: id, territory: t });
            } else {
                self.expel(id, sink);
            }
        }
    }

    /// Does army `m` stand in another power's land without access (a guest whose access ended)?
    fn lost_access(&self, m: &crate::marshal::Marshal) -> bool {
        m.territory.is_some_and(|t| self.owner[t as usize] != m.owner && !self.has_access(m.owner, self.owner[t as usize]))
    }

    // ------------------------------------------------------------------ access ends: leave or stay

    /// The guest army whose access decision is due (`Phase::AccessEnd`), if any.
    pub fn pending_access_end(&self) -> Option<MarshalId> {
        self.nations.ousted.iter().copied().find(|&id| {
            let m = &self.marshals[id as usize];
            self.alive[m.owner as usize] && self.lost_access(m)
        })
    }

    /// May guest army `id` stay regardless: it has units, and the territory isn't its host's
    /// last.
    pub fn may_stay_regardless(&self, id: MarshalId) -> bool {
        let m = &self.marshals[id as usize];
        let Some(t) = m.territory else { return false };
        let host = self.owner[t as usize];
        m.units > 0 && self.territory_count[host as usize] > 1 && self.rules.nations.access_end_choice
    }

    /// Start the access decisions if any are due (keeping the phase to resume in).
    pub(super) fn enter_access_end(&mut self) {
        if self.phase == super::Phase::GameOver {
            return;
        }
        if self.pending_access_end().is_none() {
            self.nations.ousted.clear();
            return;
        }
        if self.phase != super::Phase::AccessEnd {
            self.nations.access_resume = Some(self.phase);
            self.phase = super::Phase::AccessEnd;
        }
    }

    /// `AccessEnd`: guest army `id` leaves (as an expulsion) or stays regardless; the turn
    /// resumes once no decision is left.
    pub(super) fn access_choice<D: Dice + ?Sized, S: EventSink>(&mut self, id: MarshalId, stay: bool, dice: &mut D, sink: &mut S) {
        if stay {
            // Still queued while it breaks the treaties, so the breach doesn't expel it.
            self.stay_regardless(id, dice, sink);
            self.nations.ousted.retain(|&x| x != id);
        } else {
            self.nations.ousted.retain(|&x| x != id);
            self.expel(id, sink);
        }
        if self.phase == super::Phase::GameOver {
            return;
        }
        if self.pending_access_end().is_none() {
            self.nations.ousted.clear();
            self.phase = self.nations.access_resume.take().unwrap_or(super::Phase::Attack);
            if self.pool == 0 && matches!(self.phase, super::Phase::Reinforce | super::Phase::PlaceAfterTrade) {
                self.phase = super::Phase::Attack;
            }
        }
    }

    /// Guest army `id` stays regardless: it breaks every treaty with its host (the cost of a
    /// breach) and fights the host's units on its territory to the end (a typed battle with
    /// the opening salvo, no walls, no retreat, no joins). Winning, it takes the territory.
    fn stay_regardless<D: Dice + ?Sized, S: EventSink>(&mut self, id: MarshalId, dice: &mut D, sink: &mut S) {
        let m = &self.marshals[id as usize];
        let (g, Some(t)) = (m.owner, m.territory) else { return };
        let host = self.owner[t as usize];
        self.break_between(g, host, sink);
        // The army steps out of the territory's totals while it fights.
        let mut army = self.marshals[id as usize].kinds();
        self.marshals[id as usize].set_kinds(&[0; 3]);
        self.remove_kinds(t, &army);
        let (mut lost_a, mut lost_d) = ([0u32; 3], [0u32; 3]);
        let mut first = true;
        while crate::units::total(&army) > 0 && self.armies[t as usize] > 0 {
            let steps: &[bool] = if first { &[true, true, false] } else { &[true, false] };
            first = false;
            for &ranged in steps {
                let d = self.kinds_at(t);
                let (ta, td) = (crate::units::total(&army), crate::units::total(&d));
                if ta == 0 || td == 0 {
                    break;
                }
                let (ha, hd) = if ranged {
                    (crate::units::ranged_hits(&army, true, dice), crate::units::ranged_hits(&d, false, dice))
                } else {
                    {
                        let c = self.combat();
                        (crate::units::melee_hits(&army, true, &c, dice).min(td), crate::units::melee_hits(&d, false, &c, dice).min(ta))
                    }
                };
                let ha = crate::units::cap_mutual(ha, hd, ta, td);
                let la = crate::units::pick_casualties(&army, hd.min(ta));
                crate::units::sub(&mut army, &la);
                crate::units::add(&mut lost_a, &la);
                let ld = crate::units::pick_casualties(&d, ha.min(td));
                crate::units::add(&mut lost_d, &ld);
                self.take_home_losses(t, &ld);
            }
        }
        let won = crate::units::total(&army) > 0;
        sink.emit(|| Event::StayedRegardless { player: g, host, marshal: id, territory: t, attacker_losses: lost_a, defender_losses: lost_d, won });
        if !won {
            self.lose_in_battle(id, dice, sink);
            return;
        }
        // The host's marshals (and any other guests) there lost their armies.
        let caught: Vec<MarshalId> = self.marshals.iter().filter(|x| x.territory == Some(t) && x.id != id).map(|x| x.id).collect();
        for x in caught {
            self.lose_in_battle(x, dice, sink);
        }
        self.owner[t as usize] = g;
        self.territory_count[g as usize] += 1;
        self.territory_count[host as usize] -= 1;
        self.add_kinds(t, &army);
        let m = &mut self.marshals[id as usize];
        m.set_kinds(&army);
        m.moves_left = 0;
        self.award_win(id, sink);
        if self.territory_count[host as usize] == 0 && self.eliminate(host, g, sink) {
            self.finish(crate::game::EndReason::Conquest, sink);
        }
    }

    /// Guest army `id` leaves its territory for the nearest own territory (breadth first over
    /// land, lowest id on ties), or is disbanded if its nation holds no land it can reach.
    pub(super) fn expel<S: EventSink>(&mut self, id: MarshalId, sink: &mut S) {
        let m = &self.marshals[id as usize];
        let (p, Some(from)) = (m.owner, m.territory) else { return };
        let k = m.kinds();
        let count = m.units;
        let n = self.map.num_territories();
        let mut seen = vec![false; n];
        seen[from as usize] = true;
        let mut frontier = vec![from];
        let mut to = None;
        while !frontier.is_empty() && to.is_none() {
            let mut next = Vec::new();
            for &t in &frontier {
                for &u in self.map.neighbours(t) {
                    if !seen[u as usize] {
                        seen[u as usize] = true;
                        next.push(u);
                    }
                }
            }
            next.sort_unstable();
            to = next.iter().copied().find(|&u| self.owner[u as usize] == p);
            frontier = next;
        }
        let units = self.units_on().then_some(k);
        match to {
            Some(t) => {
                self.move_kinds(from, t, &k);
                self.marshals[id as usize].territory = Some(t);
                sink.emit(|| Event::ArmyExpelled { player: p, marshal: id, from, to: Some(t), count, units });
            }
            None => {
                self.remove_kinds(from, &k);
                sink.emit(|| Event::ArmyExpelled { player: p, marshal: id, from, to: None, count, units });
                if self.alive[p as usize] {
                    self.lose_marshal(id, sink);
                } else {
                    let m = &mut self.marshals[id as usize];
                    m.territory = None;
                    m.set_kinds(&[0; 3]);
                }
            }
        }
    }

    /// End of `p`'s turn: each guest army of `p` that overstays (`overstay`) raises `p`'s unrest
    /// by `guest_unrest` (with an unrest track), and over the limit costs `guest_beta` of the
    /// host's friendliness toward `p`.
    pub(super) fn guest_overstay<S: EventSink>(&mut self, p: PlayerId, sink: &mut S) {
        if !self.stay_on() {
            return;
        }
        let n = self.num_players as usize;
        let ids: Vec<MarshalId> = self.marshals.iter().filter(|m| m.owner == p && self.is_guest(m)).map(|m| m.id).collect();
        for id in ids {
            let (at, over) = self.overstay(&self.marshals[id as usize]);
            if !at {
                continue;
            }
            let t = self.marshals[id as usize].territory.expect("guest");
            let host = self.owner[t as usize];
            // Whose people resent it: the host's (`overstay_host_unrest`), else the guest's.
            let host_unrest = self.rules.nations.overstay_host_unrest;
            let who = if host_unrest { host } else { p };
            let unrest = if self.unrest_rule(who).is_some() { self.rules.nations.guest_unrest } else { 0 };
            self.unrest[who as usize] += unrest;
            let beta = if over { self.rules.nations.guest_beta } else { 0.0 };
            self.nations.grievance[host as usize * n + p as usize] += beta;
            let level = self.unrest[who as usize];
            sink.emit(|| Event::Overstay { player: p, host, marshal: id, territory: t, unrest, level, beta, host_unrest });
        }
    }

    /// Generic uprisings are on (`nations.uprisings`, with a scenario).
    pub fn uprisings_on(&self) -> bool {
        self.rules.nations.uprisings && self.scenario.is_some()
    }

    // ------------------------------------------------------------------ income

    /// The nation mechanics' own income term, applied by `reinforcement` to a major power's
    /// income: Spain's decay penalty until reformed (at least 1 left), plus the income of a
    /// reform after defeat.
    pub(super) fn nation_income(&self, p: PlayerId, income: u32) -> u32 {
        let Some(pol) = self.politics() else { return income };
        let r = &self.rules.nations;
        let mut income = income;
        if r.decay && !self.nations.decay_reformed[p as usize] {
            if let Some(d) = pol.decay[p as usize] {
                income = income.saturating_sub(d.penalty).max(1);
            }
        }
        if r.defeat_reform && self.nations.defeat_reformed[p as usize] {
            if let Some(d) = &pol.defeat[p as usize] {
                income += d.income;
            }
        }
        if r.diplomacy {
            income += r.trade_income * self.trade_partners(p);
        }
        income
    }

    // ------------------------------------------------------------------ reforms

    /// The reform `p` can make now and its (penalty, cost) before the cost factor: the
    /// scenario's own reform first, then an edge-nation decay (`nations.decay`), then the
    /// reform after defeat once unlocked (`nations.defeat_reform`; its `penalty` is the
    /// income it gains).
    pub fn reform_kind_open(&self, p: PlayerId) -> Option<(ReformKind, ReformDef)> {
        let sc = self.scenario.as_ref()?;
        let i = p as usize;
        if let Some(r) = sc.reform[i] {
            if !self.reformed[i] {
                return Some((ReformKind::Standard, r));
            }
        }
        let rules = &self.rules.nations;
        if rules.decay && !self.nations.decay_reformed[i] {
            if let Some(r) = sc.politics.decay[i] {
                return Some((ReformKind::Decay, r));
            }
        }
        if rules.defeat_reform && self.nations.defeat_unlocked[i] && !self.nations.defeat_reformed[i] {
            if let Some(d) = &sc.politics.defeat[i] {
                return Some((ReformKind::Defeat, ReformDef { penalty: d.income, cost: d.cost }));
            }
        }
        None
    }

    /// Militia the open reform raises at once (a reform after defeat), else 0.
    pub fn reform_militia(&self, p: PlayerId) -> u32 {
        match self.reform_kind_open(p) {
            Some((ReformKind::Defeat, _)) => self.politics().and_then(|pol| pol.defeat[p as usize].as_ref()).map_or(0, |d| d.militia),
            _ => 0,
        }
    }

    /// A reform of `kind` took: its penalty is gone (or its bonus starts); returns the militia
    /// to add to the pool.
    pub(super) fn reform_done(&mut self, p: PlayerId, kind: ReformKind) -> u32 {
        let i = p as usize;
        match kind {
            ReformKind::Standard => {
                self.reformed[i] = true;
                0
            }
            ReformKind::Decay => {
                self.nations.decay_reformed[i] = true;
                0
            }
            ReformKind::Defeat => {
                self.nations.defeat_reformed[i] = true;
                self.politics().and_then(|pol| pol.defeat[i].as_ref()).map_or(0, |d| d.militia)
            }
        }
    }

    /// Why `p`'s reform after defeat would unlock now, if it would (capital lost, or its armies
    /// at most `army_drop` of its start).
    pub fn defeat_reason(&self, p: PlayerId) -> Option<UnlockReason> {
        let pol = self.politics()?;
        let d = pol.defeat[p as usize].as_ref()?;
        if self.owner[d.capital as usize] != p {
            return Some(UnlockReason::Capital);
        }
        let start = pol.start_armies[p as usize] as f64;
        (self.army_total(p) as f64 <= d.army_drop * start).then_some(UnlockReason::Defeat)
    }

    // ------------------------------------------------------------------ subsidies

    /// Points `p` may still pay in subsidies this turn: `nations.subsidy_share` of its income
    /// (rounded down), less what it paid, at most its pool. 0 unless `p` is a subsidiser.
    pub fn subsidy_room(&self, p: PlayerId) -> u32 {
        if self.rules.nations.subsidies_general && self.scenario.is_some() {
            return if self.is_minor(p) { 0 } else { self.pool };
        }
        if !self.rules.nations.subsidies || !self.politics().is_some_and(|pol| pol.subsidiser[p as usize]) {
            return 0;
        }
        let cap = (self.rules.nations.subsidy_share.clamp(0.0, 1.0) * self.reinforcement(p) as f64).floor() as u32;
        cap.saturating_sub(self.nations.subsidy_paid).min(self.pool)
    }

    /// Who `p` may subsidise: the other living major powers.
    pub fn subsidy_targets(&self, p: PlayerId) -> Vec<PlayerId> {
        (0..self.num_players).filter(|&q| q != p && self.alive[q as usize] && !self.is_minor(q)).collect()
    }

    pub(super) fn push_subsidies(&self, out: &mut Vec<Action>) {
        let p = self.current;
        let room = self.subsidy_room(p);
        if room == 0 {
            return;
        }
        let general = self.rules.nations.subsidies_general;
        for to in self.subsidy_targets(p) {
            if general {
                // A quarter and a half of the pool (any amount is legal).
                out.push(Action::Subsidy { to, amount: room.div_ceil(4) });
                if room > 2 {
                    out.push(Action::Subsidy { to, amount: room.div_ceil(2) });
                }
                continue;
            }
            out.push(Action::Subsidy { to, amount: room });
            if room > 1 {
                out.push(Action::Subsidy { to, amount: room.div_ceil(2) });
            }
        }
    }

    pub(super) fn check_subsidy(&self, to: PlayerId, amount: u32) -> Result<(), &'static str> {
        let p = self.current;
        if self.subsidy_room(p) == 0 {
            Err("no subsidies to pay (not a subsidiser, rule off, this turn's share paid, or an empty pool)")
        } else if !self.subsidy_targets(p).contains(&to) {
            Err("subsidies go to another living major power")
        } else if amount == 0 || amount > self.subsidy_room(p) {
            Err("bad subsidy amount")
        } else {
            Ok(())
        }
    }

    pub(super) fn pay_subsidy<S: EventSink>(&mut self, to: PlayerId, amount: u32, sink: &mut S) {
        let p = self.current;
        self.pool -= amount;
        self.nations.subsidy_paid += amount;
        self.nations.subsidy_pending[to as usize] += amount;
        sink.emit(|| Event::Subsidy { player: p, to, amount });
    }

    /// Start of `p`'s turn (after `turn_started`): subsidies received join the pool, and a
    /// reform after defeat may unlock.
    pub(super) fn nations_turn_start<S: EventSink>(&mut self, p: PlayerId, sink: &mut S) {
        if self.nations.subsidy_pending.is_empty() {
            return;
        }
        self.nations.subsidy_paid = 0;
        let amount = std::mem::take(&mut self.nations.subsidy_pending[p as usize]);
        if amount > 0 {
            self.pool += amount;
            sink.emit(|| Event::SubsidyReceived { player: p, amount });
        }
        if self.rules.nations.defeat_reform && !self.nations.defeat_unlocked[p as usize] {
            if let Some(reason) = self.defeat_reason(p) {
                self.nations.defeat_unlocked[p as usize] = true;
                sink.emit(|| Event::ReformUnlocked { player: p, reason });
            }
        }
    }

    // ------------------------------------------------------------------ uprisings

    /// The nation territory `t`'s rebels of seat `rebels` side with: the territory's own
    /// sympathy if they are its rebels, else the rebel seat's.
    pub fn sympathy_of(&self, t: TerritoryId, rebels: PlayerId) -> Option<PlayerId> {
        let pol = self.politics()?;
        match &pol.resistance[t as usize] {
            Some(r) if r.rebels == rebels => Some(r.sympathy),
            _ => pol.rebel_sympathy[rebels as usize],
        }
    }

    /// Would `p` walking into `t` liberate it (uprisings on, `t` held by rebels who side with
    /// `p`)? Then the rebels don't fight: `t` passes to `p` and some partisans join it.
    pub fn liberates(&self, p: PlayerId, t: TerritoryId) -> bool {
        if !self.uprisings_on() {
            return false;
        }
        let o = self.owner[t as usize];
        o != p && self.scenario.as_ref().is_some_and(|sc| sc.rebels[o as usize]) && self.sympathy_of(t, o) == Some(p)
    }

    /// Rebels holding home territory spare it when `t` is held by the nation they side with
    /// (the `minor` agent doesn't attack it). Only with uprisings on.
    pub fn rebels_spare(&self, rebels: PlayerId, t: TerritoryId) -> bool {
        self.uprisings_on() && self.sympathy_of(t, rebels) == Some(self.owner[t as usize])
    }

    /// The territory an action would liberate (`liberates`), if any.
    pub fn liberation_target(&self, a: &Action) -> Option<TerritoryId> {
        let to = match *a {
            Action::Attack { to, .. } | Action::Blitz { to, .. } | Action::MarchArmy { to, .. } | Action::MarchThrough { to, .. } | Action::Unload { to, .. } => to,
            _ => return None,
        };
        self.liberates(self.current, to).then_some(to)
    }

    /// Partisans that join a liberator from `armies` rebels: `join_fraction` rounded down, at
    /// least 1 (the territory needs a garrison), at most all.
    pub fn joining(&self, armies: u32) -> u32 {
        ((armies as f64 * self.rules.nations.join_fraction.clamp(0.0, 1.0)).floor() as u32).max(1).min(armies.max(1))
    }

    /// The current player liberates `t`. Returns true if the game is over.
    pub(super) fn liberate<S: EventSink>(&mut self, t: TerritoryId, sink: &mut S) -> bool {
        let p = self.current;
        let rebels = self.owner[t as usize];
        let had = self.armies[t as usize];
        let joined = self.joining(had);
        sink.emit(|| Event::Liberated { player: p, territory: t, rebels, joined, disbanded: had.saturating_sub(joined) });
        let over = self.take_territory(t, sink);
        self.armies[t as usize] = joined;
        if self.units_on() {
            self.cavalry[t as usize] = 0;
            self.artillery[t as usize] = 0;
        }
        over
    }

    /// Is nation `s` near `t`: alive, and holding a land neighbour or a ship in a sea on its
    /// coast?
    pub fn sympathy_near(&self, s: PlayerId, t: TerritoryId) -> bool {
        self.alive[s as usize]
            && (self.map.neighbours(t).iter().any(|&m| self.owner[m as usize] == s)
                || self.ships.iter().any(|sh| sh.owner == s && self.map.is_coast(t, sh.zone)))
    }

    /// The chance that `t` rises at the end of its holder's turn now (0 if it can't).
    pub fn uprising_chance(&self, t: TerritoryId) -> f64 {
        if !self.uprisings_on() {
            return 0.0;
        }
        let sc = self.scenario.as_ref().unwrap();
        let Some(r) = &sc.politics.resistance[t as usize] else { return 0.0 };
        let o = self.owner[t as usize];
        // An army keeps order where it stands (a guest's too).
        if o == r.sympathy || sc.rebels[o as usize] || self.marshals.iter().any(|m| m.territory == Some(t)) {
            return 0.0;
        }
        let f = if self.sympathy_near(r.sympathy, t) { self.rules.nations.near_factor } else { 1.0 };
        (r.score * f).clamp(0.0, 1.0)
    }

    /// End of `p`'s turn: each of its territories with resistance may rise (one roll each, only
    /// for those with a chance, so games without resistance draw the same dice). The rebels
    /// fight the garrison: a garrison larger than the partisans loses that many units (worn
    /// down); otherwise the rebels take the territory with all their partisans and the
    /// garrison is lost. A marshal of the holder keeps order where he stands. Returns true if
    /// the game is decided.
    pub(super) fn uprising_step<D: Dice + ?Sized, S: EventSink>(&mut self, p: PlayerId, dice: &mut D, sink: &mut S) -> bool {
        if !self.uprisings_on() {
            return false;
        }
        let sc = self.scenario.clone().unwrap();
        for t in 0..self.map.num_territories() {
            let Some(r) = &sc.politics.resistance[t] else { continue };
            if self.owner[t] != p {
                continue;
            }
            let t = t as TerritoryId;
            let chance = self.uprising_chance(t);
            if chance <= 0.0 || (dice.below(1_000_000) as f64) >= chance * 1_000_000.0 {
                continue;
            }
            let (rebels, armies) = (r.rebels, r.armies);
            let g = self.armies[t as usize];
            if g > armies {
                let by_unit: Option<Kinds> = if self.units_on() {
                    Some(self.take_losses_infantry_first(t, armies))
                } else {
                    self.armies[t as usize] -= armies;
                    self.fix_units(t);
                    None
                };
                sink.emit(|| Event::Uprising { player: p, rebels, territory: t, armies, losses: armies, taken: false, by_unit });
                continue;
            }
            self.owner[t as usize] = rebels;
            self.territory_count[p as usize] -= 1;
            self.territory_count[rebels as usize] += 1;
            self.armies[t as usize] = armies;
            if self.units_on() {
                self.cavalry[t as usize] = 0;
                self.artillery[t as usize] = 0;
            }
            self.alive[rebels as usize] = true;
            sink.emit(|| Event::Uprising { player: p, rebels, territory: t, armies, losses: g, taken: true, by_unit: None });
            if self.territory_count[p as usize] == 0 {
                return self.eliminate(p, rebels, sink);
            }
        }
        false
    }

    /// A revolt against `p`'s own government (domestic unrest) picks among `cands`: uniformly
    /// (as in round 4) unless uprisings are on and the candidates' resistance differs, then
    /// weighted by 1 + 10 × resistance score. Returns the territory and the rebels taking it:
    /// the territory's own rebels if it has resistance against `p`, else `default`.
    pub(super) fn pick_revolt<D: Dice + ?Sized>(&self, p: PlayerId, cands: &[TerritoryId], default: PlayerId, dice: &mut D) -> (TerritoryId, PlayerId) {
        let res = |t: TerritoryId| {
            if !self.uprisings_on() {
                return None;
            }
            self.politics().and_then(|pol| pol.resistance[t as usize].as_ref()).filter(|r| r.sympathy != p)
        };
        let w: Vec<u32> = cands.iter().map(|&t| 1 + res(t).map_or(0, |r| (10.0 * r.score).round() as u32)).collect();
        let t = if w.iter().all(|&x| x == w[0]) {
            cands[dice.below(cands.len() as u32) as usize]
        } else {
            let mut x = dice.below(w.iter().sum());
            let mut pick = cands[0];
            for (i, &wi) in w.iter().enumerate() {
                if x < wi {
                    pick = cands[i];
                    break;
                }
                x -= wi;
            }
            pick
        };
        (t, res(t).map_or(default, |r| r.rebels))
    }
}
