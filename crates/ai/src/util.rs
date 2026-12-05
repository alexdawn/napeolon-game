//! Small board-analysis helpers shared by the heuristic agents.

use engine::cards::{self, CardBonus};
use engine::{Action, GameState, PlayerId, TerritoryId};

/// Total armies of other players adjacent to `t`.
/// Units next to `t` that could attack it: on neighbours held by others, except powers the
/// holder is safe from (a treaty through the next round, `GameState::safe_from`).
pub fn threat(s: &GameState, t: TerritoryId) -> u32 {
    let me = s.owner[t as usize];
    s.map
        .neighbours(t)
        .iter()
        .filter(|&&n| s.owner[n as usize] != me && !s.safe_from(me, s.owner[n as usize]))
        .map(|&n| s.armies[n as usize])
        .sum()
}

/// Does `t` border a territory of a power its holder isn't safe from (a front)?
pub fn is_border(s: &GameState, t: TerritoryId) -> bool {
    let me = s.owner[t as usize];
    s.map.neighbours(t).iter().any(|&n| s.owner[n as usize] != me && !s.safe_from(me, s.owner[n as usize]))
}

/// Fraction of region `r` owned by `p`.
pub fn region_share(s: &GameState, p: PlayerId, r: u16) -> f64 {
    let m = s.map.region_members(r);
    m.iter().filter(|&&t| s.owner[t as usize] == p).count() as f64 / m.len() as f64
}

/// The most valuable trade in the current hand, if any. Trades from `legal` are scored by
/// armies gained plus the territory bonus.
pub fn best_trade(s: &GameState, legal: &[Action]) -> Option<Action> {
    let p = s.current;
    let hand = &s.hands[p as usize];
    legal
        .iter()
        .filter_map(|a| match a {
            Action::TradeCards { cards: idx } => {
                let set = [hand[idx[0] as usize], hand[idx[1] as usize], hand[idx[2] as usize]];
                let owned_bonus = set
                    .iter()
                    .filter_map(|c| c.territory)
                    .any(|t| s.owner[t as usize] == p) as u32;
                let fixed = cards::set_value_fixed(set).unwrap_or(0);
                Some((fixed * 10 + owned_bonus, *a))
            }
            _ => None,
        })
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}

pub fn fmt_action(s: &GameState, a: &Action) -> String {
    let n = |t: &TerritoryId| s.map.territory_name(*t).to_string();
    match a {
        Action::Place { territory, count } => format!("place {count} on {}", n(territory)),
        Action::TradeCards { .. } => "trade cards".into(),
        Action::Attack { from, to, dice } => format!("attack {} from {} ({dice} dice)", n(to), n(from)),
        Action::Blitz { from, to } => format!("blitz {} from {}", n(to), n(from)),
        Action::EndAttack => "end attack".into(),
        Action::Occupy { count } => format!("occupy with {count}"),
        Action::Fortify { from, to, count } => format!("fortify {count} {} -> {}", n(from), n(to)),
        Action::EndTurn => "end turn".into(),
        Action::Build { zone, ship_kind } => {
            let k = match ship_kind {
                engine::ShipKind::Fleet => "fleet",
                engine::ShipKind::Transport => "transport",
            };
            format!("build {k} in {}", s.map.sea_name(*zone))
        }
        Action::Load { ship, from, count } => format!("load {count} from {} onto ship {ship}", n(from)),
        Action::MoveShip { ship, to } => format!("move ship {ship} to {}", s.map.sea_name(*to)),
        Action::Unload { ship, to } => format!("unload ship {ship} on {}", n(to)),
        Action::MarchArmy { marshal, to } => format!("march army {marshal} to {}", n(to)),
        Action::LevelUp { marshal, skill } => format!("level marshal {marshal} in {skill:?}"),
        Action::ContinueBattle => "continue the battle".into(),
        Action::JoinBattle { marshal } => format!("army {marshal} joins the battle"),
        Action::RetreatBattle => "retreat from the battle".into(),
        Action::Raise { territory, unit, count } => format!("raise {count} {unit:?} on {}", n(territory)),
        Action::OccupyUnits { units } => format!("occupy with {}", fmt_kinds(units)),
        Action::FortifyUnits { from, to, units } => format!("fortify {} {} -> {}", fmt_kinds(units), n(from), n(to)),
        Action::Reform => "reform".into(),
        Action::Appease { amount } => format!("appease {amount}"),
        Action::Subsidy { to, amount } => format!("subsidy {amount} to seat {to}"),
        Action::LoadUnits { ship, from, units } => format!("load {} from {} onto ship {ship}", fmt_kinds(units), n(from)),
        Action::Embark { marshal, ship } => format!("embark army {marshal} onto ship {ship}'s group"),
        Action::MoveGroup { ship, to } => format!("move ship {ship}'s group to {}", s.map.sea_name(*to)),
        Action::JoinGroup { ship, into } => format!("ship {ship}'s group joins ship {into}'s"),
        Action::SplitShip { ship } => format!("ship {ship} leaves its group"),
        Action::UnloadGroup { ship, to } => format!("unload ship {ship}'s group on {}", n(to)),
        Action::Bank => "bank the rest of the pool".into(),
        Action::Offer { to, deal, rounds, payment } => {
            let pay = if *payment > 0 { format!(" with {payment} points") } else { String::new() };
            format!("offer seat {to} {} for {rounds} rounds{pay}", deal.name())
        }
        Action::Respond { from, accept } => format!("{} seat {from}'s offer", if *accept { "accept" } else { "reject" }),
        Action::BreakTreaty { with } => format!("break the treaties with seat {with}"),
        Action::MarchThrough { marshal, via, to } => format!("march army {marshal} through {} to {}", n(via), n(to)),
        Action::Counter { from, deal, rounds, payment } => {
            let pay = if *payment > 0 { format!(" for {payment} points") } else { String::new() };
            format!("counter seat {from}'s offer: {} for {rounds} rounds{pay}", deal.name())
        }
        Action::AccessEnd { marshal, stay } => format!("army {marshal} {}", if *stay { "stays regardless" } else { "leaves" }),
    }
}

