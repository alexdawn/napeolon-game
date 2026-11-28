//! Scenario setups (`SetupMode::Scenario`) on the Europe 1805 scenario: the fixed start, minor
//! powers, trade-zone income and reforms (`docs/europe.md`, phase 1).

use engine::rules::RulesConfig;
use engine::*;
use std::sync::Arc;

fn europe() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn rules() -> Arc<RulesConfig> {
    Arc::new(RulesConfig::preset("napoleonic-europe").unwrap())
}

fn new_game() -> GameState {
    let map = europe();
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    GameState::new(map, rules(), n, 1)
}

fn tid(s: &GameState, name: &str) -> TerritoryId {
    s.map.territory_ids().find(|&t| s.map.territory_name(t) == name).unwrap()
}

fn sid(s: &GameState, name: &str) -> SeaId {
    (0..s.map.num_seas() as SeaId).find(|&z| s.map.sea_name(z) == name).unwrap()
}

fn seat(s: &GameState, name: &str) -> PlayerId {
    s.scenario.as_ref().unwrap().def.nations.iter().position(|n| n.name == name).unwrap() as PlayerId
}

#[test]
fn setup_matches_the_scenario() {
    let s = new_game();
    let sc = s.scenario.clone().unwrap();
    assert_eq!(sc.majors(), 7);
    assert_eq!(s.num_players as usize, sc.seats());
    assert_eq!(s.owner, sc.owner);
    assert_eq!(s.armies, sc.armies);
    for (p, nat) in sc.def.nations.iter().enumerate() {
        for (name, &a) in &nat.territories {
            let t = tid(&s, name);
            assert_eq!(s.owner[t as usize], p as PlayerId, "{name}");
            assert_eq!(s.armies[t as usize], a, "{name}");
        }
        let marshals = s.marshals.iter().filter(|m| m.owner == p as PlayerId).count();
        assert_eq!(marshals, nat.marshals.len(), "{}'s marshals", nat.name);
        assert_eq!(s.is_minor(p as PlayerId), nat.minor);
    }
    let napoleon = &s.marshals[0];
    assert_eq!(sc.marshal_names[0], "Napoleon");
    assert_eq!(napoleon.territory, Some(tid(&s, "Île-de-France and Picardy")));
    assert_eq!(napoleon.units, 9);
    let britain = seat(&s, "Britain");
    assert_eq!(s.ships.iter().filter(|x| x.owner == britain).count(), 6);
    assert_eq!(s.ships.iter().filter(|x| x.owner == britain && x.kind == ShipKind::Transport).count(), 2);
    assert_eq!(s.rules.naval.transport_capacity, 3);
    assert_eq!((s.round, s.current, s.phase), (1, 0, Phase::Reinforce));
    assert!(s.setup_pool.iter().all(|&x| x == 0));
}

#[test]
fn trade_zones_pay_their_controller() {
    let mut s = new_game();
    let (britain, france, spain) = (seat(&s, "Britain"), seat(&s, "France"), seat(&s, "Spain"));
    assert_eq!(s.trade_income(britain), 3);
    assert_eq!(s.trade_income(spain), 1);
    assert_eq!(s.trade_income(france), 0);
    let channel = sid(&s, "English Channel");
    assert_eq!(s.zone_controller(channel), Some(britain));
    // A French fleet in the Channel contests it: nobody gains it.
    let id = s.next_ship_id;
    s.next_ship_id += 1;
    s.ships.push(Ship { id, owner: france, kind: ShipKind::Fleet, zone: channel, cargo: 0, moves_left: 0, moved: false, loaded_turn: 0 });
    assert_eq!(s.zone_controller(channel), None);
    assert_eq!(s.trade_income(britain), 2);
    assert_eq!(s.trade_income(france), 0);
    // Without British fleets (a transport doesn't count), France holds it and, with a coast
    // on it, gains the income.
    s.ships.retain(|x| !(x.owner == britain && x.zone == channel && x.kind == ShipKind::Fleet));
    assert_eq!(s.zone_controller(channel), Some(france));
    assert_eq!(s.trade_income(france), 1);
    // A captor without a coast on the zone gains nothing.
    let atlantic = sid(&s, "North Atlantic");
    s.ships.retain(|x| x.zone != atlantic);
    let id = s.next_ship_id;
    s.ships.push(Ship { id, owner: spain, kind: ShipKind::Fleet, zone: atlantic, cargo: 0, moves_left: 0, moved: false, loaded_turn: 0 });
    assert_eq!(s.zone_controller(atlantic), Some(spain));
    assert_eq!(s.trade_income(spain), 1);
    // Income includes it.
    let base = s.reinforcement(france);
    s.ships.retain(|x| !(x.owner == france && x.zone == channel));
    assert_eq!(s.reinforcement(france), base - 1);
}

