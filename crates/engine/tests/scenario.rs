//! Scenario setups (`SetupMode::Scenario`) on the Europe 1805 scenario: the fixed start, minor
//! powers, trade-zone income and reforms (`docs/europe.md`, phase 1), victory cities and game
//! lengths (phase 3 and round 4), domestic unrest (round 4).

use engine::rules::RulesConfig;
use engine::*;
use std::sync::Arc;

fn europe() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

/// The preset with the classic economy of rounds 1 to 4 (region bonuses, territories ÷ 3,
/// fixed cards, plain minors), which the older tests were written for.
fn classic_preset() -> RulesConfig {
    let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
    r.region_bonuses = true;
    r.card_bonus = cards::CardBonus::Fixed;
    r.scenario_rules.province_income = false;
    r.scenario_rules.minor_turtle = false;
    r.scenario_rules.minor_fortress = 0;
    // Nor the balance round's options (fortresses, scaled income, nation mechanics).
    r.scenario_rules.fortresses = false;
    r.scenario_rules.income_scale = 0;
    r.nations = Default::default();
    r
}

fn rules() -> Arc<RulesConfig> {
    Arc::new(classic_preset())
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
    s.ships.push(Ship::new(id, france, ShipKind::Fleet, channel));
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
    s.ships.push(Ship::new(id, spain, ShipKind::Fleet, atlantic));
    assert_eq!(s.zone_controller(atlantic), Some(spain));
    assert_eq!(s.trade_income(spain), 1);
    // Income includes it.
    let base = s.reinforcement(france);
    s.ships.retain(|x| !(x.owner == france && x.zone == channel));
    assert_eq!(s.reinforcement(france), base - 1);
}

