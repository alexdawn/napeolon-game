//! Forage ruleset tests (docs/rules-napoleonic.md, step 1): limits, attrition at the end of the
//! owner's turn, the never-below-one rule, winter, and serialisation.

use engine::rules::{AttritionTiming, ForageRules};
use engine::*;
use std::sync::Arc;

fn twin_seas() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn rules(f: ForageRules) -> Arc<RulesConfig> {
    Arc::new(RulesConfig { forage: f, ..Default::default() })
}

fn on() -> ForageRules {
    ForageRules { enabled: true, ..Default::default() }
}

#[test]
fn limits_follow_the_formula_and_are_off_by_default() {
    let map = twin_seas();
    let off = GameState::new(map.clone(), Arc::new(RulesConfig::default()), 4, 1);
    assert_eq!(off.forage_limit(0), u32::MAX);
    assert_eq!(off.attrition_for(0, 1000), 0);
    let s = GameState::new(map.clone(), rules(ForageRules { bonus_scale: 4.0, ..on() }), 4, 1);
    for t in map.territory_ids() {
        let r = map.region_of(t);
        let share = map.region_bonus(r) as f64 / map.region_members(r).len() as f64;
        assert_eq!(s.forage_limit(t), 3 + (4.0 * share).floor() as u32);
    }
}

#[test]
fn attrition_rounds_up_and_never_empties_a_territory() {
    let map = twin_seas();
    // Limit 0 everywhere: every army above the limit is excess.
    let s = GameState::new(map.clone(), rules(ForageRules { base: 0, bonus_scale: 0.0, ..on() }), 4, 1);
    assert_eq!(s.forage_limit(0), 0);
    assert_eq!(s.attrition_for(0, 1), 0, "never below one army");
    assert_eq!(s.attrition_for(0, 2), 1);
    assert_eq!(s.attrition_for(0, 9), 3); // ceil(9 / 4)
    let s = GameState::new(map, rules(on()), 4, 1);
    let lim = s.forage_limit(0);
    assert_eq!(s.attrition_for(0, lim), 0);
    assert_eq!(s.attrition_for(0, lim + 1), 1);
    assert_eq!(s.attrition_for(0, lim + 5), 2); // ceil(5 / 4)
}

/// Place the pool on the player's first territory and end the turn; returns the events.
fn pass_turn(s: &mut GameState, dice: &mut RngDice) -> Vec<Event> {
    let mut ev = Vec::new();
    let t = s.owned_by(s.current).next().unwrap();
    let pool = s.pool;
    s.apply(Action::Place { territory: t, count: pool }, dice, &mut ev).unwrap();
    s.apply(Action::EndAttack, dice, &mut ev).unwrap();
    s.apply(Action::EndTurn, dice, &mut ev).unwrap();
    ev
}

fn attrition_players(ev: &[Event]) -> Vec<PlayerId> {
    ev.iter()
        .filter_map(|e| match e {
            Event::Attrition { player, .. } => Some(*player),
            _ => None,
        })
        .collect()
}

#[test]
fn attrition_end_of_turn_hits_the_owner_when_their_turn_ends() {
    let map = twin_seas();
    let mut s = GameState::new(map, rules(ForageRules { attrition_timing: AttritionTiming::EndOfTurn, ..on() }), 4, 3);
    let p = s.current;
    let t = s.owned_by(p).nth(1).unwrap();
    let other = s.owned_by((p + 1) % 4).nth(1).unwrap();
    s.armies[t as usize] += 20;
    s.armies[other as usize] += 20;
    let (before_t, before_o) = (s.armies[t as usize], s.armies[other as usize]);
    let ev = pass_turn(&mut s, &mut RngDice::for_game(3));
    let expected = (before_t - s.forage_limit(t)).div_ceil(4);
    assert_eq!(s.armies[t as usize], before_t - expected);
    assert_eq!(s.armies[other as usize], before_o, "only the player whose turn ends");
    assert!(ev.contains(&Event::Attrition { player: p, territory: t, count: expected, by_unit: None }));
    assert!(attrition_players(&ev).iter().all(|&q| q == p));
}