#[test]
fn reform_removes_the_penalty() {
    let mut s = new_game();
    let russia = seat(&s, "Russia");
    let ottomans = seat(&s, "Ottomans");
    // Russia: 7 territories (3) + Russian Empire (5) - 2; Ottomans: 3 + 5 - 1.
    assert_eq!(s.reinforcement(russia), 6);
    assert_eq!(s.reinforcement(ottomans), 7);
    assert!(s.reform_open(russia).is_some());
    // Play to Russia's turn with the first legal non-attacking actions.
    let mut dice = RngDice::for_game(1);
    while s.current != russia {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        assert_ne!(a, Action::Reform);
        s.apply(a, &mut dice, &mut ()).unwrap();
    }
    assert_eq!(s.pool, 6);
    assert!(s.legal_actions().contains(&Action::Reform));
    let mut ev = Vec::new();
    s.apply(Action::Reform, &mut dice, &mut ev).unwrap();
    assert!(ev.contains(&Event::Reformed { player: russia, cost: 6, failed: false }));
    assert!(s.reformed[russia as usize]);
    assert_eq!(s.pool, 0);
    assert_eq!(s.phase, Phase::Attack);
    assert_eq!(s.reinforcement(russia), 8);
    assert!(s.reform_open(russia).is_none());
}

#[test]
fn minor_income_and_no_minor_in_placements() {
    let s = new_game();
    let sweden = seat(&s, "Sweden");
    let hanover = seat(&s, "Hanover");
    assert!(s.is_minor(sweden));
    // Home territories held, halved and rounded up: 2 -> 1, 1 -> 1.
    assert_eq!(s.reinforcement(sweden), 1);
    assert_eq!(s.reinforcement(hanover), 1);
    let naples = seat(&s, "Naples");
    assert_eq!(s.reinforcement(naples), 1);
    // Random play to the end (several games): minors never hold cards, even after eliminating
    // a major, and placements list the majors only.
    for seed in 0..20 {
        let mut s = new_game();
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed + 100);
        let mut steps = 0;
        while !s.is_over() && steps < 200_000 {
            let legal = s.legal_actions();
            let a = legal[rng.below(legal.len() as u32) as usize];
            s.apply(a, &mut dice, &mut ()).unwrap();
            for p in 0..s.num_players {
                if s.is_minor(p) {
                    assert!(s.hands[p as usize].is_empty(), "minor holds cards");
                }
            }
            steps += 1;
        }
        assert!(s.is_over());
        let r = s.result.clone().unwrap();
        assert_eq!(r.placements.len(), 7);
        assert!(r.placements.iter().all(|&p| !s.is_minor(p)));
    }
}