#[test]
fn reform_removes_the_penalty() {
    let mut s = game_with(|r| r.scenario_rules.reform_success = 1.0);
    let russia = seat(&s, "Russia");
    let ottomans = seat(&s, "Ottomans");
    // Russia: 7 territories (3) + Russian Empire (5) - 2; Ottomans: 3 + 5, no reform penalty
    // since preset round 4 (and no decay without `nations.decay`).
    assert_eq!(s.reinforcement(russia), 6);
    assert_eq!(s.reinforcement(ottomans), 8);
    assert!(s.reform_open(russia).is_some());
    assert!(s.reform_open(ottomans).is_none());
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
    assert!(ev.contains(&Event::Reformed { player: russia, cost: 6, failed: false, reform: None, militia: 0 }));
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
    let mut r = classic_preset();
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
    let mut s = game_with(|r| r.scenario_rules.victory_vp = 9);
    assert_eq!(s.rules.scenario_rules.sudden_death_vp(), Some(9));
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
    let s2 = game_with(|r| r.scenario_rules.length = None);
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
fn risky_reform_can_fail_and_costs_scale() {
    let s = game_with(|r| r.scenario_rules.reform_cost_factor = 2.0);
    assert_eq!(s.reform_open(seat(&s, "Russia")).unwrap().cost, 12);
    assert!(s.reform_open(seat(&s, "Ottomans")).is_none(), "no Ottoman reform penalty since preset round 4");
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

#[test]
fn game_lengths_and_preset_choices() {
    use engine::rules::GameLength;
    let r = RulesConfig::preset("napoleonic-europe").unwrap();
    assert_eq!(r.scenario_rules.length, Some(GameLength::Middle));
    assert_eq!(r.scenario_rules.reform_success, 0.9);
    // Rules round 3: rookies replace killed marshals (dead_stay_dead stays an option).
    assert!(r.marshals.rookies && !r.marshals.dead_stay_dead);
    assert_eq!((r.marshals.level_wins, r.marshals.level_after_turn), (2, true));
    assert_eq!(r.marshals.battle_dice, 0);
    assert!(!r.scenario_rules.unrest);
    assert_eq!(RulesConfig::preset("napoleonic-europe-middle").unwrap(), r);
    let short = RulesConfig::preset("napoleonic-europe-short").unwrap();
    let total = RulesConfig::preset("napoleonic-europe-total").unwrap();
    assert_eq!(
        short.scenario_rules.sudden_death_vp(),
        GameLength::Short.sudden_death_vp()
    );
    assert_eq!(
        r.scenario_rules.sudden_death_vp(),
        GameLength::Middle.sudden_death_vp()
    );
    assert!(short.scenario_rules.sudden_death_vp() < r.scenario_rules.sudden_death_vp());
    assert_eq!(total.scenario_rules.sudden_death_vp(), None);
    assert!(total.scenario_rules.cities_on());
    let j = RulesConfig::parse_arg(
        r#"{"preset": "napoleonic-europe", "scenario_rules": {"length": "short"}}"#,
    )
    .unwrap();
    assert_eq!(j, short);
    // An explicit threshold overrides the length (experiments, older logs).
    let j = RulesConfig::parse_arg(
        r#"{"preset": "napoleonic-europe-total", "scenario_rules": {"victory_vp": 9}}"#,
    )
    .unwrap();
    assert_eq!(j.scenario_rules.sudden_death_vp(), Some(9));
    assert!(RulesConfig::parse_arg(
        r#"{"preset": "napoleonic-europe", "scenario_rules": {"length": "long"}}"#
    )
    .is_err());
}

#[test]
fn total_domination_has_no_sudden_death_but_places_by_vp() {
    let mut s = game_with(|r| {
        r.scenario_rules.length = Some(engine::rules::GameLength::Total);
        r.max_rounds = 2;
    });
    let france = seat(&s, "France");
    for t in [
        "Papal States",
        "Naples",
        "Bavaria",
        "Denmark",
        "Warsaw",
        "Brandenburg",
        "Austria",
        "Muscovy",
    ] {
        give(&mut s, t, france);
    }
    assert_eq!(s.vp(france), 11);
    let mut dice = RngDice::for_game(3);
    pass_until(&mut s, &mut dice, |_| false);
    let r = s.result.clone().unwrap();
    assert_eq!(
        (r.reason, r.placements[0], r.rounds),
        (EndReason::TurnLimit, france, 3)
    );
}

fn unrest_game() -> GameState {
    game_with(|r| r.scenario_rules.unrest = true)
}

/// Plays first-legal moves (placing everything, never appeasing) to the start of `p`'s next
/// Reinforce phase, collecting events.
fn pass_to(s: &mut GameState, dice: &mut RngDice, p: PlayerId, ev: &mut Vec<Event>) {
    loop {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        assert!(!matches!(a, Action::Appease { .. }));
        s.apply(a, dice, ev).unwrap();
        if s.current == p && s.phase == Phase::Reinforce || s.is_over() {
            return;
        }
    }
}

fn revolts(ev: &[Event]) -> Vec<(TerritoryId, u32)> {
    ev.iter()
        .filter_map(|e| match e {
            Event::Revolt { territory, lost, .. } => Some((*territory, *lost)),
            _ => None,
        })
        .collect()
}

#[test]
fn unrest_is_off_by_default_and_rebels_sleep() {
    let mut s = new_game();
    let britain = seat(&s, "Britain");
    let rebels = seat(&s, "Radicals");
    let sc = s.scenario.clone().unwrap();
    assert_eq!(sc.seats(), 20);
    assert!(sc.rebels[rebels as usize] && s.is_minor(rebels));
    assert_eq!(sc.unrest[britain as usize].as_ref().unwrap().1, rebels);
    assert_eq!(sc.home[rebels as usize], sc.home[britain as usize]);
    assert!(!s.alive[rebels as usize]);
    assert_eq!(s.territory_count[rebels as usize], 0);
    let mut dice = RngDice::for_game(1);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    pass_to(&mut s, &mut dice, britain, &mut ev);
    assert!(!ev.iter().any(|e| matches!(e, Event::Unrest { .. } | Event::Revolt { .. })));
    assert_eq!(s.unrest[britain as usize], 0);
    assert!(!s.legal_actions().iter().any(|a| matches!(a, Action::Appease { .. })));
    // Rebels never get a turn.
    assert!(!ev.iter().any(|e| matches!(e, Event::TurnStarted { player, .. } if *player == rebels)));
}

#[test]
fn unrest_rises_each_british_turn_and_appeasing_lowers_it() {
    let mut s = unrest_game();
    let britain = seat(&s, "Britain");
    let mut dice = RngDice::for_game(1);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    // Britain (8) doesn't lead France (9) at the start: a rise of 1, at the start of its turn.
    assert!(ev.contains(&Event::Unrest { player: britain, rise: 1, level: 1, leader: false, home: false, invaded: false, passive: false }), "{ev:?}");
    assert_eq!(s.unrest[britain as usize], 1);
    assert_eq!(s.unrest_rise(britain), 1);
    assert_eq!(s.appease_needed(britain), 0);
    let legal = s.legal_actions();
    assert!(legal.contains(&Action::Appease { amount: 1 }), "paying ahead is allowed");
    assert!(!legal.iter().any(|a| matches!(a, Action::Appease { amount } if *amount > 1)));
    ev.clear();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    assert_eq!(s.unrest[britain as usize], 2);
    // At the threshold (6) or above, paying brings it back under before the turn ends.
    s.unrest[britain as usize] = 7;
    assert_eq!(s.appease_needed(britain), 2);
    let legal = s.legal_actions();
    for amount in [1, 2, 7.min(s.pool)] {
        assert!(legal.contains(&Action::Appease { amount }), "{amount}");
    }
    assert!(s.check(&Action::Appease { amount: 0 }).is_err());
    assert!(s.check(&Action::Appease { amount: 8 }).is_err());
    let pool = s.pool;
    let mut ev = Vec::new();
    s.apply(Action::Appease { amount: 2 }, &mut dice, &mut ev).unwrap();
    assert_eq!(s.pool, pool - 2);
    assert_eq!(s.unrest[britain as usize], 5);
    assert!(ev.contains(&Event::Appeased { player: britain, amount: 2, level: 5 }));
    assert_eq!(s.appease_needed(britain), 0);
    // No revolt at the end of the turn; the next turn starts with a rise.
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    assert!(revolts(&ev).is_empty());
    assert!(s.unrest[britain as usize] > 5);
}

#[test]
fn unrest_rises_faster_for_the_income_leader() {
    let mut s = unrest_game();
    let britain = seat(&s, "Britain");
    s.reformed.iter_mut().for_each(|r| *r = true);
    for t in ["Holland", "Brabant and Flanders", "Andalusia", "Portugal", "Sardinia", "Sicily", "Naples", "Norway"] {
        give(&mut s, t, britain);
    }
    assert!(s.income_leader(britain));
    assert_eq!(s.unrest_rise(britain), 2);
    let mut dice = RngDice::for_game(1);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    assert!(ev.contains(&Event::Unrest { player: britain, rise: 2, level: 2, leader: true, home: false, invaded: false, passive: false }), "{ev:?}");
}

#[test]
fn revolt_hands_a_home_territory_without_a_marshal_to_the_rebels() {
    let mut picked = std::collections::BTreeSet::new();
    for seed in 0..12 {
        let run = |seed: u64| {
            let mut s = unrest_game();
            let britain = seat(&s, "Britain");
            let mut dice = RngDice::for_game(seed);
            let mut ev = Vec::new();
            pass_to(&mut s, &mut dice, britain, &mut ev);
            let cands = s.revolt_candidates(britain);
            // Not appeased at the threshold: a revolt at the end of the turn.
            s.unrest[britain as usize] = 6;
            ev.clear();
            pass_to(&mut s, &mut dice, britain, &mut ev);
            (s, cands, ev)
        };
        let (s, cands, ev) = run(seed);
        let britain = seat(&s, "Britain");
        let rebels = seat(&s, "Radicals");
        let names: Vec<&str> = cands.iter().map(|&t| s.map.territory_name(t)).collect();
        // Wellington and Stuart keep order in Southern England, Moore in Northern England.
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(!names.contains(&"Southern England") && !names.contains(&"Northern England"));
        let rv = revolts(&ev);
        assert_eq!(rv.len(), 1, "{ev:?}");
        let (t, lost) = rv[0];
        assert!(cands.contains(&t) && lost >= 1);
        assert!(ev.contains(&Event::Revolt { player: britain, rebels, territory: t, armies: 3, lost }));
        assert!(s.alive[rebels as usize]);
        // Unrest dropped to 0, then rose again at the start of Britain's next turn.
        assert_eq!(s.unrest[britain as usize], s.unrest_rise(britain).min(s.unrest[britain as usize]));
        assert!(s.unrest[britain as usize] <= 2);
        // The rebels woke up and played a minor turn (income 1: one home territory, halved up).
        assert!(ev.iter().any(|e| matches!(e, Event::TurnStarted { player, reinforcements: 1, .. } if *player == rebels)), "{ev:?}");
        assert!(s.owned_by(rebels).count() >= 1);
        picked.insert(t);
        // Same seed, same revolt.
        assert_eq!(run(seed).2, ev);
    }
    assert!(picked.len() >= 2, "revolts pick territories on the dice: {picked:?}");
}

#[test]
fn no_revolt_while_marshals_hold_every_home_territory() {
    let mut s = unrest_game();
    let britain = seat(&s, "Britain");
    let france = seat(&s, "France");
    for t in ["Scotland", "Ireland", "Wales"] {
        give(&mut s, t, france);
    }
    assert!(s.revolt_candidates(britain).is_empty());
    let mut dice = RngDice::for_game(1);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    s.unrest[britain as usize] = 7;
    ev.clear();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    assert!(revolts(&ev).is_empty());
    assert!(s.unrest[britain as usize] > 7, "unrest stays high");
}

#[test]
fn a_revolt_of_the_last_territory_eliminates_britain() {
    let mut s = unrest_game();
    let britain = seat(&s, "Britain");
    let rebels = seat(&s, "Radicals");
    let france = seat(&s, "France");
    let mut dice = RngDice::for_game(1);
    let mut ev = Vec::new();
    pass_to(&mut s, &mut dice, britain, &mut ev);
    // Britain keeps only Wales (no marshal: Wellington and Moore are away).
    for t in ["Scotland", "Ireland", "Southern England", "Northern England"] {
        give(&mut s, t, france);
    }
    s.marshals.iter_mut().filter(|m| m.owner == britain).for_each(|m| m.territory = None);
    s.unrest[britain as usize] = 6;
    s.pool = 0;
    s.phase = Phase::Attack;
    ev.clear();
    pass_to(&mut s, &mut dice, france, &mut ev);
    let wales = tid(&s, "Wales");
    assert_eq!(revolts(&ev).first().map(|r| r.0), Some(wales));
    assert!(ev.contains(&Event::Eliminated { player: britain, by: rebels, cards_taken: 0 }));
    assert!(!s.alive[britain as usize]);
    assert!(s.hands[britain as usize].is_empty());
    assert!(s.ships.iter().all(|x| x.owner != britain));
}

#[test]
fn random_games_with_unrest_finish_and_place_majors_only() {
    let mut revolts = 0;
    for seed in 0..10 {
        let mut s = unrest_game();
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed + 7);
        let mut steps = 0;
        while !s.is_over() && steps < 200_000 {
            let legal = s.legal_actions();
            let a = legal[rng.below(legal.len() as u32) as usize];
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            revolts += ev.iter().filter(|e| matches!(e, Event::Revolt { .. })).count();
            steps += 1;
        }
        assert!(s.is_over());
        let r = s.result.clone().unwrap();
        assert_eq!(r.placements.len(), 7);
        assert!(r.placements.iter().all(|&p| !s.is_minor(p)));
    }
    assert!(revolts > 0, "random play doesn't appease enough to avoid every revolt");
}

// ---------------------------------------------------------------- economy (round 5a)

fn economy(f: impl Fn(&mut RulesConfig)) -> GameState {
    game_with(|r| {
        r.region_bonuses = false;
        r.scenario_rules.province_income = true;
        f(r)
    })
}

#[test]
fn region_bonuses_can_be_switched_off() {
    let on = new_game();
    let off = game_with(|r| r.region_bonuses = false);
    let france = seat(&on, "France");
    // France: 11 territories (3) + France's region (6).
    assert_eq!(on.reinforcement(france), 9);
    assert_eq!(off.reinforcement(france), 3);
    assert!(!serde_json::to_string(&*on.rules).unwrap().contains("region_bonuses"));
    assert!(serde_json::to_string(&*off.rules).unwrap().contains("\"region_bonuses\":false"));
}

#[test]
fn province_income_pays_base_values_and_a_home_bonus() {
    let mut s = economy(|_| {});
    let want = [("France", 10), ("Britain", 5 + 3), ("Austria", 7), ("Prussia", 8), ("Russia", 8 - 2), ("Spain", 5 + 1), ("Ottomans", 8)];
    for (name, inc) in want {
        assert_eq!(s.reinforcement(seat(&s, name)), inc, "{name}");
    }
    for name in ["Sweden", "Denmark", "Bavaria", "Naples"] {
        assert_eq!(s.reinforcement(seat(&s, name)), 2, "{name}");
    }
    assert_eq!(s.reinforcement(seat(&s, "Sardinia")), 1);
    // Vienna (2) to France: Austria loses 2 plus a home half (5 -> 4 home: bonus 3 -> 2),
    // France gains only the base value.
    let (france, austria) = (seat(&s, "France"), seat(&s, "Austria"));
    give(&mut s, "Austria", france);
    assert_eq!(s.reinforcement(austria), 7 - 2 - 1);
    assert_eq!(s.reinforcement(france), 10 + 2);
    // A province worth 0 pays its conqueror nothing.
    give(&mut s, "Transylvania", france);
    assert_eq!(s.reinforcement(france), 12);
    assert_eq!(s.reinforcement(austria), 4);
    // A minor's income floor is its home bonus.
    let bavaria = seat(&s, "Bavaria");
    give(&mut s, "Bavaria", france);
    assert_eq!(s.reinforcement(bavaria), 1);
}

#[test]
fn city_recruiting_places_only_in_cities_at_double_cost_away() {
    let mut s = economy(|r| r.scenario_rules.city_recruiting = true);
    let france = seat(&s, "France");
    assert_eq!(s.current, france);
    assert_eq!(s.phase, Phase::Reinforce);
    let paris = tid(&s, "Île-de-France and Picardy");
    let aquitaine = tid(&s, "Aquitaine");
    let legal = s.legal_actions();
    assert!(legal.iter().any(|a| matches!(a, Action::Place { territory, .. } if *territory == paris)));
    assert!(!legal.iter().any(|a| matches!(a, Action::Place { territory, .. } if *territory == aquitaine)));
    assert!(s.check(&Action::Place { territory: aquitaine, count: 1 }).is_err());
    assert_eq!(s.recruit_factor(france, paris), Some(1));
    assert_eq!(s.recruit_factor(france, aquitaine), None);
    // Munich taken by France: a city outside home, each unit costs 2.
    give(&mut s, "Bavaria", france);
    let munich = tid(&s, "Bavaria");
    assert_eq!(s.recruit_factor(france, munich), Some(2));
    let pool = s.pool;
    assert_eq!(s.place_cap(munich), pool / 2);
    assert!(s.check(&Action::Place { territory: munich, count: pool / 2 + 1 }).is_err());
    let mut dice = RngDice::for_game(1);
    s.apply(Action::Place { territory: munich, count: 2 }, &mut dice, &mut ()).unwrap();
    assert_eq!(s.pool, pool - 4);
    // Ships: only next to an own city, away from enemy fleets: Brest on Biscay; the Adriatic
    // touches Lombardy (Milan) but the Tyrrhenian only Piedmont and Provence (Toulon); the
    // Western Mediterranean holds a Spanish fleet.
    assert_eq!(s.build_factor(sid(&s, "Bay of Biscay"), france), Some(1));
    assert_eq!(s.build_factor(sid(&s, "Western Mediterranean"), france), None);
    // Without city-only recruiting, any own coast will do.
    let mut t = economy(|_| {});
    let piedmont = tid(&t, "Piedmont");
    for z in [sid(&t, "Tyrrhenian Sea")] {
        assert!(t.can_build_in(z, france));
    }
    let spain = seat(&t, "Spain");
    give(&mut t, "Provence and Corsica", spain);
    assert!(t.can_build_in(sid(&t, "Tyrrhenian Sea"), france), "Piedmont's coast");
    let mut c = economy(|r| r.scenario_rules.city_recruiting = true);
    give(&mut c, "Provence and Corsica", spain);
    assert!(!c.can_build_in(sid(&c, "Tyrrhenian Sea"), france), "Piedmont is no city");
    let _ = piedmont;
}

#[test]
fn an_unspendable_pool_is_lost_under_city_recruiting() {
    // Without the treasury the pool is lost; with it (the preset's default) it is banked.
    for treasury in [false, true] {
        let mut s = economy(|r| {
            r.scenario_rules.city_recruiting = true;
            r.treasury.enabled = treasury;
        });
        let mut dice = RngDice::for_game(3);
        // Sweden without Stockholm holds no city: its pool can't be spent and it goes to attacking.
        let sweden = seat(&s, "Sweden");
        let russia = seat(&s, "Russia");
        give(&mut s, "Sweden", russia);
        let mut ev = Vec::new();
        while s.current != sweden && s.result.is_none() {
            let legal = s.legal_actions();
            let a = legal
                .iter()
                .copied()
                .find(|a| matches!(a, Action::Place { .. }))
                .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
                .unwrap_or(legal[0]);
            ev.clear();
            s.apply(a, &mut dice, &mut ev).unwrap();
        }
        assert_eq!(s.phase, Phase::Attack);
        assert_eq!(s.pool, 0);
        if treasury {
            assert!(ev.contains(&Event::Banked { player: sweden, amount: 1, treasury: 1, lost: 0 }), "{ev:?}");
            assert_eq!(s.treasury[sweden as usize], 1);
        } else {
            assert!(ev.contains(&Event::ReinforcementsLost { player: sweden, count: 1 }));
        }
    }
}

#[test]
fn cards_none_draws_no_cards() {
    let mut s = economy(|r| {
        r.card_bonus = cards::CardBonus::None;
        r.scenario_rules.city_recruiting = true;
    });
    let mut dice = RngDice::for_game(5);
    let mut rng = Rng::new(9);
    let mut steps = 0;
    while !s.is_over() && steps < 200_000 {
        let legal = s.legal_actions();
        let a = legal[rng.below(legal.len() as u32) as usize];
        s.check(&a).unwrap();
        s.apply(a, &mut dice, &mut ()).unwrap();
        assert!(s.hands.iter().all(|h| h.is_empty()));
        steps += 1;
    }
    assert!(s.is_over());
}

#[test]
fn random_games_with_the_new_economy_finish() {
    for seed in 0..6 {
        let mut s = economy(|r| {
            r.scenario_rules.city_recruiting = true;
            r.scenario_rules.unrest = seed % 2 == 0;
        });
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed + 11);
        let mut steps = 0;
        while !s.is_over() && steps < 200_000 {
            let legal = s.legal_actions();
            assert!(!legal.is_empty());
            let a = legal[rng.below(legal.len() as u32) as usize];
            if let Action::Place { territory, .. } = a {
                assert!(s.is_city(territory), "placement off the cities");
            }
            s.apply(a, &mut dice, &mut ()).unwrap();
            steps += 1;
        }
        assert!(s.is_over());
    }
}

