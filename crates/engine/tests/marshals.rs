//! Marshal ruleset tests (docs/rules-napoleonic.md, step 2): initial armies, mustering with
//! caps and spill, garrison limits, army marches and battles, experience and skills, lost
//! marshals, forage trains, and invariants over random games.

use engine::rules::{ForageRules, MarshalRules};
use engine::*;
use std::sync::Arc;

fn twin_seas() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn on() -> RulesConfig {
    RulesConfig { marshals: MarshalRules { enabled: true, ..Default::default() }, ..Default::default() }
}

/// The attacker wins every roll (or loses every roll).
struct Fixed(bool);
impl Dice for Fixed {
    fn roll(&mut self, att: u8, def: u8) -> (u8, u8) {
        if self.0 { (0, att.min(def)) } else { (att.min(def), 0) }
    }
    fn below(&mut self, _n: u32) -> u32 {
        0
    }
}

/// Two players on twin-seas: player 0 owns territory `a` and everything else except `b`,
/// which player 1 owns. All territories hold 2; marshals placed by the test.
fn duel(a: TerritoryId, b: TerritoryId) -> GameState {
    let mut s = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    for t in 0..s.map.num_territories() {
        s.owner[t] = 0;
        s.armies[t] = 2;
    }
    s.owner[b as usize] = 1;
    // A second territory for player 1, away from `a`, so taking `b` doesn't end the game.
    let c = (0..s.map.num_territories() as u16).rev().find(|&t| t != a && t != b && !s.map.adjacent(a, t)).unwrap();
    s.owner[c as usize] = 1;
    s.territory_count = vec![s.map.num_territories() as u32 - 2, 2];
    for m in s.marshals.iter_mut() {
        m.territory = Some(if m.owner == 0 { a } else { b });
        m.units = 0;
        m.moves_left = m.movement;
    }
    s.current = 0;
    s.phase = Phase::Attack;
    s.pool = 0;
    s
}

fn neighbours(s: &GameState) -> (TerritoryId, TerritoryId) {
    let a = 0;
    (a, s.map.neighbours(a)[0])
}

#[test]
fn marshals_start_on_the_largest_territories() {
    let s = GameState::new(twin_seas(), Arc::new(on()), 4, 7);
    assert_eq!(s.marshals.len(), 12);
    for p in 0..4u8 {
        let mine: Vec<&Marshal> = s.marshals.iter().filter(|m| m.owner == p).collect();
        assert_eq!(mine.len(), 3);
        for m in mine {
            let t = m.territory.unwrap();
            assert_eq!(s.owner[t as usize], p);
            assert!(m.units <= 18 && m.units < s.armies[t as usize]);
            assert_eq!((m.movement, m.supply), (1, 0));
        }
    }
    let off = GameState::new(twin_seas(), Arc::new(RulesConfig::default()), 4, 7);
    assert!(off.marshals.is_empty());
    assert!(!serde_json::to_string(&RulesConfig::default()).unwrap().contains("marshals"));
}

#[test]
fn mustering_fills_the_garrison_then_the_army_then_spills() {
    let mut s = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    for t in 0..s.map.num_territories() {
        s.owner[t] = 0;
        s.armies[t] = 1;
    }
    s.territory_count = vec![s.map.num_territories() as u32, 0];
    // One marshal of player 0 on territory 0 with 10 units (garrison 1); the others elsewhere.
    for m in s.marshals.iter_mut() {
        m.territory = Some(5);
        m.units = 0;
    }
    s.marshals[0].territory = Some(0);
    s.marshals[0].units = 10;
    s.armies[0] = 11;
    s.current = 0;
    s.phase = Phase::Reinforce;
    s.pool = 20;
    // Room on 0: garrison 6 - 1 = 5, army 18 - 10 = 8 -> 13; the other 7 spill.
    assert_eq!(s.muster_room(0), 13);
    let mut ev = Vec::new();
    s.apply(Action::Place { territory: 0, count: 20 }, &mut Fixed(true), &mut ev).unwrap();
    assert_eq!(s.armies[0], 24);
    assert_eq!(s.marshals[0].units, 18);
    assert_eq!(s.garrison(0), 6);
    let placed: Vec<(TerritoryId, u32)> = ev
        .iter()
        .filter_map(|e| match e {
            Event::Placed { territory, count, .. } => Some((*territory, *count)),
            _ => None,
        })
        .collect();
    assert_eq!(placed[0], (0, 13));
    assert_eq!(placed.iter().map(|x| x.1).sum::<u32>(), 20);
    // Spill goes to a neighbour first.
    assert!(s.map.adjacent(0, placed[1].0));
    assert_eq!(s.phase, Phase::Attack);
}

