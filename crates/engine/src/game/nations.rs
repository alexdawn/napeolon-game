//! Nation mechanics of phase 5b on the game state (`crate::politics`; `docs/europe.md`,
//! "Nations (phase 5b)"): loyalist uprisings and liberation, revolts against one's own
//! government picked by resistance, Spain's decay and the reform after defeat, subsidies.
//! The domestic-unrest track itself stays in `game.rs` (it is the generalised round 4 rule).

use super::GameState;
use crate::action::{Action, Event, EventSink, PlayerId};
use crate::battle::Dice;
use crate::map::TerritoryId;
use crate::politics::{Politics, ReformKind, UnlockReason};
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
        }
    }
}

impl GameState {
    /// The scenario's compiled politics block, if a scenario is played.
    pub fn politics(&self) -> Option<&Politics> {
        self.scenario.as_ref().map(|sc| &sc.politics)
    }

    /// Are `p` and `q` at peace by a treaty this round (`nations.treaties`)? Neither may then
    /// attack, march into or land on the other's territory.
    pub fn at_peace(&self, p: PlayerId, q: PlayerId) -> bool {
        self.rules.nations.treaties && self.politics().is_some_and(|pol| pol.peace_until(p, q) >= self.round.max(1))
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
        for to in self.subsidy_targets(p) {
            out.push(Action::Subsidy { to, amount: room });
            if room > 1 {
                out.push(Action::Subsidy { to, amount: room.div_ceil(2) });
            }
        }
    }

    pub(super) fn check_subsidy(&self, to: PlayerId, amount: u32) -> Result<(), &'static str> {
        let p = self.current;
        if self.subsidy_room(p) == 0 {
            Err("no subsidies to pay (not a subsidiser, rule off, or this turn's share paid)")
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
            Action::Attack { to, .. } | Action::Blitz { to, .. } | Action::MarchArmy { to, .. } | Action::Unload { to, .. } => to,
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
        if o == r.sympathy || sc.rebels[o as usize] || self.marshals.iter().any(|m| m.owner == o && m.territory == Some(t)) {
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