/// A typed composition as `8i 2c 2a` (types with none left out).
pub fn fmt_kinds(k: &engine::Kinds) -> String {
    let parts: Vec<String> =
        k.iter().zip(["i", "c", "a"]).filter(|(n, _)| **n > 0).map(|(n, l)| format!("{n}{l}")).collect();
    if parts.is_empty() { "0".into() } else { parts.join(" ") }
}

/// Armies `p`'s hand is expected to be worth: a third of a set's value per card. The set value
/// is the next escalating value, or under fixed values the best set in hand (7 without one).
pub fn hand_armies(s: &GameState, p: PlayerId) -> f64 {
    let hand = &s.hands[p as usize];
    if hand.is_empty() {
        return 0.0;
    }
    let value = match s.rules.card_bonus {
        CardBonus::Escalating => cards::escalating_value(s.trades),
        CardBonus::Fixed => cards::valid_sets(hand)
            .iter()
            .filter_map(|i| cards::set_value_fixed([hand[i[0] as usize], hand[i[1] as usize], hand[i[2] as usize]]))
            .max()
            .unwrap_or(7),
        CardBonus::None => 0,
    };
    hand.len() as f64 * value as f64 / 3.0
}

/// The heuristic agents' unrest rule (scenarios, `scenario_rules.unrest`): pay exactly what
/// brings unrest below the revolt threshold before the turn ends, when the pool covers it and a revolt
/// could happen (a home territory without a marshal). A revolt costs a territory and its
/// garrison, far more than the point or two a turn this costs; if the pool can't cover it,
/// the revolt comes anyway (it resets unrest to 0), so nothing is paid.
pub fn appease_action(s: &GameState, legal: &[Action]) -> Option<Action> {
    let p = s.current;
    let need = s.appease_needed(p);
    if need == 0 || s.revolt_candidates(p).is_empty() {
        return None;
    }
    let a = Action::Appease { amount: need };
    legal.contains(&a).then_some(a)
}

/// Rounds of income a reform is expected to pay back over, at most (`reform_action`).
pub const REFORM_HORIZON: u32 = 10;

/// The heuristic agents' reform rule (scenarios): reform as soon as it's legal and pays back,
/// i.e. the penalty times the rounds left (at most `REFORM_HORIZON`) times the success
/// chance (`scenario_rules.reform_success`) exceeds the cost.
pub fn reform_action(s: &GameState, legal: &[Action]) -> Option<Action> {
    if !legal.contains(&Action::Reform) {
        return None;
    }
    let r = s.reform_open(s.current)?;
    let left = (s.rules.max_rounds + 1).saturating_sub(s.round).min(REFORM_HORIZON);
    let p = s.rules.scenario_rules.reform_success.clamp(0.0, 1.0);
    // A reform after defeat also raises militia at once.
    (((r.penalty * left) as f64 + s.reform_militia(s.current) as f64) * p > r.cost as f64).then_some(Action::Reform)
}