/// Replays: marshal army sizes follow from the events alone (`army_moved`, `army_size`,
/// `marshal_placed`, `marshal_lost`), and `loaded` says which unit types boarded.
#[test]
fn army_sizes_and_loaded_types_replay_from_events() {
    for seed in 0..4 {
        let mut s = economy(|r| r.scenario_rules.city_recruiting = seed % 2 == 0);
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed + 21);
        let mut size: Vec<u32> = s.marshals.iter().map(|m| m.units).collect();
        let mut loads = 0;
        for _ in 0..30_000 {
            if s.is_over() {
                break;
            }
            let legal = s.legal_actions();
            let a = legal[rng.below(legal.len() as u32) as usize];
            let before: Vec<Kinds> = (0..s.owner.len() as TerritoryId).map(|t| s.kinds_at(t)).collect();
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            for e in &ev {
                match *e {
                    Event::ArmyMoved { marshal, count, .. } => size[marshal as usize] = count,
                    Event::ArmySize { marshal, units, kinds, .. } => {
                        size[marshal as usize] = units;
                        assert_eq!(kinds.map(|k| k.iter().sum::<u32>()), Some(units));
                    }
                    Event::MarshalPlaced { marshal, units, .. } => size[marshal as usize] = units,
                    Event::MarshalLost { marshal, .. } | Event::MarshalLostAtSea { marshal, .. } => size[marshal as usize] = 0,
                    Event::Embarked { marshal, count, .. } | Event::ArmyLanded { marshal, count, .. } => size[marshal as usize] = count,
                    Event::Loaded { count, units, .. } => {
                        let k = units.expect("typed");
                        assert_eq!(k.iter().sum::<u32>(), count);
                        loads += 1;
                    }
                    _ => {}
                }
            }
            // What boarded (all `loaded` of the action together) left its territory.
            let mut boarded: std::collections::HashMap<TerritoryId, Kinds> = std::collections::HashMap::new();
            for e in &ev {
                if let Event::Loaded { from, units: Some(k), .. } = *e {
                    units::add(boarded.entry(from).or_insert([0; 3]), &k);
                }
            }
            for (from, k) in boarded {
                let mut want = before[from as usize];
                units::sub(&mut want, &s.kinds_at(from));
                assert_eq!(k, want);
            }
            for m in &s.marshals {
                if m.territory.is_some() {
                    assert_eq!(size[m.id as usize], m.units, "marshal {} after {a:?}: {ev:?}", m.id);
                }
            }
        }
        assert!(loads > 0 && s.is_over());
    }
}

