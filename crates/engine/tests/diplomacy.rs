//! Rule options of the diplomacy round (`docs/europe.md`, "Diplomacy"): general subsidies,
//! unrest for passivity, breakable treaties, offers with a response phase, trade, military
//! access and marches through it.

use engine::politics::TreatyKind;
use engine::rules::RulesConfig;
use engine::*;
use std::sync::Arc;

fn europe() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

/// The preset with the nation options off, then `f`.
fn game_with(f: impl Fn(&mut RulesConfig)) -> GameState {
    let map = europe();
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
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

/// Play to `p`'s reinforce phase, ending every other turn at once.
fn to_turn_of(s: &mut GameState, p: PlayerId) {
    let mut dice = RngDice::for_game(1);
    while !(s.current == p && s.phase == Phase::Reinforce) {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Respond { accept: false, .. }))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::Bank)))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool)))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        s.apply(a, &mut dice, &mut ()).unwrap();
    }
}

fn diplomacy() -> GameState {
    game_with(|r| {
        r.nations.diplomacy = true;
        r.nations.treaties = true;
        r.nations.breakable = true;
        r.nations.uprisings = true;
    })
}

#[test]
fn general_subsidies_let_any_major_pay_up_to_its_pool() {
    let mut s = game_with(|r| r.nations.subsidies_general = true);
    let (france, austria) = (seat(&s, "France"), seat(&s, "Austria"));
    assert_eq!(s.current, france);
    assert_eq!(s.subsidy_room(france), s.pool);
    let all = s.pool;
    let mut ev = Vec::new();
    s.apply(Action::Subsidy { to: austria, amount: all }, &mut RngDice::for_game(1), &mut ev).unwrap();
    assert!(ev.contains(&Event::Subsidy { player: france, to: austria, amount: all }));
    assert_eq!(s.pool, 0);
    // Without the rule France (not a subsidiser) can't pay.
    let off = game_with(|r| r.nations.subsidies = true);
    assert_eq!(off.subsidy_room(france), 0);
}

#[test]
fn an_offer_puts_the_responder_in_charge_until_it_answers() {
    let mut s = diplomacy();
    let (france, britain) = (seat(&s, "France"), seat(&s, "Britain"));
    assert_eq!((s.current, s.phase), (france, Phase::Reinforce));
    let pool = s.pool;
    let offer = Action::Offer { to: britain, deal: TreatyKind::Trade, rounds: 3, payment: 2 };
    assert!(s.legal_actions().iter().any(|a| matches!(a, Action::Offer { to, deal: TreatyKind::Trade, .. } if *to == britain)));
    let mut ev = Vec::new();
    s.apply(offer, &mut RngDice::for_game(1), &mut ev).unwrap();
    assert_eq!(s.phase, Phase::Respond);
    assert_eq!(s.current, france, "still France's turn");
    assert_eq!(s.actor(), britain, "Britain answers");
    assert_eq!(s.legal_actions(), vec![Action::Respond { from: france, accept: true }, Action::Respond { from: france, accept: false }]);
    assert!(s.check(&Action::EndAttack).is_err());
    assert!(ev.contains(&Event::OfferMade { player: france, to: britain, deal: TreatyKind::Trade, rounds: 3, payment: 2 }));
    ev.clear();
    s.apply(Action::Respond { from: france, accept: true }, &mut RngDice::for_game(1), &mut ev).unwrap();
    assert_eq!((s.phase, s.actor()), (Phase::Reinforce, france));
    assert_eq!(s.pool, pool - 2, "the payment leaves the pool on acceptance");
    assert_eq!(s.nations.subsidy_pending[britain as usize], 2);
    assert!(s.has_treaty(france, britain, TreatyKind::Trade) && s.at_peace(france, britain));
    assert!(matches!(ev[0], Event::OfferAnswered { accepted: true, until: 4, payment: 2, .. }), "{ev:?}");
    // Trade pays both: +2 income each.
    let off = game_with(|_| {});
    assert_eq!(s.reinforcement(britain), off.reinforcement(britain) + 2);
    // One offer to each power a turn.
    assert!(s.check(&Action::Offer { to: britain, deal: TreatyKind::Peace, rounds: 3, payment: 0 }).is_err());
    // A rejected offer: no treaty, no payment.
    let austria = seat(&s, "Austria");
    s.apply(Action::Offer { to: austria, deal: TreatyKind::Peace, rounds: 3, payment: 1 }, &mut RngDice::for_game(1), &mut ()).unwrap();
    s.apply(Action::Respond { from: france, accept: false }, &mut RngDice::for_game(1), &mut ()).unwrap();
    assert!(!s.at_peace(france, austria));
    assert_eq!(s.pool, pool - 2);
}