/// The heuristic agents' scenario moves in the reinforce phase, in order: appease unrest,
/// reform, pay a subsidy (`subsidy_action`), make an offer (`diplomacy::propose_action`), and
/// garrison territories about to rise (`uprising_garrison_action`). `att`: the seat's public
/// attitudes, if it plays by them; `humans`: the human seats (`ActContext::humans`).
pub fn scenario_action(s: &GameState, legal: &[Action], att: Option<&crate::attitudes::AttitudeView>, humans: u32) -> Option<Action> {
    crate::diplomacy::interlude_action(s, legal, att, humans)
        .or_else(|| appease_action(s, legal))
        .or_else(|| reform_action(s, legal))
        .or_else(|| subsidy_action(s, legal, att))
        .or_else(|| crate::diplomacy::propose_action(s, legal, att, humans))
        .or_else(|| uprising_garrison_action(s, legal))
        .or_else(|| bank_action(s, legal))
}

/// Treasury (`treasury.enabled`): bank the rest of the pool when saving pays.
/// - **Saving for a reform** the pool can't pay yet but next turn's will (and that is worth
///   making by `reform_action`'s rule), unless the capital is threatened.
/// - **Nowhere to put the units:** with marshals, every territory's muster room is full (the
///   units would be lost).
pub fn bank_action(s: &GameState, legal: &[Action]) -> Option<Action> {
    if !legal.contains(&Action::Bank) {
        return None;
    }
    let p = s.current;
    if let Some(r) = s.reform_open(p) {
        let left = (s.rules.max_rounds + 1).saturating_sub(s.round + 1).min(REFORM_HORIZON);
        let chance = s.rules.scenario_rules.reform_success.clamp(0.0, 1.0);
        let worth = ((r.penalty * left) as f64 + s.reform_militia(p) as f64) * chance > r.cost as f64;
        let safe = s.capital_of(p).is_none_or(|c| s.owner[c as usize] != p || threat(s, c) <= s.armies[c as usize]);
        if worth && safe && s.pool < r.cost && s.pool + s.reinforcement(p) >= r.cost {
            return Some(Action::Bank);
        }
    }
    if s.marshals_on() && s.owned_by(p).all(|t| s.place_cap(t) == 0 || s.muster_room(t) == 0) {
        return Some(Action::Bank);
    }
    None
}

/// The leading major power: the most VP (victory cities; 0 for all without them), then the
/// highest income, then the most armies (ties to the lower seat). VP first since the balance
/// round: by income the leader was usually an edge power, so subsidies fed Russia.
pub fn leader(s: &GameState) -> Option<PlayerId> {
    s.leader()
}

/// How friendly `p` is toward `q`: its attitude β if it plays by attitudes, else the
/// scenario's historical relation when `nations.relations` is historical, else 0; less
/// `break_beta` for each treaty `q` broke (`nations.breakable`; the attitude tracker applies
/// that to β itself).
pub fn friendliness(s: &GameState, p: PlayerId, q: PlayerId, att: Option<&crate::attitudes::AttitudeView>) -> f64 {
    if let Some(v) = att.filter(|v| v.active.get(p as usize).copied().unwrap_or(false)) {
        return v.beta[p as usize * v.n + q as usize];
    }
    let base = match s.politics() {
        Some(pol) if s.rules.nations.relations == engine::politics::Relations::Historical => pol.relation(p, q),
        _ => 0.0,
    };
    base - s.betrayal_penalty(q) - s.grievance(p, q)
}

/// Land borders between `p` and `q` (territory pairs).
pub fn border_pairs(s: &GameState, p: PlayerId, q: PlayerId) -> usize {
    s.owned_by(p).map(|t| s.map.neighbours(t).iter().filter(|&&m| s.owner[m as usize] == q).count()).sum()
}

/// The heuristic agents' subsidy rule: see `crate::diplomacy::subsidy_action`.
pub use crate::diplomacy::subsidy_action;