#[test]
fn home_recruiting_and_away_cost_options() {
    let mut s = economy(|r| {
        r.scenario_rules.city_recruiting = true;
        r.scenario_rules.home_recruiting = true;
        r.scenario_rules.away_cost = 3;
    });
    let france = seat(&s, "France");
    let aquitaine = tid(&s, "Aquitaine");
    assert_eq!(s.recruit_factor(france, aquitaine), Some(1), "a home province recruits");
    give(&mut s, "Baden and the Palatinate", france);
    give(&mut s, "Bavaria", france);
    assert_eq!(s.recruit_factor(france, tid(&s, "Baden and the Palatinate")), None, "a conquest without a city doesn't");
    assert_eq!(s.recruit_factor(france, tid(&s, "Bavaria")), Some(3));
}

#[test]
fn a_minor_capital_fortress_holds_and_feeds_more() {
    let mut s = economy(|r| r.scenario_rules.minor_fortress = 3);
    let denmark = seat(&s, "Denmark");
    let copenhagen = tid(&s, "Denmark");
    let norway = tid(&s, "Norway");
    assert_eq!(s.capital_of(denmark), Some(copenhagen));
    assert_eq!(s.capital_of(seat(&s, "Sweden")), Some(tid(&s, "Sweden")), "Stockholm: a town, no VP");
    assert_eq!(s.fortress_bonus(copenhagen), 3);
    assert_eq!(s.fortress_bonus(norway), 0);
    let plain = economy(|_| {});
    assert_eq!(s.forage_limit(copenhagen), plain.forage_limit(copenhagen) + 3);
    assert_eq!(s.muster_room(copenhagen), plain.muster_room(copenhagen) + 3);
    // Taken by a major, it is no fortress.
    let prussia = seat(&s, "Prussia");
    give(&mut s, "Denmark", prussia);
    assert_eq!(s.fortress_bonus(copenhagen), 0);
}