#[test]
fn presets_parse() {
    let r = RulesConfig::parse_arg("napoleonic-europe").unwrap();
    assert_eq!(r.setup, engine::rules::SetupMode::Scenario);
    let r = RulesConfig::parse_arg(r#"{"preset": "napoleonic-europe", "max_rounds": 50}"#).unwrap();
    assert_eq!(r.max_rounds, 50);
    assert!(r.marshals.enabled);
    assert!(RulesConfig::parse_arg("nope").is_err());
    let r = RulesConfig::parse_arg(r#"{"max_rounds": 9}"#).unwrap();
    assert_eq!(r.setup, engine::rules::SetupMode::DealAndRandomPlace);
    assert_eq!(r.card_bonus, engine::cards::CardBonus::Fixed, "JSON without card_bonus means the standard (fixed) cards");
}

fn game_with(f: impl Fn(&mut RulesConfig)) -> GameState {
    let map = europe();
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
    f(&mut r);
    GameState::new(map, Arc::new(r), n, 1)
}

fn give(s: &mut GameState, name: &str, p: PlayerId) {
    let t = tid(s, name);
    let old = s.owner[t as usize];
    s.territory_count[old as usize] -= 1;
    s.territory_count[p as usize] += 1;
    s.owner[t as usize] = p;
}

/// Ends turns (placing everything on the first territory offered) until `stop` holds.
fn pass_until(s: &mut GameState, dice: &mut RngDice, stop: impl Fn(&GameState) -> bool) {
    while !stop(s) && s.result.is_none() {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        s.apply(a, dice, &mut ()).unwrap();
    }
}

#[test]
fn victory_cities_count_and_sudden_death_wins() {
    let mut s = new_game();
    assert_eq!(s.rules.scenario_rules.victory_vp, 9);
    assert_eq!(s.vp_cities().len(), 16);
    assert_eq!(s.vp_total(), 16);
    let vp: Vec<u32> = ["France", "Britain", "Austria", "Prussia", "Russia", "Spain", "Ottomans"].iter().map(|n| s.vp(seat(&s, n))).collect();
    assert_eq!(vp, vec![3, 1, 1, 2, 2, 2, 1]);
    let france = seat(&s, "France");
    for t in ["Papal States", "Naples", "Bavaria", "Denmark", "Warsaw"] {
        give(&mut s, t, france);
    }
    assert_eq!(s.vp(france), 8);
    let mut dice = RngDice::for_game(2);
    pass_until(&mut s, &mut dice, |s| s.current == 3);
    give(&mut s, "Brandenburg", france);
    assert_eq!(s.vp(france), 9);
    // Not mid-round: only at the end of the round.
    assert!(s.result.is_none());
    pass_until(&mut s, &mut dice, |_| false);
    let r = s.result.clone().unwrap();
    assert_eq!((r.reason, r.winner, r.placements[0], r.rounds), (EndReason::Victory, Some(france), france, 2));
    assert_eq!(r.placements.len(), 7);
}

#[test]
fn turn_limit_places_by_vp_first() {
    let mut s = game_with(|r| r.max_rounds = 1);
    let austria = seat(&s, "Austria");
    for t in ["Papal States", "Naples", "Bavaria"] {
        give(&mut s, t, austria);
    }
    let mut dice = RngDice::for_game(4);
    pass_until(&mut s, &mut dice, |_| false);
    let r = s.result.clone().unwrap();
    assert_eq!(r.reason, EndReason::TurnLimit);
    // Austria holds 4 VP, more than anyone, though France has more territories.
    assert_eq!(r.placements[0], austria);
    let vps: Vec<u32> = r.placements.iter().map(|&p| s.vp(p)).collect();
    assert!(vps.windows(2).all(|w| w[0] >= w[1]), "{vps:?}");
    // Off: placements by territories as before.
    let s2 = game_with(|r| r.scenario_rules.victory_vp = 0);
    assert_eq!(s2.vp(austria), 0);
    assert!(s2.vp_cities().is_empty());
}

#[test]
fn trade_vp_counts_trade_zones() {
    let s = game_with(|r| r.scenario_rules.trade_vp = 1);
    assert_eq!(s.vp(seat(&s, "Britain")), 4);
    assert_eq!(s.vp(seat(&s, "Spain")), 3);
    assert_eq!(s.vp_total(), 20);
}

#[test]
fn colonies_pay_any_port_and_move_britains_fleet() {
    let off = new_game();
    let wi = sid(&off, "West Indies");
    let atlantic = sid(&off, "North Atlantic");
    let britain = seat(&off, "Britain");
    assert!(off.ships.iter().all(|x| x.zone != wi));
    assert_eq!(off.trade_income(britain), 3);
    let mut s = game_with(|r| r.scenario_rules.colonies = true);
    assert_eq!(s.ships.len(), off.ships.len());
    assert!(s.ships.iter().any(|x| x.owner == britain && x.zone == wi));
    assert!(s.ships.iter().all(|x| x.zone != atlantic));
    // Channel and North Sea (1 each) plus the West Indies (2), no coast needed.
    assert_eq!(s.trade_income(britain), 4);
    assert_eq!(s.trade_zones().len(), 5);
    // A Spanish raider alone there takes it; with both, nobody.
    let spain = seat(&s, "Spain");
    let id = s.next_ship_id;
    s.next_ship_id += 1;
    s.ships.push(Ship { id, owner: spain, kind: ShipKind::Fleet, zone: wi, cargo: 0, moves_left: 0, moved: false, loaded_turn: 0 });
    assert_eq!(s.trade_income(britain), 2);
    s.ships.retain(|x| !(x.owner == britain && x.zone == wi));
    assert_eq!(s.trade_income(spain), 1 + 2);
}

#[test]
fn risky_reform_can_fail_and_costs_scale() {
    let s = game_with(|r| r.scenario_rules.reform_cost_factor = 2.0);
    assert_eq!(s.reform_open(seat(&s, "Russia")).unwrap().cost, 12);
    assert_eq!(s.reform_open(seat(&s, "Ottomans")).unwrap().cost, 8);
    let mut fails = 0;
    for seed in 0..40 {
        let mut s = game_with(|r| r.scenario_rules.reform_success = 0.5);
        let russia = seat(&s, "Russia");
        let mut dice = RngDice::for_game(seed);
        pass_until(&mut s, &mut dice, |s| s.current == russia);
        let mut ev = Vec::new();
        s.apply(Action::Reform, &mut dice, &mut ev).unwrap();
        assert_eq!(s.pool, 0);
        let failed = ev.iter().any(|e| matches!(e, Event::Reformed { failed: true, .. }));
        assert_eq!(s.reformed[russia as usize], !failed);
        assert_eq!(s.reform_open(russia).is_some(), failed, "a failed reform can be tried again");
        fails += failed as u32;
    }
    assert!((8..=32).contains(&fails), "{fails} of 40 failed");
    // Certain failure.
    let mut s = game_with(|r| r.scenario_rules.reform_success = 0.0);
    let russia = seat(&s, "Russia");
    let mut dice = RngDice::for_game(1);
    pass_until(&mut s, &mut dice, |s| s.current == russia);
    s.apply(Action::Reform, &mut dice, &mut ()).unwrap();
    assert!(!s.reformed[russia as usize]);
    assert_eq!(s.reinforcement(russia), 6);
}
