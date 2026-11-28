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
    assert!(ev.contains(&Event::MarshalLost { player: 0, marshal: 0, territory: a, fate: None }));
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

/// Random play with army battles (marshals, forage, joining, retreats): the same invariants.
#[test]
fn random_battle_games_keep_invariants() {
    for seed in 0..40 {
        let rules = RulesConfig {
            forage: ForageRules { enabled: seed % 2 == 0, ..Default::default() },
            marshals: MarshalRules { enabled: true, ..Default::default() },
            battles: engine::rules::BattleRules { enabled: true, ..Default::default() },
            ..Default::default()
        };
        let mut s = GameState::new(twin_seas(), Arc::new(rules), 4, seed);
        let mut dice = RngDice::for_game(seed);
        let mut r = Rng::new(seed);
        while !s.is_over() && s.turn < 300 {
            let legal = s.legal_actions();
            let a = *r.choose(&legal).unwrap();
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            for t in 0..s.map.num_territories() as u16 {
                assert!(s.army_units_at(t) <= s.armies[t as usize], "seed {seed}: army units within totals after {a:?} {ev:?}");
                if !matches!(s.phase, Phase::Occupy { .. }) {
                    assert!(s.armies[t as usize] >= 1, "seed {seed}: territory {t} empty after {a:?}: {ev:?}");
                }
            }
        }
    }
}

// ---------------------------------------------------------------- battles (step 3)

fn battles_on(mut s: GameState) -> GameState {
    let mut r = (*s.rules).clone();
    r.battles = engine::rules::BattleRules { enabled: true, ..Default::default() };
    s.rules = Arc::new(r);
    s
}

#[test]
fn army_battles_are_fought_in_rounds_until_a_side_falls() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = battles_on(duel(a, b));
    s.armies[a as usize] = 11;
    s.marshals[0].units = 10;
    s.armies[b as usize] = 8; // garrison only (player 1's armies stand on b with 0 units)
    let mut dice = Fixed(true);
    let mut ev = Vec::new();
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut dice, &mut ev).unwrap();
    // One round = 3 rolls; the attacker wins each (2 defender losses): 8 -> 2.
    assert_eq!(s.phase, Phase::Battle);
    assert_eq!(s.battle_strength(), (10, 2));
    assert_eq!(s.legal_actions(), vec![Action::ContinueBattle, Action::RetreatBattle]);
    ev.clear();
    s.apply(Action::ContinueBattle, &mut dice, &mut ev).unwrap();
    assert_eq!(s.owner[b as usize], 0);
    assert_eq!(s.marshals[0].territory, Some(b));
    assert_eq!(s.marshals[0].units, 10);
    assert!(s.battle.is_none());
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyBattle { attacker: Some(0), attacker_won: true, .. })));
}

#[test]
fn an_attacker_can_retreat_and_keeps_its_army_home() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = battles_on(duel(a, b));
    s.armies[a as usize] = 11;
    s.marshals[0].units = 10;
    s.armies[b as usize] = 20;
    let mut dice = Fixed(false);
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut dice, &mut ()).unwrap();
    assert_eq!(s.battle_strength(), (4, 20), "3 rolls, 2 attacker losses each");
    let mut ev = Vec::new();
    s.apply(Action::RetreatBattle, &mut dice, &mut ev).unwrap();
    assert_eq!(s.phase, Phase::Attack);
    assert_eq!(s.marshals[0].territory, Some(a));
    assert_eq!(s.marshals[0].units, 4, "these dice never hit in the free round or pursuit");
    assert_eq!(s.marshals[0].moves_left, 0);
    assert!(ev.iter().any(|e| matches!(e, Event::Retreat { attacker: true, .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyBattle { attacker_won: false, .. })));
}

