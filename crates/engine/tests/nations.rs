//! Nation mechanics of phase 5b (`engine::politics`; `docs/europe.md`, "Nations (phase 5b)") on
//! the Europe 1805 scenario: generic uprisings and liberation, the generic unrest track,
//! Spain's decay, reform after defeat, subsidies.

use engine::politics::{ReformKind, UnlockReason};
use engine::rules::RulesConfig;
use engine::*;
use std::sync::Arc;

fn europe_def() -> MapDef {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn game_on(map: Arc<Map>, f: impl Fn(&mut RulesConfig)) -> GameState {
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
    // Written for the round 5a economy with every nation mechanic off; the balance round's
    // preset turns them on (and adds fortresses and scaled income), so start from that state.
    r.nations = Default::default();
    r.scenario_rules.fortresses = false;
    r.scenario_rules.income_scale = 0;
    f(&mut r);
    GameState::new(map, Arc::new(r), n, 1)
}

fn game_with(f: impl Fn(&mut RulesConfig)) -> GameState {
    game_on(Arc::new(Map::new(europe_def()).unwrap()), f)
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
    // Marshals of the old owner there leave with it.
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

/// Set a territory's resistance score in the compiled scenario (tests only).
fn set_score(s: &mut GameState, name: &str, score: f64) {
    let t = tid(s, name);
    let mut sc = (**s.scenario.as_ref().unwrap()).clone();
    sc.politics.resistance[t as usize].as_mut().unwrap().score = score;
    s.scenario = Some(Arc::new(sc));
}

/// First-legal play (placing everything, never appeasing or paying) to the start of `p`'s
/// next Reinforce phase, collecting events.
fn pass_to(s: &mut GameState, dice: &mut RngDice, p: PlayerId, ev: &mut Vec<Event>) {
    loop {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        s.apply(a, dice, ev).unwrap();
        if s.current == p && s.phase == Phase::Reinforce || s.is_over() {
            return;
        }
    }
}

/// Ends the current player's turn (placing everything first).
fn end_turn(s: &mut GameState, dice: &mut RngDice, ev: &mut Vec<Event>) {
    let p = s.current;
    while s.current == p && !s.is_over() {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        s.apply(a, dice, ev).unwrap();
    }
}

fn uprisings() -> GameState {
    game_with(|r| r.nations.uprisings = true)
}

#[test]
fn politics_block_compiles() {
    let s = uprisings();
    let sc = s.scenario.clone().unwrap();
    assert_eq!(sc.seats(), 20);
    assert_eq!(sc.majors(), 7);
    for r in ["Radicals", "Guerrillas", "United Irishmen", "Tyroleans", "Serbs"] {
        let q = seat(&s, r);
        assert!(sc.rebels[q as usize] && s.is_minor(q) && !s.alive[q as usize], "{r}");
    }
    let pol = &sc.politics;
    let (spain, france, britain) = (seat(&s, "Spain"), seat(&s, "France"), seat(&s, "Britain"));
    let guer = seat(&s, "Guerrillas");
    let castile = tid(&s, "New Castile");
    let r = pol.resistance[castile as usize].as_ref().unwrap();
    assert_eq!((r.sympathy, r.rebels, r.armies), (spain, guer, 2));
    assert!(sc.home[guer as usize].contains(&castile));
    assert!(!sc.home[guer as usize].contains(&tid(&s, "Morocco")));
    assert_eq!(pol.rebel_sympathy[seat(&s, "Radicals") as usize], Some(france));
    assert_eq!(pol.relation(britain, france), -0.3);
    assert_eq!(pol.relation(spain, france), 0.2);
    assert_eq!(pol.relation(france, britain), -0.3);
    assert!(pol.subsidiser[britain as usize] && !pol.subsidiser[france as usize]);
    assert!(pol.decay[spain as usize].is_some());
    assert!(pol.defeat[seat(&s, "Austria") as usize].is_some() && pol.defeat[seat(&s, "Prussia") as usize].is_some());
    assert_eq!(pol.start_armies[seat(&s, "Austria") as usize], 30);
    // The generic unrest track replaces the round 4 one when uprisings are on.
    let (u, rebels) = s.unrest_rule(britain).unwrap();
    assert_eq!((u.home_rise, u.invader_rise, *rebels), (1, 1, seat(&s, "Radicals")));
}

#[test]
fn bad_politics_blocks_are_rejected() {
    let mut def = europe_def();
    let sc = def.scenarios.get_mut("1805").unwrap();
    sc.politics.as_mut().unwrap().resistance.get_mut("Ireland").unwrap().rebels = "France".into();
    assert!(Map::new(def).is_err(), "rebels must be an empty minor seat");
    let mut def = europe_def();
    let sc = def.scenarios.get_mut("1805").unwrap();
    sc.politics.as_mut().unwrap().defeat_reform.get_mut("Austria").unwrap().capital = "Brandenburg".into();
    assert!(Map::new(def).is_err(), "the capital must be the nation's own");
}

#[test]
fn every_option_is_off_by_default() {
    let mut s = game_with(|_| {});
    let (spain, britain) = (seat(&s, "Spain"), seat(&s, "Britain"));
    assert!(s.reform_open(spain).is_none(), "no decay without the rule");
    assert_eq!(s.subsidy_room(britain), 0);
    assert!(s.unrest_rule(britain).is_none());
    let mut dice = RngDice::for_game(3);
    let mut ev = Vec::new();
    for _ in 0..3 {
        pass_to(&mut s, &mut dice, britain, &mut ev);
        assert!(!s.legal_actions().iter().any(|a| matches!(a, Action::Subsidy { .. })));
    }
    assert!(!ev.iter().any(|e| matches!(
        e,
        Event::Uprising { .. } | Event::Liberated { .. } | Event::Subsidy { .. } | Event::SubsidyReceived { .. } | Event::ReformUnlocked { .. }
    )));
}

/// The round 4 rule as a configuration of the generic one: the same unrest numbers in the
/// politics block, no resistance, give the same game event for event.
#[test]
fn generic_unrest_reproduces_round_4() {
    let mut def = europe_def();
    let sc = def.scenarios.get_mut("1805").unwrap();
    let old = sc.nations.iter().find(|n| n.name == "Britain").unwrap().unrest.clone().unwrap();
    let pol = sc.politics.as_mut().unwrap();
    pol.resistance.clear();
    pol.unrest.insert("Britain".into(), old);
    let map = Arc::new(Map::new(def).unwrap());
    for seed in 0..4 {
        let play = |f: &dyn Fn(&mut RulesConfig)| {
            let mut s = game_on(map.clone(), f);
            let britain = seat(&s, "Britain");
            let mut dice = RngDice::for_game(seed);
            let mut ev = Vec::new();
            for _ in 0..8 {
                pass_to(&mut s, &mut dice, britain, &mut ev);
            }
            ev
        };
        let a = play(&|r| r.scenario_rules.unrest = true);
        let b = play(&|r| r.nations.uprisings = true);
        assert!(a.iter().any(|e| matches!(e, Event::Revolt { .. })), "a revolt happens");
        assert_eq!(a, b);
    }
}

#[test]
fn unrest_rises_more_without_all_home_and_with_french_troops_ashore() {
    for add in [false, true] {
        let mut s = game_with(|r| {
            r.nations.uprisings = true;
            r.nations.unrest_add = add;
        });
        let (britain, france, prussia) = (seat(&s, "Britain"), seat(&s, "France"), seat(&s, "Prussia"));
        assert_eq!(s.unrest_parts(britain), (1, false, false, false));
        give(&mut s, "Wales", prussia, 1);
        assert_eq!(s.unrest_parts(britain), (2, false, true, false));
        // Income leader too: the larger rise (2) or both (3).
        s.reformed.iter_mut().for_each(|r| *r = true);
        for t in ["Holland", "Brabant and Flanders", "Andalusia", "Portugal", "Sardinia", "Sicily", "Naples", "Norway", "Greece",
                  "Sweden", "Finland", "Denmark", "Tuscany", "Papal States", "Switzerland", "Bavaria", "Morocco", "Aquitaine"] {
            give(&mut s, t, britain, 1);
        }
        assert!(s.income_leader(britain));
        assert_eq!(s.unrest_parts(britain).0, if add { 3 } else { 2 });
        // French troops holding Wales (the Radicals side with France): one more.
        give(&mut s, "Wales", france, 1);
        assert_eq!(s.unrest_parts(britain), (if add { 4 } else { 3 }, true, true, true));
    }
}

#[test]
fn revolts_in_ireland_go_to_the_irish() {
    let mut irish = 0;
    for seed in 0..30 {
        let mut s = uprisings();
        let britain = seat(&s, "Britain");
        let mut dice = RngDice::for_game(seed);
        let mut ev = Vec::new();
        pass_to(&mut s, &mut dice, britain, &mut ev);
        s.unrest[britain as usize] = 6;
        ev.clear();
        end_turn(&mut s, &mut dice, &mut ev);
        let rv: Vec<_> = ev.iter().filter_map(|e| match e { Event::Revolt { territory, rebels, .. } => Some((*territory, *rebels)), _ => None }).collect();
        assert_eq!(rv.len(), 1, "{ev:?}");
        let (t, r) = rv[0];
        if t == tid(&s, "Ireland") {
            assert_eq!(r, seat(&s, "United Irishmen"));
            irish += 1;
        } else {
            assert_eq!(r, seat(&s, "Radicals"));
        }
    }
    // Ireland weighs 1 + 10 × 0.05 = 2 (rounded) against 1 for Scotland and Wales: about half.
    assert!((8..=22).contains(&irish), "{irish}");
}

#[test]
fn uprisings_wear_down_or_take_occupied_territory() {
    let mut s = uprisings();
    let (france, spain, guer) = (seat(&s, "France"), seat(&s, "Spain"), seat(&s, "Guerrillas"));
    give(&mut s, "New Castile", france, 1);
    give(&mut s, "Aragon and Catalonia", france, 5);
    set_score(&mut s, "New Castile", 1.0);
    set_score(&mut s, "Aragon and Catalonia", 1.0);
    assert_eq!(s.uprising_chance(tid(&s, "New Castile")), 1.0);
    // Andalusia stays Spain's: no uprising against the sympathy nation.
    set_score(&mut s, "Andalusia", 1.0);
    assert_eq!(s.uprising_chance(tid(&s, "Andalusia")), 0.0);
    assert_eq!(s.current, france);
    // Straight to the end of France's turn, placing nothing.
    s.pool = 0;
    s.phase = Phase::Attack;
    let mut dice = RngDice::for_game(1);
    let mut ev = Vec::new();
    end_turn(&mut s, &mut dice, &mut ev);
    let castile = tid(&s, "New Castile");
    let aragon = tid(&s, "Aragon and Catalonia");
    assert!(ev.contains(&Event::Uprising { player: france, rebels: guer, territory: castile, armies: 2, losses: 1, taken: true, by_unit: None }), "{ev:?}");
    assert_eq!(s.owner[castile as usize], guer);
    assert!(s.alive[guer as usize]);
    let worn = ev.iter().find_map(|e| match e { Event::Uprising { territory, taken: false, losses, .. } if *territory == aragon => Some(*losses), _ => None });
    assert_eq!(worn, Some(2));
    assert_eq!(s.owner[aragon as usize], france);
    assert_eq!(s.armies[aragon as usize], 3);
    assert_eq!(s.owner[tid(&s, "Andalusia") as usize], spain);
    // The guerrillas spare Spain's territory, not France's.
    assert!(s.rebels_spare(guer, tid(&s, "Andalusia")));
    assert!(!s.rebels_spare(guer, aragon));
}

#[test]
fn a_marshal_keeps_order_and_the_near_factor_doubles_the_chance() {
    let mut s = uprisings();
    let (austria, france) = (seat(&s, "Austria"), seat(&s, "France"));
    let bav = tid(&s, "Bavaria");
    // Bavaria (the Tyrol) borders Austria's territory: 0.05 doubled.
    assert!(s.sympathy_near(austria, bav));
    assert!((s.uprising_chance(bav) - 0.1).abs() < 1e-12);
    give(&mut s, "Bavaria", france, 3);
    let napoleon = s.marshals.iter().position(|m| m.owner == france).unwrap();
    s.marshals[napoleon].territory = Some(bav);
    assert_eq!(s.uprising_chance(bav), 0.0);
}

#[test]
fn the_sympathy_nation_walks_in_and_partisans_join() {
    let mut s = uprisings();
    let (spain, guer) = (seat(&s, "Spain"), seat(&s, "Guerrillas"));
    give(&mut s, "New Castile", guer, 3);
    let castile = tid(&s, "New Castile");
    // Spain to move, in its attack phase.
    let mut dice = RngDice::for_game(1);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, spain, &mut ev);
    s.apply(Action::Place { territory: tid(&s, "Andalusia"), count: s.pool }, &mut dice, &mut ()).unwrap();
    assert_eq!(s.phase, Phase::Attack);
    let legal = s.legal_actions();
    let a = *legal.iter().find(|a| matches!(a, Action::Blitz { to, .. } | Action::Attack { to, .. } if *to == castile)).expect("an attack on New Castile");
    assert_eq!(s.liberation_target(&a), Some(castile));
    let before = s.armies.clone();
    let mut ev = Vec::new();
    s.apply(a, &mut dice, &mut ev).unwrap();
    assert_eq!(ev[0], Event::Liberated { player: spain, territory: castile, rebels: guer, joined: 1, disbanded: 2 });
    assert!(ev.iter().any(|e| matches!(e, Event::Eliminated { player, by, .. } if *player == guer && *by == spain)));
    assert!(!ev.iter().any(|e| matches!(e, Event::Battle { .. })));
    assert_eq!(s.owner[castile as usize], spain);
    assert_eq!(s.armies[castile as usize], 1);
    let (Action::Blitz { from, .. } | Action::Attack { from, .. }) = a else { unreachable!() };
    assert_eq!(s.armies[from as usize], before[from as usize], "nobody moved or died");
    assert_eq!(s.phase, Phase::Attack);
    assert!(!s.alive[guer as usize]);
}

#[test]
fn others_fight_the_rebels_and_a_march_liberates_too() {
    let mut s = uprisings();
    let (france, guer, spain) = (seat(&s, "France"), seat(&s, "Guerrillas"), seat(&s, "Spain"));
    give(&mut s, "Aragon and Catalonia", guer, 2);
    let aragon = tid(&s, "Aragon and Catalonia");
    assert!(!s.liberates(france, aragon));
    assert!(s.liberates(spain, aragon));
    // A Spanish march: the army walks into the liberated territory.
    let mut dice = RngDice::for_game(1);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, spain, &mut ev);
    s.apply(Action::Place { territory: tid(&s, "Andalusia"), count: s.pool }, &mut dice, &mut ()).unwrap();
    let legal = s.legal_actions();
    if let Some(&a) = legal.iter().find(|a| matches!(a, Action::MarchArmy { to, .. } if *to == aragon)) {
        let Action::MarchArmy { marshal, .. } = a else { unreachable!() };
        let mut ev = Vec::new();
        s.apply(a, &mut dice, &mut ev).unwrap();
        assert!(matches!(ev[0], Event::Liberated { joined: 1, disbanded: 1, .. }), "{ev:?}");
        assert!(ev.iter().any(|e| matches!(e, Event::ArmyMoved { to, .. } if *to == aragon)));
        assert_eq!(s.marshals[marshal as usize].territory, Some(aragon));
        assert_eq!(s.owner[aragon as usize], spain);
    } else {
        panic!("no Spanish march into Aragon: {legal:?}");
    }
}

