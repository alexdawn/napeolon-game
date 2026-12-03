//! What the UI needs to let a human choose any legal action: the engine's `legal_actions` only
//! lists representative counts (1/all, min/mid/max), so the prompt gives ranges instead.

use engine::cards::{self, Card, CardBonus};
use engine::rules::FortifyMode;
use engine::politics::TreatyKind;
use engine::{Action, BattleOdds, GameState, MarshalId, Phase, PlayerId, SeaId, ShipId, ShipKind, TerritoryId};
use serde::Serialize;
use std::sync::OnceLock;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Prompt {
    /// The seat asked to act: the current player, or in `respond` the responder to an offer
    /// (`GameState::actor`). A hot-seat UI shows a hand-over screen when it changes.
    pub seat: PlayerId,
    /// The seat whose turn it is (differs from `seat` only in `respond`).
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
    /// Ship groups and the treasury (phase 4): the legal `move_group`, `join_group`,
    /// `split_ship`, `unload_group`, `embark`, `load_units` and `bank` actions, as action
    /// objects.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Action>,
    /// Diplomacy (Europe: offers, treaties, subsidies, unrest), when any of those rules is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diplomacy: Option<DiplomacyInfo>,
}

/// What a diplomacy screen needs (diplomacy round; `docs/europe.md`, "Diplomacy").
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DiplomacyInfo {
    /// `respond`: the offer waiting for the prompted seat's answer (`respond {from, accept}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub respond: Option<OfferInfo>,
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

fn diplomacy_info(s: &GameState, p: PlayerId) -> Option<DiplomacyInfo> {
    let rn = &s.rules.nations;
    if s.scenario.is_none() || !(rn.diplomacy || rn.breakable || rn.treaties || rn.subsidies || rn.subsidies_general || rn.passive_unrest) {
        return None;
    }
    let mine = s.current == p && s.phase != Phase::Respond;
    let respond = (s.phase == Phase::Respond).then(|| s.pending_offer()).flatten().filter(|o| o.to == p).map(|o| OfferInfo {
        from: o.from,
        to: o.to,
        deal: o.deal,
        rounds: o.rounds,
        payment: o.payment,
        until: s.round.max(1) + o.rounds,
    });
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
        treaties,
        offers,
        breakable,
        access,
        trade_income: if rn.diplomacy { rn.trade_income * s.trade_partners(p) } else { 0 },
        subsidy,
        unrest: threshold.map(|threshold| UnrestInfo { level, threshold }),
        marches_through,
        stays,
        guests,
        hosted,
    })
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BuildInfo {
    /// Reinforcement points per ship.
    pub fleet_cost: u32,
    pub transport_cost: u32,
    pub zones: Vec<BuildZone>,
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
    pub cargo: u32,
    /// Transport capacity (0 for fleets).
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
}

fn battle_odds() -> &'static BattleOdds {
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
    let fleets = |q: PlayerId| s.ships.iter().filter(|sh| sh.zone == z && sh.owner == q && sh.kind == ShipKind::Fleet).count() as u32;
    let enemies: Vec<u32> = (0..s.num_players).filter(|&q| q != p).map(fleets).filter(|&d| d > 0).collect();
    if enemies.is_empty() {
        return None;
    }
    let a0 = fleets(p) + 1;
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
                [ShipKind::Fleet, ShipKind::Transport].into_iter().filter(|&k| s.pool >= f * s.ship_cost(k)).collect();
            (!kinds.is_empty()).then(|| BuildZone { zone: z, kinds, cost_factor: f, sinks: enemy_transports(s, z, p) })
        })
        .collect();
    (!zones.is_empty()).then(|| BuildInfo {
        fleet_cost: s.ship_cost(ShipKind::Fleet),
        transport_cost: s.ship_cost(ShipKind::Transport),
        zones,
    })
}