#[test]
fn armies_next_to_the_battle_join_it() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = battles_on(duel(a, b));
    // Another army of player 0 next to b (not on a), and a defending army of player 1 next to b.
    let c = s.map.neighbours(b).iter().copied().find(|&t| t != a && s.owner[t as usize] == 0).unwrap();
    let d = s.map.neighbours(b).iter().copied().find(|&t| t != a && t != c).unwrap();
    s.owner[d as usize] = 1;
    s.territory_count = vec![s.territory_count[0] - 1, s.territory_count[1] + 1];
    s.armies[a as usize] = 6;
    s.marshals[0].units = 5;
    s.armies[c as usize] = 6;
    s.marshals[1].territory = Some(c);
    s.marshals[1].units = 5;
    s.armies[d as usize] = 4;
    s.marshals[4].territory = Some(d); // player 1's second marshal
    s.marshals[4].units = 3;
    s.armies[b as usize] = 3;
    let mut dice = Fixed(true);
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut dice, &mut ()).unwrap();
    // The attacker chooses: army 1 is within reach (one march from b).
    assert_eq!(s.phase, Phase::Join);
    assert_eq!(s.legal_actions(), vec![Action::JoinBattle { marshal: 1 }, Action::ContinueBattle]);
    let mut ev = Vec::new();
    s.apply(Action::JoinBattle { marshal: 1 }, &mut dice, &mut ev).unwrap();
    assert!(ev.contains(&Event::ArmyJoined { player: 0, marshal: 1, from: c, to: b, count: 5 }));
    // The defender's army at d joined by its standing rule (5 v 3 alone it would likely lose).
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyJoined { player: 1, marshal: 4, .. })));
    // 10 attackers (5 + 5) against 3 on b plus 3 joined from d. Losses fall on the joined army
    // first: after one round (6 defender losses) both are gone and b falls.
    assert_eq!(s.owner[b as usize], 0);
    assert_eq!(s.marshals[0].territory, Some(b));
    assert_eq!(s.marshals[1].territory, Some(c), "without forage the joined army stays home");
    assert_eq!((s.armies[c as usize], s.marshals[1].units), (6, 5));
    assert_eq!(s.armies[b as usize], 5, "only the lead army advanced");
    assert_eq!(s.marshals[4].territory, None, "the joined defending army was destroyed");
    assert!(s.armies[d as usize] >= 1);
}

#[test]
fn defenders_retreat_when_the_battle_is_lost() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = battles_on(duel(a, b));
    // Player 1 owns a refuge next to b.
    let r = s.map.neighbours(b).iter().copied().find(|&t| t != a).unwrap();
    s.owner[r as usize] = 1;
    s.territory_count = vec![s.territory_count[0] - 1, s.territory_count[1] + 1];
    s.armies[a as usize] = 19;
    s.marshals[0].units = 18;
    s.armies[b as usize] = 9;
    s.marshals[3].units = 8; // garrison 1 on b
    let mut dice = Fixed(true);
    let mut ev = Vec::new();
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut dice, &mut ev).unwrap();
    // After a round b holds 3 (garrison gone, army 3): holding chance is tiny, so the army
    // withdraws to the refuge and b, now empty, falls.
    assert_eq!(s.marshals[3].territory, Some(r));
    assert!(ev.iter().any(|e| matches!(e, Event::Retreat { attacker: false, to: Some(t), .. } if *t == r)));
    assert_eq!(s.owner[b as usize], 0);
}

#[test]
fn a_destroyed_army_loses_its_marshal_killed_or_captured() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = battles_on(duel(a, b));
    s.armies[a as usize] = 3;
    s.marshals[0].units = 2;
    s.armies[b as usize] = 20;
    let mut ev = Vec::new();
    // These dice roll 1 for the fate: killed (returns after twice the usual wait).
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Fixed(false), &mut ev).unwrap();
    assert!(ev.contains(&Event::MarshalLost { player: 0, marshal: 0, territory: a, fate: Some(Fate::Killed) }));
    assert_eq!(s.marshals[0].away, 2 * s.rules.marshals.return_turns);
}

#[test]
fn dead_marshals_stay_dead_with_the_rule() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    let mut s = battles_on(duel(a, b));
    let mut r = (*s.rules).clone();
    r.marshals.dead_stay_dead = true;
    s.rules = Arc::new(r);
    s.armies[a as usize] = 3;
    s.marshals[0].units = 2;
    s.armies[b as usize] = 20;
    let mut ev = Vec::new();
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Fixed(false), &mut ev).unwrap();
    assert!(ev.contains(&Event::MarshalLost { player: 0, marshal: 0, territory: a, fate: Some(Fate::Killed) }));
    assert_eq!(s.marshals[0].away, u8::MAX, "never returns");
    // Play on: the marshal never comes back.
    let mut dice = RngDice::for_game(3);
    for _ in 0..400 {
        if s.result.is_some() {
            break;
        }
        let a = s.legal_actions().iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)).unwrap_or(s.legal_actions()[0]);
        s.apply(a, &mut dice, &mut ()).unwrap();
        assert_eq!(s.marshals[0].territory, None);
    }
}