#[test]
fn spain_decays_until_it_reforms() {
    let off = game_with(|_| {});
    let mut s = game_with(|r| r.nations.decay = true);
    let spain = seat(&s, "Spain");
    // The preset's round 5a economy: the decay is a separate term on top of province income.
    assert!(s.rules.scenario_rules.province_income && !s.rules.region_bonuses);
    // Spain's decay costs 3 a turn (balance round; 1 in phase 5b).
    assert_eq!(s.reinforcement(spain), off.reinforcement(spain) - 3);
    // And on the classic income (territories / 3 and region bonuses) too.
    let classic = |r: &mut RulesConfig| {
        r.scenario_rules.province_income = false;
        r.region_bonuses = true;
    };
    let (c_off, c_on) = (game_with(classic), game_with(|r| {
        classic(r);
        r.nations.decay = true;
    }));
    assert_eq!(c_on.reinforcement(spain), c_off.reinforcement(spain) - 3);
    assert_eq!(s.reform_kind_open(spain).map(|x| x.0), Some(ReformKind::Decay));
    let mut dice = RngDice::for_game(2);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, spain, &mut ev);
    s.pool = 20;
    assert!(s.legal_actions().contains(&Action::Reform));
    let mut ev = Vec::new();
    // Risky reform (90%): retry on a failure.
    while s.reform_open(spain).is_some() {
        s.apply(Action::Reform, &mut dice, &mut ev).unwrap();
        s.pool = 20;
    }
    assert!(ev.iter().any(|e| matches!(e, Event::Reformed { player, reform: Some(ReformKind::Decay), failed: false, militia: 0, .. } if *player == spain)), "{ev:?}");
    assert!(s.nations.decay_reformed[spain as usize]);
    assert_eq!(s.reinforcement(spain), off.reinforcement(spain));
}