#[test]
fn trade_treaties_are_limited() {
    let mut s = diplomacy();
    let (france, britain, austria, russia) = (seat(&s, "France"), seat(&s, "Britain"), seat(&s, "Austria"), seat(&s, "Russia"));
    for to in [britain, austria] {
        s.apply(Action::Offer { to, deal: TreatyKind::Trade, rounds: 3, payment: 0 }, &mut RngDice::for_game(1), &mut ()).unwrap();
        s.apply(Action::Respond { from: france, accept: true }, &mut RngDice::for_game(1), &mut ()).unwrap();
    }
    assert_eq!(s.trade_partners(france), 2);
    assert!(s.offer_blocked(france, russia, TreatyKind::Trade, 3, 0).is_some(), "trade_max 2");
    assert!(s.offer_blocked(france, russia, TreatyKind::Peace, 3, 0).is_none());
}

#[test]
fn breaking_a_treaty_costs_unrest_and_opens_attacks() {
    let mut s = diplomacy();
    let (austria, prussia, france) = (seat(&s, "Austria"), seat(&s, "Prussia"), seat(&s, "France"));
    // Every major has an unrest track once treaties are breakable (Austria's is a quiet one).
    assert!(s.unrest_rule(austria).is_some() && s.unrest_rule(france).is_some());
    assert_eq!(s.unrest_rule(austria).unwrap().0.rise, 0);
    to_turn_of(&mut s, austria);
    let pool = s.pool;
    s.apply(Action::Place { territory: tid(&s, "Austria"), count: pool }, &mut RngDice::for_game(1), &mut ()).unwrap();
    assert_eq!(s.phase, Phase::Attack);
    let (bohemia, saxony) = (tid(&s, "Bohemia"), tid(&s, "Saxony"));
    assert!(s.check(&Action::Blitz { from: bohemia, to: saxony }).is_err());
    assert!(s.legal_actions().contains(&Action::BreakTreaty { with: prussia }));
    let mut ev = Vec::new();
    s.apply(Action::BreakTreaty { with: prussia }, &mut RngDice::for_game(1), &mut ev).unwrap();
    assert!(matches!(&ev[0], Event::TreatyBroken { player, with, unrest: 3, level: 3, .. } if *player == austria && *with == prussia), "{ev:?}");
    assert!(!s.at_peace(austria, prussia));
    assert_eq!(s.nations.betrayals[austria as usize], 1);
    assert!((s.betrayal_penalty(austria) - 0.15).abs() < 1e-12);
    assert!(s.check(&Action::Blitz { from: bohemia, to: saxony }).is_ok() || s.attack_units(bohemia) == 0);
    // Other treaties hold (the Third Coalition with Russia).
    assert!(s.at_peace(austria, seat(&s, "Russia")));
}