#[test]
fn reinforcements_with_no_room_anywhere_are_lost() {
    let mut s = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    for t in 0..s.map.num_territories() {
        s.owner[t] = 0;
        s.armies[t] = 6;
    }
    s.owner[1] = 1;
    s.territory_count = vec![s.map.num_territories() as u32 - 1, 1];
    for m in s.marshals.iter_mut() {
        m.territory = Some(if m.owner == 0 { 0 } else { 1 });
        m.units = 0;
    }
    // Player 0's three marshals on territory 0, each with room 18: room 54 there.
    s.current = 0;
    s.phase = Phase::Reinforce;
    s.pool = 60;
    let mut ev = Vec::new();
    s.apply(Action::Place { territory: 3, count: 60 }, &mut Fixed(true), &mut ev).unwrap();
    assert!(ev.contains(&Event::ReinforcementsLost { player: 0, count: 6 }));
    assert_eq!(s.armies[0], 60);
}

#[test]
fn garrisons_attack_and_fortify_one_step_within_caps() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = duel(a, b);
    // a: 9 units, an army of 5 -> garrison 4, all free to attack (the army holds a).
    s.armies[a as usize] = 9;
    s.marshals[0].units = 5;
    assert_eq!(s.attack_units(a), 4);
    s.marshals[0].units = 0;
    assert_eq!(s.attack_units(a), 8, "an empty army doesn't hold the territory");
    s.marshals[0].units = 5;
    s.armies[b as usize] = 1;
    let mut dice = Fixed(true);
    s.apply(Action::Blitz { from: a, to: b }, &mut dice, &mut ()).unwrap();
    // Occupy at most the garrison cap of 6 (asking for more is clamped).
    if let Phase::Occupy { .. } = s.phase {
        s.apply(Action::Occupy { count: 99 }, &mut dice, &mut ()).unwrap();
    }
    assert!(s.armies[b as usize] <= 6);
    assert_eq!(s.marshals[0].units, 5, "the army didn't take part");
    // The territory a garrison took this turn can't attack again.
    assert_eq!(s.attack_units(b), 0);
    // Fortify: one step only, up to the destination's garrison room.
    s.apply(Action::EndAttack, &mut dice, &mut ()).unwrap();
    let far = (0..s.map.num_territories() as u16).find(|&t| t != a && !s.map.adjacent(a, t) && s.owner[t as usize] == 0).unwrap();
    assert_eq!(s.phase, Phase::Fortify);
    assert!(s.check(&Action::Fortify { from: a, to: far, count: 1 }).is_err());
    let near = s.map.neighbours(a).iter().copied().find(|&t| t != b && s.owner[t as usize] == 0).unwrap();
    assert_eq!(s.fortify_max(a, near), s.attack_units(a).min(6 - s.garrison(near)));
}

#[test]
fn armies_march_up_to_their_movement_and_level_up() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = duel(a, b);
    let own = s.map.neighbours(a).iter().copied().find(|&t| t != b).unwrap();
    s.armies[a as usize] = 12;
    s.marshals[0].units = 10;
    let mut dice = Fixed(true);
    s.apply(Action::MarchArmy { marshal: 0, to: own }, &mut dice, &mut ()).unwrap();
    assert_eq!(s.marshals[0].territory, Some(own));
    assert_eq!((s.armies[a as usize], s.armies[own as usize]), (2, 12));
    assert!(s.check(&Action::MarchArmy { marshal: 0, to: a }).is_err(), "movement 1: one march a turn");
    // Win a battle: march back next turn and attack b.
    s.marshals[0].territory = Some(a);
    s.armies[a as usize] = 12;
    s.armies[own as usize] = 2;
    s.marshals[0].moves_left = 1;
    s.armies[b as usize] = 3;
    let mut ev = Vec::new();
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut dice, &mut ev).unwrap();
    assert_eq!(s.owner[b as usize], 0);
    assert_eq!(s.marshals[0].territory, Some(b));
    assert_eq!(s.marshals[0].units, 10);
    assert_eq!((s.marshals[0].wins, s.marshals[0].pending), (1, 1));
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyBattle { attacker: Some(0), attacker_won: true, .. })));
    // Player 1's marshals on b were caught there.
    assert!(s.marshals.iter().filter(|m| m.owner == 1).all(|m| m.territory.is_none()));
    let mut t = s.clone();
    t.apply(Action::LevelUp { marshal: 0, skill: Skill::Movement }, &mut dice, &mut ()).unwrap();
    assert_eq!((t.marshals[0].movement, t.marshals[0].pending), (2, 0));
    assert!(t.check(&Action::LevelUp { marshal: 0, skill: Skill::Supply }).is_err(), "no level left");
}