/// The seat's ships; with `options`, what each can do now (mirrors `GameState::check`).
fn ship_infos(s: &GameState, p: PlayerId, options: bool) -> Vec<ShipInfo> {
    let cap = s.rules.naval.transport_capacity;
    s.ships
        .iter()
        .filter(|sh| sh.owner == p)
        .map(|sh| {
            let transport = sh.kind == ShipKind::Transport;
            let mut info = ShipInfo {
                ship: sh.id,
                kind: sh.kind,
                zone: sh.zone,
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
                    let landing = (s.owner[t as usize] != p).then(|| {
                        let d = s.armies[t as usize];
                        let o = battle_odds();
                        Landing {
                            attackers: sh.cargo,
                            defenders: d,
                            p_win: r4(o.p_win(sh.cargo, d)),
                            expected_left: r4(o.expected_survivors(sh.cargo, d).0),
                        }
                    });
                    info.unload.push(UnloadTo { to: t, landing });
                }
            }
            if sh.moves_left > 0 {
                for &z in s.map.sea_neighbours(sh.zone) {
                    if transport {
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
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct OccupyInfo {
    pub from: TerritoryId,
    pub to: TerritoryId,
    pub min: u32,
    pub max: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FortifyFrom {
    pub from: TerritoryId,
    pub to: Vec<TerritoryId>,
    /// Any count from 1 to `max`.
    pub max: u32,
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
            more: Vec::new(),
            diplomacy: diplomacy_info(s, seat),
        };
        if s.current == p && s.phase != Phase::Respond {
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
        let owned: Vec<TerritoryId> = s.owned_by(p).collect();
        match s.phase {
            // Battle: the marshal rulesets aren't offered in human play yet (parse_rules rejects them).
            Phase::GameOver | Phase::Battle | Phase::Join | Phase::Respond => {}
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
                    let a = s.armies[from as usize];
                    if a < 2 {
                        continue;
                    }
                    let to: Vec<TerritoryId> =
                        s.map.neighbours(from).iter().copied().filter(|&t| s.owner[t as usize] != p && !s.at_peace(p, s.owner[t as usize])).collect();
                    if !to.is_empty() {
                        out.attack.push(AttackFrom { from, to, max_dice: (a - 1).min(3) as u8 });
                    }
                }
                out.can_end = Some("end_attack");
            }
            Phase::Occupy { from, to, min } => {
                out.occupy = Some(OccupyInfo { from, to, min, max: s.armies[from as usize] - 1 });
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
                        out.fortify.push(FortifyFrom { from, to, max: a - 1 });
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
                v.push(Action::Respond { from: o.from, accept: true });
                v.push(Action::Respond { from: o.from, accept: false });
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
        }
        for f in &self.fortify {
            for &to in &f.to {
                v.extend((1..=f.max).map(|count| Action::Fortify { from: f.from, to, count }));
            }
        }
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
        let (mut responds, mut steps) = (0, 0);
        while !s.is_over() && s.round < 4 && steps < 3000 {
            let seat = s.actor();
            let p = Prompt::new(&s, seat);
            let d = p.diplomacy.as_ref().expect("diplomacy info");
            // The diplomacy actions (the classic parts of the prompt don't cover Europe's
            // typed raises, marshals and battles).
            let dip = |a: &Action| {
                matches!(a, Action::Offer { .. } | Action::Respond { .. } | Action::BreakTreaty { .. } | Action::MarchThrough { .. } | Action::Subsidy { .. })
                    || matches!(a, Action::MarchArmy { to, .. } if s.can_stay(s.current, *to))
            };
            // Standing access: every guest listed is a guest, of the right seat.
            for g in d.guests.iter().chain(d.hosted.iter()) {
                assert!(s.is_guest(&s.marshals[g.marshal as usize]));
                assert!(g.owner == seat || g.host == seat);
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
                assert_eq!((p.seat, p.current, o.to, o.from), (seat, s.current, seat, s.current));
                assert_ne!(seat, s.current);
                responds += 1;
            } else {
                assert!(d.respond.is_none());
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
                    let p = Prompt::new(&s, s.current);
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
                    let p = Prompt::new(&s, s.current);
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
