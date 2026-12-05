//! What the UI needs to let a human choose any legal action: the engine's `legal_actions` only
//! lists representative counts (1/all, min/mid/max), so the prompt gives ranges instead.

use engine::cards::{self, Card, CardBonus};
use engine::rules::FortifyMode;
use engine::politics::TreatyKind;
use engine::units::Kinds;
use engine::{Action, BattleOdds, GameState, MarshalId, Phase, PlayerId, SeaId, ShipId, ShipKind, TerritoryId};
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Prompt {
    /// The seat asked to act: the current player, or in `respond` the responder to an offer
    /// (the proposer, when answering a counter), or in `access_end` the guest whose access
    /// ended (`GameState::actor`). A hot-seat UI shows a hand-over screen when it changes.
    pub seat: PlayerId,
    /// The seat whose turn it is (differs from `seat` only in `respond` and `access_end`).
    pub current: PlayerId,
    pub phase: &'static str,
    pub turn: u32,
    pub round: u32,
    /// Armies left to place (reinforcement pool, or the setup pool in `setup_place`).
    pub pool: u32,
    /// The prompted seat's own hand, in hand order (trade indices refer to it).
    pub hand: Vec<HandCard>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trade: Option<TradeInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PlaceInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attack: Vec<AttackFrom>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occupy: Option<OccupyInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fortify: Vec<FortifyFrom>,
    /// Naval maps, reinforce phases: seas where ships can be bought now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildInfo>,
    /// Naval maps: every ship of the prompted seat, with its options (attack phase only; empty
    /// option lists in other phases).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ships: Vec<ShipInfo>,
    /// `"end_attack"`, `"end_turn"` or null: the action that ends the current phase.
    pub can_end: Option<&'static str>,
    /// Marshals, army battles, unit types, forage and the scenario's nation actions (empty
    /// under the classic and naval rules).
    #[serde(flatten)]
    pub nap: crate::napoleonic::Napoleonic,
    /// Ship groups and the treasury (phase 4): the legal `move_group`, `join_group`,
    /// `split_ship`, `unload_group`, `embark`, `load_units` and `bank` actions, as action
    /// objects.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Action>,
    /// Ship groups (attack phase): each group's `move_group` and `unload_group` targets with
    /// odds (every group, single ships too).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<GroupInfo>,
    /// Treasury rule on: the seat's banked points (already part of `pool` in its turn).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub treasury: Option<u32>,
    /// Diplomacy (Europe: offers, treaties, subsidies, unrest), when any of those rules is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diplomacy: Option<DiplomacyInfo>,
}

/// What a diplomacy screen needs (diplomacy round; `docs/europe.md`, "Diplomacy").
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DiplomacyInfo {
    /// `respond`: the offer waiting for the prompted seat's answer (`respond {from, accept}`
    /// with `from` = `answer_to`); with `counter` set these are the responder's counter terms
    /// and the prompted seat is the original proposer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub respond: Option<OfferInfo>,
    /// Counter offers (`nations.counter_offers`): the terms the prompted responder may counter
    /// with now (`counter {from, deal, rounds, payment}`); absent once countered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counter: Option<CounterOption>,
    /// `access_end`: the prompted seat's guest army whose access ended, with what staying
    /// regardless would mean (`access_end {marshal, stay}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_end: Option<AccessEndInfo>,
    /// The prompted seat's treaties in force.
    pub treaties: Vec<TreatyInfo>,
    /// Offers it may make now: per power, the deals allowed, with any payment from 0 to
    /// `max_payment` and any length from 1 to `max_rounds` (`default_rounds` suggested).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<OfferOption>,
    /// Treaties it may break now (`break_treaty {with}`), with the cost.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub breakable: Vec<BreakOption>,
    /// Powers whose territory its armies may march through (military access).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub access: Vec<PlayerId>,
    /// Its income from trade treaties per turn.
    pub trade_income: u32,
    /// Subsidies it may pay now (any amount from 1 to `max` to one of `targets`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subsidy: Option<SubsidyInfo>,
    /// Its unrest track, if it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unrest: Option<UnrestInfo>,
    /// Legal marches through access territory now (`march_through` actions).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marches_through: Vec<Action>,
    /// Every other living major power, for a diplomacy screen: friendliness both ways and its
    /// unrest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub powers: Vec<PowerInfo>,
    /// Standing access (`nations.access_stay`): marches that would end in a partner's land as
    /// a guest (`march_army` actions), with what staying there would cost.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<StayOption>,
    /// The prompted seat's armies standing as guests in other powers' land.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guests: Vec<GuestInfo>,
    /// Other powers' armies standing as guests in the prompted seat's land.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hosted: Vec<GuestInfo>,
}

/// Another major power as the prompted seat sees it.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PowerInfo {
    pub seat: PlayerId,
    /// How friendly it is toward the prompted seat, as the AIs judge an offer without
    /// attitudes (`ai::util::friendliness`: the historical relation less `break_beta` per
    /// treaty the prompted seat broke). AIs accept from about -0.1 up.
    pub toward_you: f64,
    /// How friendly the prompted seat is toward it, by the same rule.
    pub from_you: f64,
    /// Treaties it has broken.
    pub betrayals: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unrest: Option<UnrestInfo>,
}

/// A march that would end as a guest (standing access).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct StayOption {
    pub marshal: MarshalId,
    pub from: TerritoryId,
    pub to: TerritoryId,
    pub host: PlayerId,
    /// An enemy of the host or of the guest borders `to`: no unrest or ill will for staying.
    pub threatened: bool,
    /// After the march the territory would be at or over its forage limit (unrest
    /// `guest_unrest` a turn unless threatened), and over it (the host's friendliness falls by
    /// `guest_beta` a turn).
    pub at_limit: bool,
    pub over_limit: bool,
    pub guest_unrest: u32,
    pub guest_beta: f64,
    /// `nations.overstay_host_unrest`: the overstay unrest goes to the host, not the guest.
    pub host_unrest: bool,
}

/// What a counter may propose (counter offers): any of `deals`, for 1 to `max_rounds`
/// rounds, asking a payment from 0 to `max_payment` (the proposer's pool); the terms must
/// differ from the offer's.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct CounterOption {
    /// The proposer (`counter {from}`).
    pub from: PlayerId,
    pub deals: Vec<TreatyKind>,
    pub max_rounds: u32,
    pub max_payment: u32,
}

/// A guest army whose access ended (`access_end`).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AccessEndInfo {
    pub marshal: MarshalId,
    pub host: PlayerId,
    pub territory: TerritoryId,
    /// The army's units, and the other units on the territory it would fight.
    pub units: u32,
    pub defenders: u32,
    /// Staying regardless is allowed (the army has units; not the host's last territory).
    pub can_stay: bool,
    /// The estimated chance that the army beats the defenders (fought to the end).
    pub p_win: f64,
    /// Staying is a breach: unrest added and the level after it, the revolt threshold
    /// reached, friendliness every other power loses.
    pub unrest: u32,
    pub unrest_after: u32,
    pub revolt: bool,
    pub friendliness_loss: f64,
    /// Where leaving goes: the nearest territory of its own (none: the army disbands).
    pub leave_to: Option<TerritoryId>,
}
/// A guest army (standing access).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GuestInfo {
    pub marshal: MarshalId,
    pub owner: PlayerId,
    pub host: PlayerId,
    pub territory: TerritoryId,
    pub units: u32,
    /// Units on the territory and its forage limit now.
    pub armies: u32,
    pub forage_limit: u32,
    pub threatened: bool,
    /// Overstaying now: unrest for the guest at the end of its turn (`at_limit`), and the host's
    /// friendliness lost (`over_limit`).
    pub at_limit: bool,
    pub over_limit: bool,
    /// The last round the access treaty holds (the army must leave after it).
    pub access_until: u32,
    /// Friendliness the host has lost toward the guest so far for overstaying.
    pub grievance: f64,
    /// `nations.overstay_host_unrest`: the overstay unrest goes to the host.
    pub host_unrest: bool,
}

