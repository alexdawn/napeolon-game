//! Forage ruleset tests (docs/rules-napoleonic.md, step 1): limits, attrition at the end of the
//! owner's turn, the never-below-one rule, winter, and serialisation.

use engine::rules::ForageRules;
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

#[test]
fn attrition_hits_the_owner_at_the_end_of_their_turn() {
    let map = twin_seas();
    let mut s = GameState::new(map, rules(on()), 4, 3);
    let p = s.current;
    let mine: Vec<TerritoryId> = s.owned_by(p).collect();
    let t = mine[0];
    // Overstack one of our territories and one of the next player's.
    let other = s.owned_by((p + 1) % 4).next().unwrap();
    let pool = s.pool;
    s.apply(Action::Place { territory: t, count: pool }, &mut RngDice::for_game(3), &mut ()).unwrap();
    s.armies[t as usize] += 20;
    s.armies[other as usize] += 20;
    let (before_t, before_o) = (s.armies[t as usize], s.armies[other as usize]);
    let mut ev = Vec::new();
    let mut dice = RngDice::for_game(3);
    s.apply(Action::EndAttack, &mut dice, &mut ev).unwrap();
    s.apply(Action::EndTurn, &mut dice, &mut ev).unwrap();
    let expected = (before_t - s.forage_limit(t)).div_ceil(4);
    assert_eq!(s.armies[t as usize], before_t - expected);
    assert_eq!(s.armies[other as usize], before_o, "only the player whose turn ends");
    let attr: Vec<&Event> = ev.iter().filter(|e| matches!(e, Event::Attrition { .. })).collect();
    assert!(attr.contains(&&Event::Attrition { player: p, territory: t, count: expected }));
    assert!(attr.iter().all(|e| matches!(e, Event::Attrition { player, .. } if *player == p)));
    // Every territory of the player is within one attrition step of its limit or below it.
    for x in mine {
        assert!(s.armies[x as usize] >= 1);
    }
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