#[test]
fn reform_after_defeat_unlocks_on_losing_the_capital() {
    let mut s = game_with(|r| {
        r.nations.defeat_reform = true;
        r.scenario_rules.reform_success = 1.0;
    });
    let (austria, france) = (seat(&s, "Austria"), seat(&s, "France"));
    assert!(s.reform_open(austria).is_none());
    assert_eq!(s.defeat_reason(austria), None);
    give(&mut s, "Austria", france, 3);
    assert_eq!(s.defeat_reason(austria), Some(UnlockReason::Capital));
    let base = s.reinforcement(austria);
    let mut dice = RngDice::for_game(2);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, austria, &mut ev);
    assert!(ev.contains(&Event::ReformUnlocked { player: austria, reason: UnlockReason::Capital }), "{ev:?}");
    assert_eq!(s.reform_open(austria).map(|r| (r.penalty, r.cost)), Some((1, 3)));
    assert_eq!(s.reform_militia(austria), 4);
    let pool = s.pool;
    assert!(pool >= 3);
    let mut ev = Vec::new();
    s.apply(Action::Reform, &mut dice, &mut ev).unwrap();
    assert_eq!(ev, vec![Event::Reformed { player: austria, cost: 3, failed: false, reform: Some(ReformKind::Defeat), militia: 4 }]);
    assert_eq!(s.pool, pool - 3 + 4);
    assert_eq!(s.reinforcement(austria), base + 1);
    assert!(s.reform_open(austria).is_none());
}