/// Garrisoning against uprisings (`nations.uprisings`): place one unit on the own territory
/// most likely to rise and fall (its garrison no larger than the partisans), if its chance
/// is at least 10%. One unit per call; the agent asks again with the rest of the pool.
pub fn uprising_garrison_action(s: &GameState, legal: &[Action]) -> Option<Action> {
    if !s.uprisings_on() || s.pool == 0 {
        return None;
    }
    let pol = s.politics()?;
    let p = s.current;
    let t = s
        .owned_by(p)
        .filter_map(|t| {
            let r = pol.resistance[t as usize].as_ref()?;
            let c = s.uprising_chance(t);
            (c >= 0.1 && s.armies[t as usize] <= r.armies).then_some((t, c))
        })
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap().then(b.0.cmp(&a.0)))?
        .0;
    let a = Action::Place { territory: t, count: 1 };
    legal.contains(&a).then_some(a)
}

/// Liberation (`nations.uprisings`): walking into rebels who side with the mover costs
/// nothing and gains the territory and partisans, so take it first. Prefers a garrison
/// attack (nothing moves), then a march, then a landing.
pub fn liberate_action(s: &GameState, legal: &[Action]) -> Option<Action> {
    if !s.uprisings_on() {
        return None;
    }
    let rank = |a: &Action| match a {
        Action::Blitz { .. } => 0,
        Action::Attack { .. } => 1,
        Action::MarchArmy { .. } => 2,
        _ => 3,
    };
    legal.iter().filter(|a| s.liberation_target(a).is_some()).min_by_key(|a| rank(a)).copied()
}

#[cfg(test)]
mod nations_tests {
    //! The heuristic agents' rules for the phase 5b nation mechanics.
    use super::*;
    use engine::rules::RulesConfig;
    use engine::{Map, Phase, RngDice};
    use std::sync::Arc;

    fn game(f: impl Fn(&mut RulesConfig)) -> GameState {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
        let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
        let n = map.scenario(None).unwrap().seats() as u8;
        let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
        // The tests switch the nation mechanics on one by one (the preset has them all on).
        r.nations = Default::default();
        f(&mut r);
        GameState::new(map, Arc::new(r), n, 1)
    }

    fn tid(s: &GameState, name: &str) -> TerritoryId {
        s.map.territory_ids().find(|&t| s.map.territory_name(t) == name).unwrap()
    }

    fn seat(s: &GameState, name: &str) -> PlayerId {
        s.scenario.as_ref().unwrap().def.nations.iter().position(|n| n.name == name).unwrap() as PlayerId
    }

    fn give(s: &mut GameState, name: &str, p: PlayerId, armies: u32) {
        let t = tid(s, name);
        let old = s.owner[t as usize];
        s.territory_count[old as usize] -= 1;
        s.territory_count[p as usize] += 1;
        s.owner[t as usize] = p;
        for m in s.marshals.iter_mut().filter(|m| m.territory == Some(t)) {
            m.territory = None;
            m.set_kinds(&[0; 3]);
        }
        s.armies[t as usize] = armies;
        if !s.cavalry.is_empty() {
            s.cavalry[t as usize] = 0;
            s.artillery[t as usize] = 0;
        }
        s.alive[p as usize] = true;
    }