/// Under forage limits a joined army follows the lead into the conquered territory only if
/// the territory can feed it (its train included).
#[test]
fn joined_armies_follow_only_within_forage() {
    for (lead_units, follows) in [(3u32, true), (12, false)] {
        let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
        let (a, b) = neighbours(&s0);
        let mut s = battles_on(duel(a, b));
        let mut r = (*s.rules).clone();
        r.forage = ForageRules { enabled: true, ..Default::default() };
        s.rules = Arc::new(r);
        let c = s.map.neighbours(b).iter().copied().find(|&t| t != a && s.owner[t as usize] == 0).unwrap();
        s.armies[a as usize] = lead_units + 1;
        s.marshals[0].units = lead_units;
        s.armies[c as usize] = 4;
        s.marshals[1].territory = Some(c);
        s.marshals[1].units = 3;
        s.armies[b as usize] = 1;
        s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Fixed(true), &mut ()).unwrap();
        s.apply(Action::JoinBattle { marshal: 1 }, &mut Fixed(true), &mut ()).unwrap();
        assert_eq!(s.owner[b as usize], 0);
        assert_eq!(s.marshals[0].territory, Some(b));
        assert_eq!(s.marshals[1].territory == Some(b), follows, "lead {lead_units}: limit {}", s.forage_limit(b));
    }
}

/// Joining is the attacker's choice, and reach is marching reach: through own territory, up
/// to the marches the army has left this turn.
#[test]
fn joining_is_chosen_and_limited_to_marching_reach() {
    let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
    let (a, b) = neighbours(&s0);
    // A territory two steps from b through player 0's land (not adjacent to b).
    let far = (0..s0.map.num_territories() as u16)
        .find(|&t| t != a && t != b && !s0.map.adjacent(t, b) && s0.map.neighbours(t).iter().any(|&n| n != b && s0.map.adjacent(n, b)))
        .unwrap();
    for (movement, joinable) in [(1u8, false), (2, true)] {
        let mut s = battles_on(duel(a, b));
        s.armies[a as usize] = 6;
        s.marshals[0].units = 5;
        s.armies[far as usize] = 6;
        s.marshals[1].territory = Some(far);
        s.marshals[1].units = 5;
        s.marshals[1].movement = movement;
        s.marshals[1].moves_left = movement;
        s.armies[b as usize] = 9;
        s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Fixed(true), &mut ()).unwrap();
        assert_eq!(s.phase == Phase::Join, joinable, "movement {movement}");
        if joinable {
            // Declining: start without it; it keeps its units at home.
            s.apply(Action::ContinueBattle, &mut Fixed(true), &mut ()).unwrap();
            assert_eq!(s.armies[far as usize], 6);
            assert!(s.battle.as_ref().is_none_or(|bt| bt.attackers.len() == 1));
        }
    }
    // An army that has used its marches this turn can't join.
    let mut s = battles_on(duel(a, b));
    let c = s.map.neighbours(b).iter().copied().find(|&t| t != a && s.owner[t as usize] == 0).unwrap();
    s.armies[a as usize] = 6;
    s.marshals[0].units = 5;
    s.armies[c as usize] = 6;
    s.marshals[1].territory = Some(c);
    s.marshals[1].units = 5;
    s.marshals[1].moves_left = 0;
    s.armies[b as usize] = 9;
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Fixed(true), &mut ()).unwrap();
    assert_ne!(s.phase, Phase::Join);
}

/// The defender's armies join only while it would otherwise likely lose.
#[test]
fn defenders_join_only_when_needed() {
    for (on_b, joins) in [(2u32, true), (30, false)] {
        let s0 = GameState::new(twin_seas(), Arc::new(on()), 2, 1);
        let (a, b) = neighbours(&s0);
        let mut s = battles_on(duel(a, b));
        let d = s.map.neighbours(b).iter().copied().find(|&t| t != a).unwrap();
        s.owner[d as usize] = 1;
        s.territory_count = vec![s.territory_count[0] - 1, s.territory_count[1] + 1];
        s.armies[a as usize] = 9;
        s.marshals[0].units = 8;
        s.armies[d as usize] = 6;
        s.marshals[4].territory = Some(d);
        s.marshals[4].units = 5;
        s.armies[b as usize] = on_b;
        let mut ev = Vec::new();
        s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Fixed(false), &mut ev).unwrap();
        assert_eq!(ev.iter().any(|e| matches!(e, Event::ArmyJoined { player: 1, .. })), joins, "{on_b} on b");
    }
}