#[test]
fn reform_after_defeat_unlocks_on_a_large_defeat() {
    let mut s = game_with(|r| r.nations.defeat_reform = true);
    let prussia = seat(&s, "Prussia");
    for t in ["Brandenburg", "Pomerania and Posen", "Saxony"] {
        let t = tid(&s, t);
        s.armies[t as usize] = 1;
        for m in s.marshals.iter_mut().filter(|m| m.territory == Some(t)) {
            m.set_kinds(&[0; 3]);
        }
    }
    assert_eq!(s.defeat_reason(prussia), Some(UnlockReason::Defeat));
}

#[test]
fn britain_pays_subsidies_received_next_turn() {
    let mut s = game_with(|r| r.nations.subsidies = true);
    let (britain, austria, france) = (seat(&s, "Britain"), seat(&s, "Austria"), seat(&s, "France"));
    assert_eq!(s.subsidy_room(france), 0);
    let mut dice = RngDice::for_game(4);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    let income = s.reinforcement(britain);
    let room = s.subsidy_room(britain);
    assert_eq!(room, (income / 2).min(s.pool));
    assert!(room >= 2, "{room}");
    let legal = s.legal_actions();
    assert!(legal.contains(&Action::Subsidy { to: austria, amount: room }));
    assert!(legal.contains(&Action::Subsidy { to: austria, amount: room.div_ceil(2) }));
    assert!(!legal.iter().any(|a| matches!(a, Action::Subsidy { to, .. } if *to == britain || s.is_minor(*to))));
    assert!(s.check(&Action::Subsidy { to: austria, amount: room + 1 }).is_err());
    assert!(s.check(&Action::Subsidy { to: seat(&s, "Sweden"), amount: 1 }).is_err());
    let pool = s.pool;
    let mut ev = Vec::new();
    s.apply(Action::Subsidy { to: austria, amount: 1 }, &mut dice, &mut ev).unwrap();
    assert_eq!(ev, vec![Event::Subsidy { player: britain, to: austria, amount: 1 }]);
    assert_eq!(s.pool, pool - 1);
    assert_eq!(s.subsidy_room(britain), room - 1);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, austria, &mut ev);
    let base = s.reinforcement(austria);
    assert!(ev.contains(&Event::SubsidyReceived { player: austria, amount: 1 }), "{ev:?}");
    assert_eq!(s.pool, base + 1);
}