    /// Plays to `p`'s reinforce phase, ending every other turn at once.
    fn to_turn_of(s: &mut GameState, p: PlayerId) {
        let mut dice = RngDice::for_game(1);
        while !(s.current == p && s.phase == Phase::Reinforce) {
            let legal = s.legal_actions();
            let a = legal
                .iter()
                .copied()
                .find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool))
                .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
                .unwrap_or(legal[0]);
            s.apply(a, &mut dice, &mut ()).unwrap();
        }
    }

    #[test]
    fn liberation_comes_first_and_only_with_uprisings() {
        for on in [false, true] {
            let mut s = game(|r| r.nations.uprisings = on);
            let (spain, guer) = (seat(&s, "Spain"), seat(&s, "Guerrillas"));
            give(&mut s, "New Castile", guer, 3);
            to_turn_of(&mut s, spain);
            let pool = s.pool;
            s.apply(Action::Place { territory: tid(&s, "Andalusia"), count: pool }, &mut RngDice::for_game(1), &mut ()).unwrap();
            let legal = s.legal_actions();
            let a = liberate_action(&s, &legal);
            assert_eq!(a.is_some(), on);
            if let Some(a) = a {
                assert_eq!(s.liberation_target(&a), Some(tid(&s, "New Castile")));
            }
        }
    }

    #[test]
    fn garrisons_go_where_an_uprising_would_take_the_territory() {
        let mut s = game(|r| r.nations.uprisings = true);
        let (britain, spain, france) = (seat(&s, "Britain"), seat(&s, "Spain"), seat(&s, "France"));
        // France holds New Castile with 1 against 2 partisans, Spain next door: 0.3.
        give(&mut s, "New Castile", france, 1);
        let _ = (britain, spain);
        s.pool = 4;
        let legal = s.legal_actions();
        assert_eq!(uprising_garrison_action(&s, &legal), Some(Action::Place { territory: tid(&s, "New Castile"), count: 1 }));
        let nc = tid(&s, "New Castile");
        s.armies[nc as usize] = 3;
        let legal = s.legal_actions();
        assert_eq!(uprising_garrison_action(&s, &legal), None, "garrison larger than the partisans");
    }

    #[test]
    fn britain_subsidises_a_friendly_power_on_the_leaders_border() {
        let mut s = game(|r| r.nations.subsidies = true);
        let (britain, france) = (seat(&s, "Britain"), seat(&s, "France"));
        to_turn_of(&mut s, britain);
        assert_eq!(leader(&s), Some(france));
        let legal = s.legal_actions();
        let a = subsidy_action(&s, &legal, None).expect("a subsidy");
        let Action::Subsidy { to, amount } = a else { unreachable!() };
        assert!(border_pairs(&s, to, france) > 0 && to != britain && to != france);
        assert_eq!(amount, s.subsidy_room(britain).div_ceil(2));
        // Historical relations: Britain's friends (Austria, Russia) come first.
        let mut h = game(|r| {
            r.nations.subsidies = true;
            r.nations.relations = engine::politics::Relations::Historical;
        });
        to_turn_of(&mut h, britain);
        let legal = h.legal_actions();
        let Some(Action::Subsidy { to, .. }) = subsidy_action(&h, &legal, None) else { panic!() };
        assert!([seat(&h, "Austria"), seat(&h, "Russia")].contains(&to), "{to}");
        // Off: nothing.
        let mut o = game(|_| {});
        to_turn_of(&mut o, britain);
        assert_eq!(subsidy_action(&o, &o.legal_actions(), None), None);
    }

    #[test]
    fn rebels_spare_their_sympathy_nation() {
        let mut s = game(|r| r.nations.uprisings = true);
        let (guer, france) = (seat(&s, "Guerrillas"), seat(&s, "France"));
        give(&mut s, "New Castile", guer, 3);
        give(&mut s, "Aragon and Catalonia", france, 1);
        assert!(s.rebels_spare(guer, tid(&s, "Andalusia")));
        assert!(!s.rebels_spare(guer, tid(&s, "Aragon and Catalonia")));
    }
}

/// City-only recruiting (`scenario_rules.city_recruiting`): an agent's placement aimed at a
/// territory where it can't recruit goes to its nearest recruiting city instead
/// (`GameState::nearest_recruit_site`), with the count cut to what the pool buys there. If
/// that is still not legal, the first legal placement (or `legal[0]`). Other actions, and
/// every action without city-only recruiting, pass unchanged.
pub fn legalize_placement(s: &GameState, a: Action, legal: &[Action]) -> Action {
    if !s.city_recruiting() || s.check(&a).is_ok() {
        return a;
    }
    let p = s.current;
    let fixed = match a {
        Action::Place { territory, count } => s.nearest_recruit_site(p, territory).and_then(|t| {
            let cap = s.place_cap(t);
            (cap > 0).then(|| Action::Place { territory: t, count: count.clamp(1, cap) })
        }),
        Action::Raise { territory, unit, .. } => s
            .nearest_recruit_site(p, territory)
            .map(|t| Action::Raise { territory: t, unit, count: 1 })
            .filter(|r| s.check(r).is_ok())
            .or_else(|| s.nearest_recruit_site(p, territory).map(|t| Action::Place { territory: t, count: s.place_cap(t).max(1) })),
        _ => None,
    };
    match fixed {
        Some(f) if s.check(&f).is_ok() => f,
        _ => legal
            .iter()
            .copied()
            .filter(|x| matches!(x, Action::Place { .. }))
            .max_by_key(|x| if let Action::Place { count, .. } = x { *count } else { 0 })
            .or_else(|| legal.iter().copied().find(|x| !matches!(x, Action::Place { .. } | Action::Raise { .. })))
            .unwrap_or(legal[0]),
    }
}