#[test]
fn the_preset_has_the_round_5a_economy() {
    let r = RulesConfig::preset("napoleonic-europe").unwrap();
    assert!(!r.region_bonuses);
    assert_eq!(r.card_bonus, cards::CardBonus::None);
    assert!(r.scenario_rules.province_income && r.scenario_rules.minor_turtle);
    assert_eq!(r.scenario_rules.minor_fortress, 3);
    assert!(!r.scenario_rules.city_recruiting && !r.scenario_rules.unrest);
    // Since the balance round: fortresses, scaled income and the nation mechanics.
    assert!(r.scenario_rules.fortresses && r.scenario_rules.income_scale == 5);
    let nr = &r.nations;
    assert!(nr.uprisings && nr.decay && nr.defeat_reform && nr.subsidies && nr.treaties);
    assert_eq!(nr.relations, engine::politics::Relations::Historical);
    assert_eq!(nr.join_fraction, 0.25);
    let map = europe();
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    let s = GameState::new(map, Arc::new(r), n, 1);
    // France's first income: 53 points, 10 units (3 points carried to its next turn).
    assert_eq!(s.pool, 10);
    assert_eq!(s.province_points(seat(&s, "France")), 53);
    assert_eq!(s.reinforcement(seat(&s, "Bavaria")), 2);
}