#[test]
fn britain_grows_restless_when_it_leaves_a_leading_france_alone() {
    let mut s = game_with(|r| {
        r.nations.uprisings = true;
        r.nations.passive_unrest = true;
    });
    let (france, britain) = (seat(&s, "France"), seat(&s, "Britain"));
    assert_eq!(s.passive_rule(britain), Some((france, 1)));
    // Make France the leader by VP for sure.
    for name in ["Bavaria", "Austria"] {
        let t = tid(&s, name);
        let old = s.owner[t as usize];
        s.territory_count[old as usize] -= 1;
        s.territory_count[france as usize] += 1;
        s.owner[t as usize] = france;
    }
    assert_eq!(s.leader(), Some(france));
    to_turn_of(&mut s, britain);
    let before = s.unrest[britain as usize];
    // A passive turn: nothing against France (to_turn_of places at home and ends).
    let mut ev = Vec::new();
    let mut dice = RngDice::for_game(3);
    while s.current == britain {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        s.apply(a, &mut dice, &mut ev).unwrap();
    }
    assert!(s.nations.passive_due[britain as usize], "{:?}", s.army_abroad(britain));
    ev.clear();
    to_turn_of_events(&mut s, britain, &mut ev);
    let rise = ev.iter().find_map(|e| match e {
        Event::Unrest { player, rise, passive, .. } if *player == britain => Some((*rise, *passive)),
        _ => None,
    });
    let (rise, passive) = rise.expect("an unrest event");
    assert!(passive);
    assert!(rise >= 2 && s.unrest[britain as usize] >= before + 2);
}

fn to_turn_of_events(s: &mut GameState, p: PlayerId, ev: &mut Vec<Event>) {
    let mut dice = RngDice::for_game(1);
    while !(s.current == p && s.phase == Phase::Reinforce) {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Bank))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool)))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        s.apply(a, &mut dice, ev).unwrap();
    }
}

#[test]
fn armies_march_through_access_territory_without_taking_it() {
    let mut s = diplomacy();
    let (austria, prussia) = (seat(&s, "Austria"), seat(&s, "Prussia"));
    to_turn_of(&mut s, austria);
    // Austria and Prussia (the German truce) agree on military access.
    s.apply(Action::Offer { to: prussia, deal: TreatyKind::Access, rounds: 5, payment: 0 }, &mut RngDice::for_game(1), &mut ()).unwrap();
    s.apply(Action::Respond { from: austria, accept: true }, &mut RngDice::for_game(1), &mut ()).unwrap();
    assert!(s.has_access(austria, prussia) && s.has_access(prussia, austria));
    let pool = s.pool;
    if pool > 0 {
        s.apply(Action::Place { territory: tid(&s, "Austria"), count: pool }, &mut RngDice::for_game(1), &mut ()).unwrap();
    }
    assert_eq!(s.phase, Phase::Attack);
    for m in s.marshals.iter_mut().filter(|m| m.owner == austria) {
        m.moves_left = 2;
    }
    let legal = s.legal_actions();
    let a = *legal
        .iter()
        .filter(|a| matches!(a, Action::MarchThrough { to, .. } if s.owner[*to as usize] == austria))
        .next()
        .expect("a march through Prussian land back into Austrian land");
    let Action::MarchThrough { marshal: id, via, to } = a else { unreachable!() };
    let from = s.marshals[id as usize].territory.unwrap();
    assert_eq!(s.owner[via as usize], prussia);
    s.marshals[id as usize].moves_left = 1;
    assert!(s.check(&a).is_err(), "two marches needed");
    s.marshals[id as usize].moves_left = 2;
    let before_via = s.armies[via as usize];
    let mut ev = Vec::new();
    s.apply(a, &mut RngDice::for_game(1), &mut ev).unwrap();
    assert_eq!(s.owner[via as usize], prussia, "not annexed");
    assert_eq!(s.armies[via as usize], before_via);
    assert_eq!(s.marshals[id as usize].territory, Some(to));
    assert_eq!(s.marshals[id as usize].moves_left, 0);
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyMoved { from: f, to: t, .. } if *f == from && *t == to)), "{ev:?}");
    // Breaking the treaties ends the access too.
    s.apply(Action::BreakTreaty { with: prussia }, &mut RngDice::for_game(1), &mut ()).unwrap();
    assert!(!s.has_access(austria, prussia));
}