#[test]
fn a_destroyed_army_loses_its_marshal_who_returns_later() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = duel(a, b);
    s.armies[a as usize] = 6;
    s.marshals[0].units = 5;
    s.armies[b as usize] = 10;
    s.marshals[3].units = 8; // player 1's first marshal defends b
    let mut ev = Vec::new();
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Fixed(false), &mut ev).unwrap();
    assert_eq!(s.marshals[0].territory, None);
    assert!(ev.contains(&Event::MarshalLost { player: 0, marshal: 0, territory: a }));
    assert_eq!(s.marshals[3].wins, 1, "the defending marshal won");
    assert!(s.armies[a as usize] >= 1, "one unit stayed behind to hold the territory");
    // Back after `return_turns` of its owner's turns, on the owner's largest territory.
    let mut dice = RngDice::for_game(1);
    for _ in 0..(2 * s.rules.marshals.return_turns as usize) {
        if s.marshals[0].territory.is_some() {
            break;
        }
        // Pass turns quickly.
        loop {
            let legal = s.legal_actions();
            let a = if legal.contains(&Action::EndAttack) {
                Action::EndAttack
            } else if legal.contains(&Action::EndTurn) {
                Action::EndTurn
            } else {
                legal[0]
            };
            let turn = s.turn;
            s.apply(a, &mut dice, &mut ()).unwrap();
            if s.turn != turn || s.is_over() {
                break;
            }
        }
    }
    assert!(s.marshals[0].territory.is_some());
    assert_eq!(s.marshals[0].units, 0);
}

#[test]
fn a_marshals_train_adds_to_forage() {
    let rules = RulesConfig {
        forage: ForageRules { enabled: true, ..Default::default() },
        marshals: MarshalRules { enabled: true, ..Default::default() },
        ..Default::default()
    };
    let mut s = GameState::new(twin_seas(), Arc::new(rules), 2, 1);
    let t = s.marshals[0].territory.unwrap();
    let others: u32 = s.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| s.train(m)).sum();
    let base = s.forage_limit(t) - others;
    s.marshals[0].supply = 2;
    let after: u32 = s.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| s.train(m)).sum();
    assert_eq!(s.forage_limit(t), base + after);
    assert_eq!(s.train(&s.marshals[0]), 4 + 2 * 2);
}

/// Random play with marshals (and forage): totals stay consistent with the armies on them,
/// caps hold for armies, every territory keeps a unit, eliminated players' marshals leave.
#[test]
fn random_games_keep_marshal_invariants() {
    for seed in 0..12 {
        let rules = RulesConfig {
            forage: ForageRules { enabled: seed % 2 == 0, ..Default::default() },
            marshals: MarshalRules { enabled: true, ..Default::default() },
            ..Default::default()
        };
        let mut s = GameState::new(twin_seas(), Arc::new(rules), 4, seed);
        let mut dice = RngDice::for_game(seed);
        let mut r = Rng::new(seed);
        let mut marches = 0;
        while !s.is_over() && s.turn < 300 {
            let legal = s.legal_actions();
            let a = *r.choose(&legal).unwrap();
            marches += matches!(a, Action::MarchArmy { .. }) as u32;
            s.apply(a, &mut dice, &mut ()).unwrap();
            for t in 0..s.map.num_territories() as u16 {
                assert!(s.army_units_at(t) <= s.armies[t as usize], "army units within totals");
                if !matches!(s.phase, Phase::Occupy { .. }) {
                    assert!(s.armies[t as usize] >= 1);
                }
            }
            for m in &s.marshals {
                assert!(m.units <= 18);
                if let Some(t) = m.territory {
                    assert_eq!(s.owner[t as usize], m.owner, "marshals stand on their owner's land");
                    assert!(s.alive[m.owner as usize]);
                }
            }
        }
        assert!(marches > 0);
    }
}