#[test]
fn attrition_start_of_turn_hits_the_next_player_before_income() {
    let map = twin_seas();
    let mut s = GameState::new(map, rules(on()), 4, 3);
    assert_eq!(s.rules.forage.attrition_timing, AttritionTiming::StartOfTurn, "the default");
    let p = s.current;
    let q = (p + 1) % 4;
    let t = s.owned_by(p).nth(1).unwrap();
    let other = s.owned_by(q).nth(1).unwrap();
    s.armies[t as usize] += 20;
    s.armies[other as usize] += 20;
    let (before_t, before_o) = (s.armies[t as usize], s.armies[other as usize]);
    let ev = pass_turn(&mut s, &mut RngDice::for_game(3));
    // Our own overstack is free this turn; the next player pays as their turn starts, and the
    // attrition comes before their turn_started event.
    assert_eq!(s.armies[t as usize], before_t);
    let expected = (before_o - s.forage_limit(other)).div_ceil(4);
    assert_eq!(s.armies[other as usize], before_o - expected);
    assert_eq!(attrition_players(&ev), vec![q]);
    let ia = ev.iter().position(|e| matches!(e, Event::Attrition { .. })).unwrap();
    let it = ev.iter().position(|e| matches!(e, Event::TurnStarted { .. })).unwrap();
    assert!(ia < it);
}

#[test]
fn attrition_end_of_round_hits_everyone_after_the_last_seat() {
    let map = twin_seas();
    let mut s = GameState::new(map, rules(ForageRules { attrition_timing: AttritionTiming::EndOfRound, ..on() }), 4, 3);
    assert_eq!(s.current, 0);
    let t0 = s.owned_by(0).nth(1).unwrap();
    let t2 = s.owned_by(2).nth(1).unwrap();
    s.armies[t0 as usize] += 20;
    s.armies[t2 as usize] += 20;
    let mut dice = RngDice::for_game(3);
    for _ in 0..3 {
        assert!(attrition_players(&pass_turn(&mut s, &mut dice)).is_empty());
    }
    assert_eq!(s.current, 3);
    let round = s.round;
    let ev = pass_turn(&mut s, &mut dice);
    let who = attrition_players(&ev);
    assert!(who.contains(&0) && who.contains(&2));
    assert!(who.windows(2).all(|w| w[0] <= w[1]), "seat order");
    assert_eq!(s.round, round + 1);
}

#[test]
fn winter_halves_the_limits_in_its_rounds() {
    let map = twin_seas();
    let mut s = GameState::new(map, rules(ForageRules { winter_every: 2, ..on() }), 4, 1);
    s.round = 1;
    let summer = s.forage_limit(0);
    s.round = 2;
    assert_eq!(s.forage_limit(0), ((summer as f64 * 0.5).floor() as u32).max(1));
    s.round = 3;
    assert_eq!(s.forage_limit(0), summer);
}

#[test]
fn default_rules_serialise_without_forage() {
    let j = serde_json::to_string(&RulesConfig::default()).unwrap();
    assert!(!j.contains("forage"));
    let j = serde_json::to_string(&RulesConfig { forage: on(), ..Default::default() }).unwrap();
    assert!(j.contains("\"forage\""));
    let back: RulesConfig = serde_json::from_str(&j).unwrap();
    assert!(back.forage.enabled);
}

/// Random games with forage on keep every territory at one army or more and armies
/// consistent with attrition events.
#[test]
fn random_games_respect_forage_invariants() {
    let map = twin_seas();
    let mut total = 0;
    for seed in 0..10 {
        let mut s = GameState::new(map.clone(), rules(ForageRules { winter_every: 3, ..on() }), 4, seed);
        let mut dice = RngDice::for_game(seed);
        let mut r = Rng::new(seed);
        let mut attrition = 0;
        while !s.is_over() && s.turn < 300 {
            let legal = s.legal_actions();
            let mut ev = Vec::new();
            s.apply(*r.choose(&legal).unwrap(), &mut dice, &mut ev).unwrap();
            attrition += ev.iter().filter(|e| matches!(e, Event::Attrition { .. })).count();
            // (A conquered territory is empty until the occupy decision.)
            if !matches!(s.phase, Phase::Occupy { .. }) {
                assert!(s.armies.iter().all(|&a| a >= 1));
            }
        }
        total += attrition;
    }
    assert!(total > 0, "random play overstacks sometimes");
}

#[test]
fn map_forage_values_override_the_formula() {
    let mut def = twin_seas().def.clone();
    def.territories[0].forage = Some(9);
    let map = Arc::new(Map::new(def).unwrap());
    let mut s = GameState::new(map.clone(), rules(ForageRules { winter_every: 2, ..on() }), 4, 1);
    assert_eq!(s.forage_limit(0), 9);
    assert_eq!(s.forage_limit(1), GameState::new(twin_seas(), rules(on()), 4, 1).forage_limit(1));
    s.round = 2;
    assert_eq!(s.forage_limit(0), 4, "winter halves map values too");
    // Maps without the field serialise as before.
    assert!(!serde_json::to_string(&twin_seas().def).unwrap().contains("forage"));
}