fn guest_info(s: &GameState, m: &engine::Marshal) -> Option<GuestInfo> {
    let t = m.territory?;
    let host = s.owner[t as usize];
    let (at_limit, over_limit) = s.overstay(m);
    let access_until = s.treaties_between(m.owner, host).filter(|x| x.kind == TreatyKind::Access).map(|x| x.until).max().unwrap_or(0);
    Some(GuestInfo {
        marshal: m.id,
        owner: m.owner,
        host,
        territory: t,
        units: m.units,
        armies: s.armies[t as usize],
        forage_limit: s.forage_limit(t),
        threatened: s.guest_threatened(t, m.owner),
        at_limit,
        over_limit,
        access_until,
        grievance: s.grievance(host, m.owner),
        host_unrest: s.rules.nations.overstay_host_unrest,
    })
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct OfferInfo {
    pub from: PlayerId,
    pub to: PlayerId,
    pub deal: TreatyKind,
    pub rounds: u32,
    pub payment: u32,
    /// The last round the treaty would hold if accepted now.
    pub until: u32,
    /// Counter offers: these are `to`'s counter terms to `from`'s offer, answered by `from`.
    pub counter: bool,
    /// The seat whose terms the prompted seat answers (`respond {from: answer_to}`).
    pub answer_to: PlayerId,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TreatyInfo {
    pub partner: PlayerId,
    pub kind: TreatyKind,
    pub until: u32,
    /// Rounds after this one that it still holds.
    pub rounds_left: u32,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct OfferOption {
    pub to: PlayerId,
    pub deals: Vec<TreatyKind>,
    pub max_payment: u32,
    pub default_rounds: u32,
    pub max_rounds: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BreakOption {
    pub with: PlayerId,
    pub kinds: Vec<TreatyKind>,
    /// Unrest added, and the level after it.
    pub unrest: u32,
    pub unrest_after: u32,
    /// The level after reaches the revolt threshold (a revolt at the end of this turn).
    pub revolt: bool,
    /// Friendliness every other power loses toward the breaker.
    pub friendliness_loss: f64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SubsidyInfo {
    pub max: u32,
    pub targets: Vec<PlayerId>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct UnrestInfo {
    pub level: u32,
    pub threshold: u32,
}

fn access_end_info(s: &GameState, id: MarshalId) -> Option<AccessEndInfo> {
    let m = &s.marshals[id as usize];
    let t = m.territory?;
    let host = s.owner[t as usize];
    let mut def = s.kinds_at(t);
    engine::units::sub(&mut def, &m.kinds());
    let level = s.unrest.get(m.owner as usize).copied().unwrap_or(0);
    let unrest = if s.unrest_rule(m.owner).is_some() { s.rules.nations.break_unrest } else { 0 };
    let threshold = s.unrest_rule(m.owner).map(|(u, _)| u.threshold);
    // Leaving goes to the nearest own territory (breadth first, lowest id on ties).
    let n = s.map.num_territories();
    let mut seen = vec![false; n];
    seen[t as usize] = true;
    let mut frontier = vec![t];
    let mut leave_to = None;
    while !frontier.is_empty() && leave_to.is_none() {
        let mut next = Vec::new();
        for &x in &frontier {
            for &u in s.map.neighbours(x) {
                if !seen[u as usize] {
                    seen[u as usize] = true;
                    next.push(u);
                }
            }
        }
        next.sort_unstable();
        leave_to = next.iter().copied().find(|&u| s.owner[u as usize] == m.owner);
        frontier = next;
    }
    Some(AccessEndInfo {
        marshal: id,
        host,
        territory: t,
        units: m.units,
        defenders: engine::units::total(&def),
        can_stay: s.may_stay_regardless(id),
        p_win: engine::units::estimate(&m.kinds(), &def, true).0,
        unrest,
        unrest_after: level + unrest,
        revolt: threshold.is_some_and(|th| level + unrest >= th),
        friendliness_loss: s.rules.nations.break_beta,
        leave_to,
    })
}

fn diplomacy_info(s: &GameState, p: PlayerId) -> Option<DiplomacyInfo> {
    let rn = &s.rules.nations;
    if s.scenario.is_none() || !(rn.diplomacy || rn.breakable || rn.treaties || rn.subsidies || rn.subsidies_general || rn.passive_unrest) {
        return None;
    }
    let mine = s.current == p && !matches!(s.phase, Phase::Respond | Phase::AccessEnd);
    let respond = (s.phase == Phase::Respond && s.actor() == p).then(|| s.pending_offer()).flatten().map(|o| OfferInfo {
        from: o.from,
        to: o.to,
        deal: o.deal,
        rounds: o.rounds,
        payment: o.payment,
        until: s.round.max(1) + o.rounds,
        counter: o.countered,
        answer_to: if o.countered { o.to } else { o.from },
    });
    let counter = respond.as_ref().filter(|o| !o.counter && s.counters_on()).map(|o| CounterOption {
        from: o.from,
        deals: TreatyKind::ALL.into_iter().filter(|&d| (1..=engine::politics::MAX_OFFER_ROUNDS).any(|r| s.counter_blocked(d, r, 0).is_none() || s.counter_blocked(d, r, 1.min(s.pool)).is_none())).collect(),
        max_rounds: engine::politics::MAX_OFFER_ROUNDS,
        max_payment: s.pool,
    });
    let access_end = (s.phase == Phase::AccessEnd && s.actor() == p).then(|| s.pending_access_end()).flatten().and_then(|id| access_end_info(s, id));
    let r = s.round.max(1);
    let treaties = s
        .nations
        .treaties
        .iter()
        .filter(|t| t.until >= r && t.involves(p))
        .map(|t| TreatyInfo { partner: t.partner(p), kind: t.kind, until: t.until, rounds_left: t.until - r, name: s.treaty_name(t) })
        .collect();
    let offer_phase = matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade | Phase::Attack);
    let offers = if mine && offer_phase {
        (0..s.num_players)
            .filter_map(|to| {
                let deals: Vec<TreatyKind> = TreatyKind::ALL.into_iter().filter(|&d| s.offer_blocked(p, to, d, 1, 0).is_none()).collect();
                (!deals.is_empty()).then(|| OfferOption {
                    to,
                    deals,
                    max_payment: s.pool,
                    default_rounds: rn.offer_rounds,
                    max_rounds: engine::politics::MAX_OFFER_ROUNDS,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let level = s.unrest.get(p as usize).copied().unwrap_or(0);
    let threshold = s.unrest_rule(p).map(|(u, _)| u.threshold);
    let breakable = if mine && s.phase == Phase::Attack {
        s.breakable_partners(p)
            .into_iter()
            .map(|with| {
                let kinds = s.treaties_between(p, with).map(|t| t.kind).collect();
                let after = level + rn.break_unrest;
                BreakOption { with, kinds, unrest: rn.break_unrest, unrest_after: after, revolt: threshold.is_some_and(|th| after >= th), friendliness_loss: rn.break_beta }
            })
            .collect()
    } else {
        Vec::new()
    };
    let access = (0..s.num_players).filter(|&q| s.has_access(p, q)).collect();
    let max = if mine { s.subsidy_room(p) } else { 0 };
    let subsidy = (max > 0 && matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade)).then(|| SubsidyInfo { max, targets: s.subsidy_targets(p) });
    let marches_through = if mine && s.phase == Phase::Attack {
        s.legal_actions().into_iter().filter(|a| matches!(a, Action::MarchThrough { .. })).collect()
    } else {
        Vec::new()
    };
    let stays = if mine && s.phase == Phase::Attack && s.stay_on() {
        s.legal_actions()
            .into_iter()
            .filter_map(|a| {
                let Action::MarchArmy { marshal, to } = a else { return None };
                if !s.can_stay(p, to) {
                    return None;
                }
                let m = &s.marshals[marshal as usize];
                let from = m.territory?;
                let armies = s.armies[to as usize] + s.march_attackers(marshal);
                let limit = s.forage_limit(to) + s.train(m);
                let threatened = s.guest_threatened(to, p);
                Some(StayOption {
                    marshal,
                    from,
                    to,
                    host: s.owner[to as usize],
                    threatened,
                    at_limit: !threatened && armies >= limit,
                    over_limit: !threatened && armies > limit,
                    guest_unrest: rn.guest_unrest,
                    guest_beta: rn.guest_beta,
                    host_unrest: rn.overstay_host_unrest,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let (guests, hosted) = if s.stay_on() {
        let g = s.marshals.iter().filter(|m| m.owner == p && s.is_guest(m)).filter_map(|m| guest_info(s, m)).collect();
        let h = s.marshals.iter().filter(|m| m.territory.is_some_and(|t| s.owner[t as usize] == p) && m.owner != p).filter_map(|m| guest_info(s, m)).collect();
        (g, h)
    } else {
        (Vec::new(), Vec::new())
    };
    Some(DiplomacyInfo {
        respond,
        counter,
        access_end,
        treaties,
        offers,
        breakable,
        access,
        trade_income: if rn.diplomacy { rn.trade_income * s.trade_partners(p) } else { 0 },
        subsidy,
        unrest: threshold.map(|threshold| UnrestInfo { level, threshold }),
        marches_through,
        powers: (0..s.num_players)
            .filter(|&q| q != p && !s.is_minor(q) && s.alive.get(q as usize).copied().unwrap_or(false))
            .map(|q| PowerInfo {
                seat: q,
                toward_you: r4(ai::util::friendliness(s, q, p, None)),
                from_you: r4(ai::util::friendliness(s, p, q, None)),
                betrayals: s.nations.betrayals.get(q as usize).copied().unwrap_or(0),
                unrest: s.unrest_rule(q).map(|(u, _)| UnrestInfo { level: s.unrest.get(q as usize).copied().unwrap_or(0), threshold: u.threshold }),
            })
            .collect(),
        stays,
        guests,
        hosted,
    })
}

/// One ship group of the prompted seat (phase 4): ships of one owner in one sea sharing a
/// `group`, which `move_group` moves together.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GroupInfo {
    pub group: ShipId,
    pub zone: SeaId,
    pub ships: Vec<ShipId>,
    pub fleets: u32,
    pub transports: u32,
    pub cargo: u32,
    /// Marshals aboard (their armies are on the group's transports).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marshals: Vec<MarshalId>,
    pub moves_left: u8,
    /// `move_group` targets (with battle odds for the group's fleets).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<ShipMove>,
    /// `unload_group` targets: every loaded transport lands at once.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unload: Vec<UnloadTo>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BuildInfo {
    /// Reinforcement points per ship.
    pub fleet_cost: u32,
    pub transport_cost: u32,
    pub zones: Vec<BuildZone>,
    /// Squadrons (`naval.squadrons`): only fleets are built, and each carries this many units
    /// (0: the classic fleets and transports).
    #[serde(skip_serializing_if = "is_zero")]
    pub squadron_capacity: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BuildZone {
    pub zone: SeaId,
    /// Kinds affordable from the pool (fleet before transport).
    pub kinds: Vec<ShipKind>,
    /// Cost multiplier (city-only recruiting: 2 when only cities outside home touch the sea).
    #[serde(skip_serializing_if = "is_one")]
    pub cost_factor: u32,
    /// Enemy transports in the sea (always unescorted here): a fleet built there sinks them.
    pub sinks: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ShipInfo {
    pub ship: ShipId,
    pub kind: ShipKind,
    pub zone: SeaId,
    /// The ship's group (phase 4; a new ship is its own group).
    pub group: ShipId,
    /// A marshal's army transport: the marshal aboard.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marshal: Option<MarshalId>,
    /// Cargo by type, with unit types.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub units: Option<Kinds>,
    pub cargo: u32,
    /// Units it can carry: transport capacity, 0 for fleets (squadrons, `naval.squadrons`:
    /// fleets carry and transports don't exist).
    pub capacity: u32,
    pub moves_left: u8,
    /// Loaded this turn: can't unload until next turn.
    pub loaded_this_turn: bool,
    /// Load any count from 1 to `max` from `from`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub load: Vec<LoadFrom>,
    /// Adjacent seas the ship may sail into now.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<ShipMove>,
    /// Coasts the cargo may be unloaded on (all of it): friendly ones are a move, enemy ones a
    /// landing (with odds).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unload: Vec<UnloadTo>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct LoadFrom {
    pub from: TerritoryId,
    pub max: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ShipMove {
    pub to: SeaId,
    /// A fleet entering enemy fleets fights at once (and stops there).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battle: Option<FleetBattle>,
    /// Enemy transports there that a fleet sinks on arrival when no enemy fleet is left.
    #[serde(skip_serializing_if = "is_zero")]
    pub sinks: u32,
}

fn is_zero(x: &u32) -> bool {
    *x == 0
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FleetBattle {
    /// Our fleets in the sea after moving in (all of them fight).
    pub attackers: u32,
    /// Enemy fleets there (fought owner by owner, in seat order).
    pub defenders: u32,
    /// P(we keep at least one fleet: every enemy ship there is sunk).
    pub p_win: f64,
    /// P(every fleet on both sides is sunk: transports survive).
    pub p_draw: f64,
    /// Expected fleets we have left.
    pub expected_left: f64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct UnloadTo {
    pub to: TerritoryId,
    /// Present when `to` is an enemy territory: an amphibious assault (blitz, no retreat).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landing: Option<Landing>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Landing {
    pub attackers: u32,
    pub defenders: u32,
    pub p_win: f64,
    /// Expected survivors of the landed armies (whether or not the landing wins).
    pub expected_left: f64,
    /// Landings as army battles: both sides by type if every land army in reach joins.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attacker_kinds: Option<Kinds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defender_kinds: Option<Kinds>,
}

/// Odds of landing `party` on `to`: an army battle (typed, with the land armies that would
/// join) when landings are battles, else the classic one-shot assault.
fn landing_odds(s: &GameState, party: Kinds, to: TerritoryId) -> Landing {
    if s.naval_battles() {
        let (a, d) = s.preview_landing(party, to);
        let (na, nd) = (engine::units::total(&a), engine::units::total(&d));
        Landing {
            attackers: na,
            defenders: nd,
            p_win: r4(engine::units::p_win_with(&a, &d, true, &s.march_combat(to))),
            expected_left: r4(battle_odds().expected_survivors(na, nd.max(1)).0),
            attacker_kinds: Some(a),
            defender_kinds: Some(d),
        }
    } else {
        let (n, d) = (engine::units::total(&party), s.armies[to as usize]);
        let o = battle_odds();
        Landing { attackers: n, defenders: d, p_win: r4(o.p_win(n, d)), expected_left: r4(o.expected_survivors(n, d).0), attacker_kinds: None, defender_kinds: None }
    }
}

pub(crate) fn battle_odds() -> &'static BattleOdds {
    static ODDS: OnceLock<BattleOdds> = OnceLock::new();
    ODDS.get_or_init(|| BattleOdds::new(200))
}

/// Round to 4 decimals (keeps prompts short and comparable).
fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// One naval battle fought to the end, `a` attacking fleets against `d`, each die hitting with
/// probability `p`: (`win[k]` = P(the attacker ends with k ≥ 1 fleets), P(both wiped out)).
pub fn fleet_battle_outcome(a: u32, d: u32, p: f64) -> (Vec<f64>, f64) {
    let (a, d) = (a as usize, d as usize);
    let binom = |n: usize| -> Vec<f64> {
        let mut row = vec![0.0; n + 1];
        row[0] = 1.0;
        for _ in 0..n {
            for h in (0..row.len()).rev() {
                row[h] = row[h] * (1.0 - p) + if h > 0 { row[h - 1] * p } else { 0.0 };
            }
        }
        row
    };
    let bins: Vec<Vec<f64>> = (0..=a.max(d)).map(binom).collect();
    // reach[i][j] = P(passing through state (i attackers, j defenders)), conditioned on rounds
    // where someone hits. States only go down, so process in decreasing i + j.
    let w = d + 1;
    let mut reach = vec![0.0; (a + 1) * w];
    reach[a * w + d] = 1.0;
    let mut win = vec![0.0; a + 1];
    let mut draw = 0.0;
    for sum in (0..=a + d).rev() {
        for i in 0..=a.min(sum) {
            let j = sum - i;
            if j > d {
                continue;
            }
            let pr = reach[i * w + j];
            if pr == 0.0 {
                continue;
            }
            if i == 0 || j == 0 {
                if j == 0 && i > 0 {
                    win[i] += pr;
                } else if i == 0 && j == 0 {
                    draw += pr;
                }
                continue;
            }
            let stay = bins[i][0] * bins[j][0];
            for (ha, &pa) in bins[i].iter().enumerate() {
                for (hd, &pd) in bins[j].iter().enumerate() {
                    if ha == 0 && hd == 0 {
                        continue;
                    }
                    let (i2, j2) = (i - hd.min(i), j - ha.min(j));
                    reach[i2 * w + j2] += pr * pa * pd / (1.0 - stay);
                }
            }
        }
    }
    (win, draw)
}

/// Odds of the current player's fleet moving into `z` (where it is not yet): the engine fights
/// each enemy with fleets there in seat order, with all our fleets in the sea.
fn fleet_battle(s: &GameState, z: SeaId, p: PlayerId) -> Option<FleetBattle> {
    fleet_battle_n(s, z, p, 1)
}

/// `fleet_battle` with `extra` fleets of ours sailing in (a group's fleets).
fn fleet_battle_n(s: &GameState, z: SeaId, p: PlayerId, extra: u32) -> Option<FleetBattle> {
    let fleets = |q: PlayerId| s.ships.iter().filter(|sh| sh.zone == z && sh.owner == q && sh.kind == ShipKind::Fleet).count() as u32;
    let enemies: Vec<u32> = (0..s.num_players).filter(|&q| q != p).map(fleets).filter(|&d| d > 0).collect();
    if enemies.is_empty() {
        return None;
    }
    let a0 = fleets(p) + extra;
    if a0 == 0 {
        return None;
    }
    let hit = (7.0 - s.rules.naval.fleet_hit as f64).clamp(0.0, 6.0) / 6.0;
    // dist[k] = P(k of our fleets left) before the next enemy.
    let mut dist = vec![0.0; a0 as usize + 1];
    dist[a0 as usize] = 1.0;
    let mut draw = 0.0;
    for (n, &d) in enemies.iter().enumerate() {
        let last = n + 1 == enemies.len();
        let mut next = vec![0.0; a0 as usize + 1];
        for (k, &pk) in dist.iter().enumerate() {
            if pk == 0.0 {
                continue;
            }
            if k == 0 {
                next[0] += pk;
                continue;
            }
            let (win, dr) = fleet_battle_outcome(k as u32, d, hit);
            for (k2, &pw) in win.iter().enumerate() {
                next[k2] += pk * pw;
            }
            let lost = 1.0 - win.iter().sum::<f64>();
            next[0] += pk * lost;
            if last {
                draw += pk * dr;
            }
        }
        dist = next;
    }
    let p_win: f64 = dist.iter().skip(1).sum();
    let expected: f64 = dist.iter().enumerate().map(|(k, &x)| k as f64 * x).sum();
    Some(FleetBattle {
        attackers: a0,
        defenders: enemies.iter().sum(),
        p_win: r4(p_win),
        p_draw: r4(draw),
        expected_left: r4(expected),
    })
}

fn enemy_transports(s: &GameState, z: SeaId, p: PlayerId) -> u32 {
    s.ships.iter().filter(|sh| sh.zone == z && sh.owner != p && sh.kind == ShipKind::Transport).count() as u32
}

fn build_info(s: &GameState, p: PlayerId) -> Option<BuildInfo> {
    let zones: Vec<BuildZone> = (0..s.map.num_seas() as SeaId)
        .filter_map(|z| {
            let f = s.build_factor(z, p)?;
            let kinds: Vec<ShipKind> =
                s.buildable_kinds().iter().copied().filter(|&k| s.pool >= f * s.ship_cost(k)).collect();
            (!kinds.is_empty()).then(|| BuildZone { zone: z, kinds, cost_factor: f, sinks: enemy_transports(s, z, p) })
        })
        .collect();
    (!zones.is_empty()).then(|| BuildInfo {
        fleet_cost: s.ship_cost(ShipKind::Fleet),
        transport_cost: s.ship_cost(ShipKind::Transport),
        zones,
        squadron_capacity: if s.rules.naval.squadrons { s.cargo_cap() } else { 0 },
    })
}

/// The seat's ship groups with their `move_group` / `unload_group` targets.
fn group_infos(s: &GameState, p: PlayerId) -> Vec<GroupInfo> {
    let mut out: Vec<GroupInfo> = Vec::new();
    for sh in s.ships.iter().filter(|sh| sh.owner == p) {
        if out.iter().any(|g| g.zone == sh.zone && g.group == sh.group) {
            continue;
        }
        let ships = s.group_of(sh.id);
        let members: Vec<&engine::naval::Ship> = ships.iter().filter_map(|&i| s.ship(i)).collect();
        let fleets = members.iter().filter(|x| x.kind == ShipKind::Fleet).count() as u32;
        let mut marshals: Vec<MarshalId> = members.iter().filter_map(|x| x.marshal).collect();
        marshals.dedup();
        // Every group's targets (single ships too; the legal-action list only names groups of
        // two or more): a whole-group move and a whole-group landing, as the engine checks them.
        let rep = sh.id;
        let mut moves = Vec::new();
        for &to in s.map.sea_neighbours(sh.zone) {
            if s.check(&Action::MoveGroup { ship: rep, to }).is_ok() {
                let battle = if fleets > 0 { fleet_battle_n(s, to, p, fleets) } else { None };
                let sinks = if fleets > 0 { enemy_transports(s, to, p) } else { 0 };
                moves.push(ShipMove { to, battle, sinks });
            }
        }
        let mut unload = Vec::new();
        for &to in s.map.sea_coasts(sh.zone) {
            if s.check(&Action::UnloadGroup { ship: rep, to }).is_ok() {
                let party = members.iter().filter(|x| x.loaded_turn != s.turn).fold([0; 3], |mut k, x| {
                    engine::units::add(&mut k, &x.units);
                    k
                });
                let landing = (s.owner[to as usize] != p).then(|| landing_odds(s, party, to));
                unload.push(UnloadTo { to, landing });
            }
        }
        out.push(GroupInfo {
            group: sh.group,
            zone: sh.zone,
            fleets,
            transports: members.len() as u32 - fleets,
            cargo: members.iter().map(|x| x.cargo).sum(),
            marshals,
            moves_left: s.group_moves(sh.id),
            ships,
            moves,
            unload,
        });
    }
    out
}

/// The seat's ships; with `options`, what each can do now (mirrors `GameState::check`).
fn ship_infos(s: &GameState, p: PlayerId, options: bool) -> Vec<ShipInfo> {
    let cap = s.cargo_cap();
    s.ships
        .iter()
        .filter(|sh| sh.owner == p)
        .map(|sh| {
            let transport = s.carrier(sh.kind);
            let mut info = ShipInfo {
                ship: sh.id,
                kind: sh.kind,
                zone: sh.zone,
                group: sh.group,
                marshal: sh.marshal,
                units: s.units_on().then_some(sh.units),
                cargo: sh.cargo,
                capacity: if transport { cap } else { 0 },
                moves_left: sh.moves_left,
                loaded_this_turn: sh.cargo > 0 && sh.loaded_turn == s.turn,
                load: Vec::new(),
                moves: Vec::new(),
                unload: Vec::new(),
            };
            if !options {
                return info;
            }
            if transport && !sh.moved && sh.cargo < cap {
                for &t in s.map.sea_coasts(sh.zone) {
                    let a = s.armies[t as usize];
                    let free = if s.marshals_on() { engine::units::total(&s.load_kinds(t)) } else { a.saturating_sub(1) };
                    if s.owner[t as usize] == p && free >= 1 && sh.marshal.is_none() {
                        info.load.push(LoadFrom { from: t, max: (cap - sh.cargo).min(free) });
                    }
                }
            }
            if transport && sh.cargo > 0 && sh.loaded_turn != s.turn {
                for &t in s.map.sea_coasts(sh.zone) {
                    if s.check(&Action::Unload { ship: sh.id, to: t }).is_err() {
                        continue;
                    }
                    // An army's transport lands the whole army.
                    let party = match sh.marshal {
                        Some(m) => s.ships.iter().filter(|x| x.marshal == Some(m)).fold([0; 3], |mut k, x| {
                            engine::units::add(&mut k, &x.units);
                            k
                        }),
                        None => sh.units,
                    };
                    let landing = (s.owner[t as usize] != p).then(|| landing_odds(s, party, t));
                    info.unload.push(UnloadTo { to: t, landing });
                }
            }
            if sh.moves_left > 0 {
                for &z in s.map.sea_neighbours(sh.zone) {
                    // An army's transports move only as a group (`move_group`).
                    if s.check(&Action::MoveShip { ship: sh.id, to: z }).is_err() {
                        continue;
                    }
                    if sh.kind == ShipKind::Transport {
                        if !s.enemy_fleets_in(z, p) {
                            info.moves.push(ShipMove { to: z, battle: None, sinks: 0 });
                        }
                    } else {
                        info.moves.push(ShipMove { to: z, battle: fleet_battle(s, z, p), sinks: enemy_transports(s, z, p) });
                    }
                }
            }
            info
        })
        .collect()
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HandCard {
    pub territory: Option<TerritoryId>,
    pub kind: cards::CardKind,
    /// The prompted seat owns the card's territory (trading it gives the territory bonus).
    pub owned: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TradeInfo {
    pub sets: Vec<TradeSet>,
    /// A trade is required before anything else.
    pub forced: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TradeSet {
    /// Hand indices, sorted.
    pub cards: [u8; 3],
    /// Armies the set gives (added to the pool).
    pub armies: u32,
    /// Territory that would get the card territory bonus, if any.
    pub bonus_territory: Option<TerritoryId>,
    pub bonus: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PlaceInfo {
    /// Where units may be placed (under city-only recruiting, the cities held).
    pub territories: Vec<TerritoryId>,
    /// Any count from 1 to `max` may be placed at once (`max / away_factor`, rounded down,
    /// on an `away` territory).
    pub max: u32,
    /// City-only recruiting: the cities outside home, where each unit costs `away_factor`
    /// points.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub away: Vec<TerritoryId>,
    #[serde(skip_serializing_if = "is_one")]
    pub away_factor: u32,
}

fn is_one(x: &u32) -> bool {
    *x == 1
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AttackFrom {
    pub from: TerritoryId,
    pub to: Vec<TerritoryId>,
    /// Dice for a single roll: 1 to `max_dice`.
    pub max_dice: u8,
    /// Units that attack (all but one; with marshals, the free garrison).
    pub units: u32,
    /// Garrison battles (`battles.garrison`): the attack opens a battle in rounds (`nap.battle`
    /// then carries the choices); `attack` with any dice and `blitz` are the same action.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub battle: bool,
    /// Garrison battles: per target in `to` (same order), the typed odds of the battle with the
    /// defender's standing joiners (`GameState::preview_garrison_battle`; walls as infantry).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub odds: Vec<crate::napoleonic::MarchOdds>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct OccupyInfo {
    pub from: TerritoryId,
    pub to: TerritoryId,
    pub min: u32,
    pub max: u32,
    /// Unit types: the units that may move in, by type (`occupy_units` picks a mix of
    /// `min..=max` of them).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kinds: Option<engine::Kinds>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FortifyFrom {
    pub from: TerritoryId,
    pub to: Vec<TerritoryId>,
    /// Any count from 1 to `max`.
    pub max: u32,
    /// With marshals: the most per destination (garrison room), parallel to `to`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub maxes: Vec<u32>,
    /// Unit types: the units that may move, by type (`fortify_units`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kinds: Option<engine::Kinds>,
}

/// Armies a set of hand cards would give, and the territory that would get the card bonus.
/// Mirrors `GameState::trade`: cards are removed in descending index order and the bonus goes to
/// the first owned territory among them.
fn set_value(s: &GameState, p: PlayerId, hand: &[Card], set: [u8; 3]) -> (u32, Option<TerritoryId>) {
    let mut sorted = set;
    sorted.sort_unstable();
    let traded: Vec<Card> = sorted.iter().rev().map(|&i| hand[i as usize]).collect();
    let armies = match s.rules.card_bonus {
        CardBonus::Escalating => cards::escalating_value(s.trades),
        CardBonus::Fixed => cards::set_value_fixed([traded[0], traded[1], traded[2]]).unwrap_or(0),
        CardBonus::None => 0,
    };
    let bonus = if s.rules.card_territory_bonus > 0 {
        traded.iter().filter_map(|c| c.territory).find(|&t| s.owner[t as usize] == p)
    } else {
        None
    };
    (armies, bonus)
}

impl Prompt {
    /// The prompt for the current player of `s` (who must be `seat`).
    pub fn new(s: &GameState, seat: PlayerId) -> Prompt {
        let p = seat;
        let hand = &s.hands[p as usize];
        let mut out = Prompt {
            seat,
            current: s.current,
            phase: s.phase.name(),
            turn: s.turn,
            round: s.round,
            pool: if s.phase == Phase::SetupPlace { s.setup_pool[p as usize] } else { s.pool },
            hand: hand
                .iter()
                .map(|c| HandCard {
                    territory: c.territory,
                    kind: c.kind,
                    owned: c.territory.is_some_and(|t| s.owner[t as usize] == p),
                })
                .collect(),
            trade: None,
            place: None,
            attack: Vec::new(),
            occupy: None,
            fortify: Vec::new(),
            build: None,
            ships: Vec::new(),
            can_end: None,
            nap: crate::napoleonic::build(s, p),
            more: Vec::new(),
            groups: Vec::new(),
            treasury: s.rules.treasury.enabled.then(|| s.treasury.get(p as usize).copied().unwrap_or(0)),
            diplomacy: diplomacy_info(s, seat),
        };
        if s.current == p && !matches!(s.phase, Phase::Respond | Phase::AccessEnd) {
            out.more = s
                .legal_actions()
                .into_iter()
                .filter(|a| {
                    matches!(
                        a,
                        Action::MoveGroup { .. }
                            | Action::JoinGroup { .. }
                            | Action::SplitShip { .. }
                            | Action::UnloadGroup { .. }
                            | Action::Embark { .. }
                            | Action::LoadUnits { .. }
                            | Action::Bank
                    )
                })
                .collect();
        }
        if s.phase != Phase::SetupPlace && s.phase != Phase::GameOver {
            out.ships = ship_infos(s, p, s.phase == Phase::Attack);
        }
        if s.phase == Phase::Attack && s.current == p {
            out.groups = group_infos(s, p);
        }
        let owned: Vec<TerritoryId> = s.owned_by(p).collect();
        match s.phase {
            // Battles: `nap.battle` carries the choices; an offer: `diplomacy.respond`.
            // Access ends: `diplomacy.access_end`.
            Phase::GameOver | Phase::Battle | Phase::Join | Phase::Respond | Phase::AccessEnd => {}
            Phase::SetupPlace => {
                out.place = Some(PlaceInfo { territories: owned, max: s.setup_pool[p as usize], away: Vec::new(), away_factor: 1 });
            }
            Phase::Reinforce | Phase::ForcedTrade | Phase::PlaceAfterTrade => {
                let forced = match s.phase {
                    Phase::Reinforce => hand.len() >= s.rules.forced_trade_hand,
                    Phase::ForcedTrade => true,
                    _ => false,
                };
                if s.phase != Phase::PlaceAfterTrade {
                    let sets: Vec<TradeSet> = cards::valid_sets(hand)
                        .into_iter()
                        .map(|set| {
                            let (armies, bonus_territory) = set_value(s, p, hand, set);
                            let bonus = if bonus_territory.is_some() { s.rules.card_territory_bonus } else { 0 };
                            TradeSet { cards: set, armies, bonus_territory, bonus }
                        })
                        .collect();
                    out.trade = Some(TradeInfo { sets, forced });
                }
                if !forced && s.pool > 0 {
                    let sites: Vec<TerritoryId> = owned.iter().copied().filter(|&t| s.place_cap(t) > 0).collect();
                    let away: Vec<TerritoryId> = sites.iter().copied().filter(|&t| s.recruit_factor(p, t) > Some(1)).collect();
                    let away_factor = away.first().and_then(|&t| s.recruit_factor(p, t)).unwrap_or(1);
                    if !sites.is_empty() {
                        out.place = Some(PlaceInfo { territories: sites, max: s.pool, away, away_factor });
                    }
                    out.build = build_info(s, p);
                }
            }
            Phase::Attack => {
                for &from in &owned {
                    let a = s.attack_units(from);
                    if a == 0 {
                        continue;
                    }
                    let to: Vec<TerritoryId> =
                        s.map.neighbours(from).iter().copied().filter(|&t| s.owner[t as usize] != p && !s.attack_blocked(p, t)).collect();
                    if !to.is_empty() {
                        let battle = s.garrison_battles();
                        let odds = if battle {
                            to.iter()
                                .map(|&t| {
                                    let (a, d, dm) = s.preview_garrison_battle(from, t);
                                    let p_win = r4(engine::units::p_win_with(&a, &d, true, &s.combat_with(false, dm)));
                                    crate::napoleonic::MarchOdds { attackers: a, defenders: d, p_win, walls: s.walls(t) }
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        out.attack.push(AttackFrom { from, to, max_dice: a.min(3) as u8, units: a, battle, odds });
                    }
                }
                out.can_end = Some("end_attack");
            }
            Phase::Occupy { from, to, min } => {
                let max = s.occupy_max(from);
                let kinds = s.units_on().then(|| s.movable_kinds(from));
                out.occupy = Some(OccupyInfo { from, to, min: min.min(max), max, kinds });
            }
            Phase::Fortify if s.marshals_on() => {
                // Garrisons fortify one step, up to the destination's garrison room.
                for &from in &owned {
                    let mut to = Vec::new();
                    let mut maxes = Vec::new();
                    for &t in s.map.neighbours(from) {
                        if s.owner[t as usize] == p {
                            let m = s.fortify_max(from, t);
                            if m > 0 {
                                to.push(t);
                                maxes.push(m);
                            }
                        }
                    }
                    if !to.is_empty() {
                        let max = *maxes.iter().max().unwrap();
                        let kinds = s.units_on().then(|| s.attack_kinds(from));
                        out.fortify.push(FortifyFrom { from, to, max, maxes, kinds });
                    }
                }
                out.can_end = Some("end_turn");
            }
            Phase::Fortify => {
                let comp = match s.rules.fortify {
                    FortifyMode::Connected => Some(s.owned_components(p)),
                    FortifyMode::Adjacent => None,
                };
                for &from in &owned {
                    let a = s.armies[from as usize];
                    if a < 2 {
                        continue;
                    }
                    let to: Vec<TerritoryId> = match &comp {
                        None => s.map.neighbours(from).iter().copied().filter(|&t| s.owner[t as usize] == p).collect(),
                        Some(c) => owned.iter().copied().filter(|&t| t != from && c[t as usize] == c[from as usize]).collect(),
                    };
                    if !to.is_empty() {
                        out.fortify.push(FortifyFrom { from, to, max: a - 1, maxes: Vec::new(), kinds: None });
                    }
                }
                out.can_end = Some("end_turn");
            }
        }
        out
    }

    /// Every action this prompt allows, with every count (for tests and scripted players).
    pub fn all_actions(&self) -> Vec<Action> {
        let mut v = Vec::new();
        if let Some(t) = &self.trade {
            v.extend(t.sets.iter().map(|s| Action::TradeCards { cards: s.cards }));
        }
        if let Some(pl) = &self.place {
            for &t in &pl.territories {
                let max = if pl.away.contains(&t) { pl.max / pl.away_factor } else { pl.max };
                v.extend((1..=max).map(|count| Action::Place { territory: t, count }));
            }
        }
        for a in &self.attack {
            for &to in &a.to {
                v.extend((1..=a.max_dice).map(|dice| Action::Attack { from: a.from, to, dice }));
                v.push(Action::Blitz { from: a.from, to });
            }
        }
        if let Some(b) = &self.build {
            for z in &b.zones {
                v.extend(z.kinds.iter().map(|&k| Action::Build { zone: z.zone, ship_kind: k }));
            }
        }
        for sh in &self.ships {
            for l in &sh.load {
                v.extend((1..=l.max).map(|count| Action::Load { ship: sh.ship, from: l.from, count }));
            }
            v.extend(sh.moves.iter().map(|m| Action::MoveShip { ship: sh.ship, to: m.to }));
            v.extend(sh.unload.iter().map(|u| Action::Unload { ship: sh.ship, to: u.to }));
        }
        v.extend(self.more.iter().copied());
        if let Some(d) = &self.diplomacy {
            if let Some(o) = &d.respond {
                v.push(Action::Respond { from: o.answer_to, accept: true });
                v.push(Action::Respond { from: o.answer_to, accept: false });
            }
            if let (Some(c), Some(o)) = (&d.counter, &d.respond) {
                // Every length, and payments of the offer, a quarter, a half and all of the pool.
                let mut pays = vec![0, o.payment, c.max_payment.div_ceil(4), c.max_payment.div_ceil(2), c.max_payment];
                pays.extend([c.max_payment.div_ceil(4).max(o.payment), c.max_payment.div_ceil(2).max(o.payment)]);
                pays.sort_unstable();
                pays.dedup();
                for &deal in &c.deals {
                    for rounds in 1..=c.max_rounds {
                        for &payment in &pays {
                            let a = Action::Counter { from: c.from, deal, rounds, payment };
                            if payment <= c.max_payment && (deal, rounds, payment) != (o.deal, o.rounds, o.payment) && !v.contains(&a) {
                                v.push(a);
                            }
                        }
                    }
                }
            }
            if let Some(e) = &d.access_end {
                v.push(Action::AccessEnd { marshal: e.marshal, stay: false });
                if e.can_stay {
                    v.push(Action::AccessEnd { marshal: e.marshal, stay: true });
                }
            }
            for o in &d.offers {
                for &deal in &o.deals {
                    for payment in [0, o.max_payment.div_ceil(4), o.max_payment] {
                        let a = Action::Offer { to: o.to, deal, rounds: o.default_rounds, payment };
                        if !v.contains(&a) {
                            v.push(a);
                        }
                    }
                }
            }
            v.extend(d.breakable.iter().map(|b| Action::BreakTreaty { with: b.with }));
            v.extend(d.marches_through.iter().copied());
            for st in &d.stays {
                let a = Action::MarchArmy { marshal: st.marshal, to: st.to };
                if !v.contains(&a) {
                    v.push(a);
                }
            }
            if let Some(sub) = &d.subsidy {
                for &to in &sub.targets {
                    for amount in 1..=sub.max {
                        v.push(Action::Subsidy { to, amount });
                    }
                }
            }
        }
        if let Some(o) = &self.occupy {
            v.extend((o.min..=o.max).map(|count| Action::Occupy { count }));
            if let Some(k) = &o.kinds {
                for n in o.min.max(1)..=o.max {
                    v.extend(crate::napoleonic::mixes(k, n).into_iter().map(|units| Action::OccupyUnits { units }));
                }
            }
        }
        for f in &self.fortify {
            for (i, &to) in f.to.iter().enumerate() {
                let max = f.maxes.get(i).copied().unwrap_or(f.max);
                v.extend((1..=max).map(|count| Action::Fortify { from: f.from, to, count }));
                if let Some(k) = &f.kinds {
                    for n in 1..=max {
                        v.extend(crate::napoleonic::mixes(k, n).into_iter().map(|units| Action::FortifyUnits { from: f.from, to, units }));
                    }
                }
            }
        }
        v.extend(self.nap.all_actions(self.pool));
        match self.can_end {
            Some("end_attack") => v.push(Action::EndAttack),
            Some("end_turn") => v.push(Action::EndTurn),
            _ => {}
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::rules::SetupMode;
    use engine::{Map, RngDice, RulesConfig};
    use std::collections::HashSet;
    use std::sync::Arc;

    fn load(name: &str) -> Arc<Map> {
        let path = format!("{}/../../maps/{name}", env!("CARGO_MANIFEST_DIR"));
        Arc::new(Map::load(std::path::Path::new(&path)).unwrap())
    }
    fn map() -> Arc<Map> {
        load("gen-1-42.json")
    }

    /// Our chained-battle DP agrees with the engine's `NavalOdds` for one enemy.
    /// Napoleonic rules (marshals, army battles, unit types, forage) and the Europe scenario:
    /// every action the prompt offers is legal, and every legal action is offered.
    #[test]
    fn napoleonic_prompt_matches_rules() {
        let mut seen = HashSet::new();
        let mut cases: Vec<(Arc<Map>, RulesConfig, u8)> = Vec::new();
        let twin = load("twin-seas.json");
        let mut r = RulesConfig::default();
        r.marshals.enabled = true;
        r.battles.enabled = true;
        r.units.enabled = true;
        r.forage.enabled = true;
        cases.push((twin.clone(), r, 3));
        let europe = load("europe-naval.json");
        let er = RulesConfig::preset("napoleonic-europe").unwrap();
        let seats = europe.scenario(er.scenario.as_deref()).unwrap().seats() as u8;
        cases.push((europe, er, seats));
        for (map, rules, n) in cases {
            let rules = Arc::new(rules);
            for seed in 0..3u64 {
                let mut s = GameState::new(map.clone(), rules.clone(), n, seed * 31 + 7);
                let mut dice = RngDice::for_game(seed);
                let mut rng = engine::Rng::new(seed + 500);
                let mut steps = 0;
                while !s.is_over() && steps < 2500 {
                    let p = Prompt::new(&s, s.actor());
                    let all = p.all_actions();
                    assert!(!all.is_empty(), "no actions in {:?}", s.phase);
                    let set: HashSet<Action> = all.iter().copied().collect();
                    for a in &all {
                        s.check(a).unwrap_or_else(|e| panic!("prompt offered illegal {a:?} in {:?}: {e}", s.phase));
                    }
                    for a in s.legal_actions() {
                        assert!(set.contains(&a), "legal {a:?} missing from the prompt in {:?}", s.phase);
                    }
                    let nap = &p.nap;
                    if !nap.marches.is_empty() {
                        seen.insert("march");
                    }
                    if nap.marches.iter().any(|m| m.to.iter().any(|t| t.odds.is_some())) {
                        seen.insert("march_attack");
                    }
                    if nap.battle.is_some() {
                        seen.insert(if s.phase == Phase::Join { "join" } else { "battle" });
                    }
                    if !nap.level_ups.is_empty() {
                        seen.insert("level_up");
                    }
                    if nap.raise.is_some() {
                        seen.insert("raise");
                    }
                    if p.occupy.as_ref().is_some_and(|o| o.kinds.is_some()) {
                        seen.insert("occupy_units");
                    }
                    if nap.reform.is_some() {
                        seen.insert("reform");
                    }
                    if nap.appease.is_some() {
                        seen.insert("appease");
                    }
                    if !nap.subsidies.is_empty() {
                        seen.insert("subsidy");
                    }
                    if let Some(b) = &nap.battle {
                        assert!((0.0..=1.0).contains(&b.p_win));
                        // Walls standing are part of the defenders (fortresses).
                        assert!(b.defender_kinds[0] >= b.walls);
                    }
                    for m in &nap.marches {
                        for t in m.to.iter().filter_map(|t| t.odds.as_ref().map(|o| (t.to, o))) {
                            assert_eq!(t.1.walls, s.walls(t.0));
                            assert!(t.1.defenders[0] >= t.1.walls);
                            if t.1.walls > 0 {
                                seen.insert("walls");
                            }
                        }
                    }
                    // Prefer the interesting choices so games reach battles.
                    let marches: Vec<Action> = all.iter().copied().filter(|a| matches!(a, Action::MarchArmy { .. })).collect();
                    let pick = if !marches.is_empty() && rng.below(10) < 5 {
                        marches[rng.below(marches.len() as u32) as usize]
                    } else if s.phase == Phase::Join && rng.below(2) == 0 {
                        Action::ContinueBattle
                    } else {
                        all[rng.below(all.len() as u32) as usize]
                    };
                    s.apply(pick, &mut dice, &mut ()).unwrap();
                    steps += 1;
                }
            }
        }
        for k in ["march", "march_attack", "battle", "level_up", "raise", "occupy_units"] {
            assert!(seen.contains(k), "never saw {k}: {seen:?}");
        }
        eprintln!("napoleonic prompt features seen: {seen:?}");
    }

    /// Phase 4 on the Europe scenario: the group fields only offer legal `move_group` /
    /// `unload_group` targets, every group action in `more` is covered by a group, the
    /// treasury shows, and random play that prefers naval actions reaches embarking, group
    /// moves and landings fought as army battles (with `battle.landing` set and no retreat).
    #[test]
    fn phase4_group_fields_match_rules() {
        let europe = load("europe-naval.json");
        let rules = Arc::new(RulesConfig::preset("napoleonic-europe").unwrap());
        let seats = europe.scenario(rules.scenario.as_deref()).unwrap().seats() as u8;
        let mut seen = HashSet::new();
        for seed in 0..6u64 {
            let mut s = GameState::new(europe.clone(), rules.clone(), seats, seed * 13 + 1);
            let mut dice = RngDice::for_game(seed);
            let mut rng = engine::Rng::new(seed + 77);
            let mut steps = 0;
            while !s.is_over() && steps < 4000 {
                let p = Prompt::new(&s, s.actor());
                assert!(p.treasury.is_some());
                for g in &p.groups {
                    for m in &g.moves {
                        s.check(&Action::MoveGroup { ship: g.ships[0], to: m.to }).unwrap();
                    }
                    for u in &g.unload {
                        s.check(&Action::UnloadGroup { ship: g.ships[0], to: u.to }).unwrap();
                        if let Some(l) = &u.landing {
                            assert!((0.0..=1.0).contains(&l.p_win));
                            seen.insert("landing_odds");
                        }
                    }
                }
                for a in &p.more {
                    match *a {
                        Action::MoveGroup { ship, to } => {
                            assert!(p.groups.iter().any(|g| g.ships.contains(&ship) && g.moves.iter().any(|m| m.to == to)));
                            seen.insert("move_group");
                        }
                        Action::UnloadGroup { ship, to } => {
                            assert!(p.groups.iter().any(|g| g.ships.contains(&ship) && g.unload.iter().any(|u| u.to == to)));
                        }
                        Action::Embark { marshal, ship } => {
                            let g = s.group_of(ship);
                            assert!(p.nap.marches.iter().any(|m| m.marshal == marshal && m.embark.iter().any(|x| g.contains(x))),
                                "embark {marshal} onto {ship} not in the marches");
                            seen.insert("embark");
                        }
                        Action::Bank => {
                            seen.insert("bank");
                        }
                        _ => {}
                    }
                }
                if let Some(b) = &p.nap.battle {
                    if b.landing.is_some() {
                        assert!(!b.can_retreat);
                        seen.insert("landing_battle");
                    }
                }
                for m in &p.nap.marches {
                    for &ship in &m.embark {
                        s.check(&Action::Embark { marshal: m.marshal, ship }).unwrap();
                    }
                }
                if p.groups.iter().any(|g| !g.marshals.is_empty()) {
                    seen.insert("army_at_sea");
                }
                let all = p.all_actions();
                let pref = |f: &dyn Fn(&Action) -> bool| -> Vec<Action> { all.iter().copied().filter(|a| f(a)).collect() };
                let unloads = pref(&|a| matches!(a, Action::UnloadGroup { .. } | Action::Unload { .. }));
                let embarks = pref(&|a| matches!(a, Action::Embark { .. }));
                let sails = pref(&|a| matches!(a, Action::MoveGroup { .. }));
                let builds = pref(&|a| matches!(a, Action::Build { ship_kind: ShipKind::Transport, .. }));
                let pick = if !unloads.is_empty() && rng.below(10) < 8 {
                    unloads[rng.below(unloads.len() as u32) as usize]
                } else if !embarks.is_empty() && rng.below(10) < 8 {
                    embarks[rng.below(embarks.len() as u32) as usize]
                } else if !sails.is_empty() && rng.below(10) < 6 {
                    sails[rng.below(sails.len() as u32) as usize]
                } else if !builds.is_empty() && rng.below(10) < 6 {
                    builds[rng.below(builds.len() as u32) as usize]
                } else if s.phase == Phase::Join {
                    Action::ContinueBattle
                } else {
                    all[rng.below(all.len() as u32) as usize]
                };
                s.apply(pick, &mut dice, &mut ()).unwrap();
                steps += 1;
            }
        }
        eprintln!("phase 4 prompt features seen: {seen:?}");
        for k in ["move_group", "embark", "bank", "landing_odds", "landing_battle", "army_at_sea"] {
            assert!(seen.contains(k), "never saw {k}: {seen:?}");
        }
    }

    /// Playtest report: "joined with a marshal from another territory, nothing happened". On
    /// the Europe scenario, every join the prompt offers commits the army: an `army_joined`
    /// event with the units the prompt promised, the army among the attackers, its marches
    /// spent, and the battle started at once when it was the last candidate.
    #[test]
    fn offered_joins_commit_the_army() {
        let europe = load("europe-naval.json");
        let rules = Arc::new(RulesConfig::preset("napoleonic-europe").unwrap());
        let seats = europe.scenario(rules.scenario.as_deref()).unwrap().seats() as u8;
        let (mut joins, mut last) = (0, 0);
        for seed in 0..4u64 {
            let mut s = GameState::new(europe.clone(), rules.clone(), seats, seed * 17 + 3);
            let mut dice = RngDice::for_game(seed);
            let mut rng = engine::Rng::new(seed + 900);
            let mut steps = 0;
            while !s.is_over() && steps < 3000 {
                let p = Prompt::new(&s, s.actor());
                if let Some(b) = p.nap.battle.as_ref().filter(|_| s.phase == Phase::Join) {
                    for j in &b.join {
                        let mut c = s.clone();
                        let mut ev = Vec::new();
                        let rounds = c.battle.as_ref().unwrap().rounds;
                        c.apply(Action::JoinBattle { marshal: j.marshal }, &mut RngDice::for_game(steps), &mut ev).unwrap();
                        assert!(
                            ev.contains(&engine::Event::ArmyJoined { player: s.current, marshal: j.marshal, from: j.territory, to: b.to, count: j.units }),
                            "no army_joined for {j:?}: {ev:?}"
                        );
                        assert_eq!(c.marshals[j.marshal as usize].moves_left, 0);
                        if b.join.len() == 1 {
                            // The last candidate: the fight began (a round fought, or decided).
                            assert!(c.phase != Phase::Join);
                            assert!(c.battle.as_ref().is_none_or(|bt| bt.rounds > rounds && bt.attackers.iter().any(|x| x.0 == j.marshal)));
                            last += 1;
                        } else if c.phase == Phase::Join {
                            assert!(c.battle.as_ref().unwrap().attackers.iter().any(|x| x.0 == j.marshal));
                        } else {
                            // The other candidates shared this army's territory and have no
                            // units left to spare, so the fight began at once.
                            assert!(c.battle.as_ref().is_none_or(|bt| bt.rounds > rounds && bt.attackers.iter().any(|x| x.0 == j.marshal)));
                            last += 1;
                        }
                        joins += 1;
                    }
                }
                let all = p.all_actions();
                let marches: Vec<Action> = all.iter().copied().filter(|a| matches!(a, Action::MarchArmy { .. })).collect();
                let pick = if !marches.is_empty() && rng.below(10) < 6 {
                    marches[rng.below(marches.len() as u32) as usize]
                } else {
                    all[rng.below(all.len() as u32) as usize]
                };
                s.apply(pick, &mut dice, &mut ()).unwrap();
                steps += 1;
            }
        }
        assert!(joins > 0 && last > 0, "no joins offered ({joins}, last {last})");
        eprintln!("checked {joins} offered joins ({last} as the last candidate)");
    }

    #[test]
    fn fleet_odds_match_engine() {
        let o = engine::NavalOdds::new(12, 0.5);
        for a in 1..8 {
            for d in 1..8 {
                let (win, draw) = fleet_battle_outcome(a, d, 0.5);
                let pw: f64 = win.iter().sum();
                assert!((pw - o.p_win(a, d)).abs() < 1e-9, "{a}v{d}: {pw} vs {}", o.p_win(a, d));
                assert!((draw - o.p_draw(a, d)).abs() < 1e-9);
                assert_eq!(win[0], 0.0);
            }
        }
    }

    /// Naval maps: random games that favour ship actions; the prompt equals the rules there too.
    /// Europe with the diplomacy options: the prompt of the acting seat offers exactly the
    /// legal actions, and in the `respond` phase it names the responder and the offer.
    #[test]
    fn diplomacy_prompt_names_the_responder() {
        let map = load("europe-naval.json");
        let n = map.scenario(Some("1805")).unwrap().seats() as u8;
        let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
        r.nations.diplomacy = true;
        r.nations.breakable = true;
        r.nations.subsidies_general = true;
        r.nations.access_stay = true;
        let rules = Arc::new(r);
        let mut s = GameState::new(map, rules, n, 3);
        let mut dice = RngDice::for_game(3);
        let mut rng = engine::Rng::new(7);
        let (mut responds, mut steps, mut counters) = (0, 0, 0);
        while !s.is_over() && s.round < 4 && steps < 3000 {
            let seat = s.actor();
            let p = Prompt::new(&s, seat);
            let d = p.diplomacy.as_ref().expect("diplomacy info");
            // The diplomacy actions (the classic parts of the prompt don't cover Europe's
            // typed raises, marshals and battles).
            let dip = |a: &Action| {
                matches!(
                    a,
                    Action::Offer { .. }
                        | Action::Respond { .. }
                        | Action::Counter { .. }
                        | Action::AccessEnd { .. }
                        | Action::BreakTreaty { .. }
                        | Action::MarchThrough { .. }
                        | Action::Subsidy { .. }
                )
                    || matches!(a, Action::MarchArmy { to, .. } if s.can_stay(s.current, *to))
            };
            // Standing access: every guest listed is a guest, of the right seat.
            for g in d.guests.iter().chain(d.hosted.iter()) {
                assert!(s.is_guest(&s.marshals[g.marshal as usize]));
                assert!(g.owner == seat || g.host == seat);
            }
            // Stay targets are friendly marches in the army's list (no battle), marked `stay`.
            {
                let nap = &p.nap;
                for st in &d.stays {
                    let m = nap.marches.iter().find(|m| m.marshal == st.marshal).expect("stay army in marches");
                    assert!(m.to.iter().any(|t| t.to == st.to && t.stay && !t.attack), "stay {st:?} not a stay march");
                }
                for m in &nap.marches {
                    for t in &m.to {
                        assert_eq!(t.stay, s.can_stay(seat, t.to));
                    }
                }
            }
            let all: Vec<Action> = p.all_actions().into_iter().filter(|a| dip(a)).collect();
            let set: HashSet<Action> = all.iter().copied().collect();
            for a in &all {
                s.check(a).unwrap_or_else(|e| panic!("prompt offered illegal {a:?}: {e}"));
            }
            let legal = s.legal_actions();
            for a in legal.iter().filter(|a| dip(a)) {
                assert!(set.contains(a), "legal {a:?} missing from prompt in {:?}", s.phase);
            }
            if s.phase == Phase::Respond {
                let o = d.respond.as_ref().expect("the offer to answer");
                // A counter is answered by the proposer (the current player) itself.
                if o.counter {
                    assert_eq!((p.seat, p.current, o.from, o.answer_to), (seat, s.current, seat, o.to));
                    counters += 1;
                } else {
                    assert_eq!((p.seat, p.current, o.to, o.from, o.answer_to), (seat, s.current, seat, s.current, s.current));
                    assert_ne!(seat, s.current);
                }
                responds += 1;
            } else {
                assert!(d.respond.is_none());
            }
            // Every other living major is listed once, with the AIs' friendliness rule.
            let majors: Vec<PlayerId> = (0..n).filter(|&q| q != seat && !s.is_minor(q) && s.alive[q as usize]).collect();
            assert_eq!(d.powers.iter().map(|w| w.seat).collect::<Vec<_>>(), majors);
            for w in &d.powers {
                assert!((w.toward_you - ai::util::friendliness(&s, w.seat, seat, None)).abs() < 1e-3);
            }
            // Mostly offers and answers, else anything legal.
            let offer = legal.iter().copied().find(|a| matches!(a, Action::Offer { .. }));
            let a = match offer {
                Some(o) if rng.below(3) == 0 => o,
                _ => legal[rng.below(legal.len() as u32) as usize],
            };
            s.apply(a, &mut dice, &mut ()).unwrap();
            steps += 1;
        }
        assert!(responds > 0);
        let _ = counters;
    }

    #[test]
    fn naval_prompt_matches_rules() {
        let mut seen = HashSet::new();
        let mut checked = 0;
        for (name, rules) in [
            ("twin-seas-naval.json", RulesConfig::default()),
            ("archipelago-8x5-1.json", RulesConfig { setup: SetupMode::DealRegions, ..Default::default() }),
        ] {
            let map = load(name);
            let rules = Arc::new(rules);
            for seed in 0..6u64 {
                let mut s = GameState::new(map.clone(), rules.clone(), 2 + (seed % 3) as u8, seed * 13 + 1);
                let mut dice = RngDice::for_game(seed);
                let mut rng = engine::Rng::new(seed + 100);
                let mut steps = 0;
                while !s.is_over() && steps < 4000 {
                    let p = Prompt::new(&s, s.actor());
                    let all = p.all_actions();
                    assert!(!all.is_empty(), "no actions in {:?}", s.phase);
                    let set: HashSet<Action> = all.iter().copied().collect();
                    for a in &all {
                        s.check(a).unwrap_or_else(|e| panic!("prompt offered illegal {a:?}: {e}"));
                    }
                    for a in s.legal_actions() {
                        assert!(set.contains(&a), "legal {a:?} missing from prompt in {:?}", s.phase);
                    }
                    // Fleet battle odds against the engine itself (Monte Carlo).
                    if checked < 6 {
                        if let Some((sh, m)) = p.ships.iter().find_map(|sh| sh.moves.iter().find(|m| m.battle.is_some()).map(|m| (sh, m))) {
                            let b = m.battle.as_ref().unwrap();
                            let (n, mut wins, mut draws) = (3000, 0, 0);
                            for k in 0..n {
                                let mut c = s.clone();
                                c.apply(Action::MoveShip { ship: sh.ship, to: m.to }, &mut RngDice::for_game(k * 7 + 1), &mut ()).unwrap();
                                let me = c.ships.iter().any(|x| x.zone == m.to && x.owner == s.current && x.kind == ShipKind::Fleet);
                                let them = c.enemy_fleets_in(m.to, s.current);
                                wins += me as u32;
                                draws += (!me && !them) as u32;
                            }
                            let (pw, pd) = (wins as f64 / n as f64, draws as f64 / n as f64);
                            assert!((pw - b.p_win).abs() < 0.035, "{b:?}: simulated win {pw}");
                            assert!((pd - b.p_draw).abs() < 0.035, "{b:?}: simulated draw {pd}");
                            checked += 1;
                        }
                    }
                    for sh in &p.ships {
                        let real = s.ship(sh.ship).unwrap();
                        assert_eq!((real.zone, real.cargo, real.moves_left), (sh.zone, sh.cargo, sh.moves_left));
                        for m in &sh.moves {
                            if m.battle.is_some() {
                                seen.insert("battle");
                            }
                        }
                        if sh.unload.iter().any(|u| u.landing.is_some()) {
                            seen.insert("landing");
                        }
                    }
                    if p.build.is_some() {
                        seen.insert("build");
                    }
                    let naval: Vec<Action> = all
                        .iter()
                        .copied()
                        .filter(|a| matches!(a, Action::Build { .. } | Action::Load { .. } | Action::MoveShip { .. } | Action::Unload { .. }))
                        .collect();
                    let attacks: Vec<Action> = all.iter().copied().filter(|a| matches!(a, Action::Blitz { .. })).collect();
                    let pick = if !naval.is_empty() && rng.below(10) < 6 {
                        naval[rng.below(naval.len() as u32) as usize]
                    } else if !attacks.is_empty() && rng.below(10) < 7 {
                        attacks[rng.below(attacks.len() as u32) as usize]
                    } else {
                        all[rng.below(all.len() as u32) as usize]
                    };
                    let mut ev = Vec::new();
                    s.apply(pick, &mut dice, &mut ev).unwrap();
                    for e in &ev {
                        match e {
                            engine::Event::Landed { .. } => seen.insert("landed"),
                            engine::Event::NavalBattle { .. } => seen.insert("naval_battle"),
                            _ => false,
                        };
                    }
                    steps += 1;
                }
            }
        }
        assert!(checked > 0, "no fleet battle odds checked");
        for k in ["build", "battle", "landing", "landed", "naval_battle"] {
            assert!(seen.contains(k), "never saw {k}: {seen:?}");
        }
    }

    /// Over many random games: every action the prompt offers passes `check`, and every
    /// canonical legal action is among them (so the prompt never hides a legal choice).
    #[test]
    fn prompt_matches_rules() {
        let map = map();
        for (g, rules) in [
            RulesConfig::default(),
            RulesConfig { setup: SetupMode::DealAndPlace, card_bonus: CardBonus::Fixed, fortify: FortifyMode::Adjacent, ..Default::default() },
        ]
        .into_iter()
        .enumerate()
        {
            let rules = Arc::new(rules);
            for seed in 0..6u64 {
                let mut s = GameState::new(map.clone(), rules.clone(), 3 + (seed % 3) as u8, seed * 7 + g as u64);
                let mut dice = RngDice::for_game(seed);
                let mut rng = engine::Rng::new(seed);
                let mut steps = 0;
                while !s.is_over() && steps < 3000 {
                    let p = Prompt::new(&s, s.actor());
                    let all = p.all_actions();
                    assert!(!all.is_empty(), "no actions in {:?}", s.phase);
                    let set: HashSet<Action> = all.iter().copied().collect();
                    for a in &all {
                        s.check(a).unwrap_or_else(|e| panic!("prompt offered illegal {a:?}: {e}"));
                    }
                    for a in s.legal_actions() {
                        assert!(set.contains(&a), "legal {a:?} missing from prompt in {:?}", s.phase);
                    }
                    // Prefer attacks so games progress and cards get drawn.
                    let pick = if p.phase == "attack" && rng.below(10) < 8 && all.len() > 1 {
                        all[rng.below(all.len() as u32 - 1) as usize]
                    } else {
                        all[rng.below(all.len() as u32) as usize]
                    };
                    s.apply(pick, &mut dice, &mut ()).unwrap();
                    steps += 1;
                }
            }
        }
    }
}
