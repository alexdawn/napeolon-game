//! The battle-rules round (`docs/europe.md`, "Battle rules"): infantry attack values as rule
//! options, the marshal die, and garrison attacks fought as army battles.

use engine::rules::{BattleRules, ForageRules, MarshalRules, UnitRules};
use engine::units::{self, ART, CAV};
use engine::*;
use std::sync::Arc;

fn twin_seas() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn rules(garrison: bool) -> RulesConfig {
    RulesConfig {
        marshals: MarshalRules { enabled: true, ..Default::default() },
        battles: BattleRules { enabled: true, garrison, ..Default::default() },
        units: UnitRules { enabled: true, ..Default::default() },
        ..Default::default()
    }
}

/// Every die shows `face` (1-6): a unit of value `v` hits when `face <= v`.
struct Face(u32);
impl Dice for Face {
    fn roll(&mut self, att: u8, def: u8) -> (u8, u8) {
        (att.min(def), 0)
    }
    fn below(&mut self, n: u32) -> u32 {
        (self.0 - 1).min(n - 1)
    }
    fn fleet_hits(&mut self, n: u32, hit_on: u8) -> u32 {
        // Hitting on `hit_on` or more on a d6 is the A&A value `7 - hit_on` or less.
        if self.0 <= 7 - hit_on as u32 { n } else { 0 }
    }
}

/// Player 0 owns everything but `b` (player 1) and a far territory (player 1). Every territory
/// holds 2 infantry; marshals stand on `a` / `b` with empty armies.
fn duel(r: RulesConfig, a: TerritoryId, b: TerritoryId) -> GameState {
    let mut s = GameState::new(twin_seas(), Arc::new(r), 2, 1);
    for t in 0..s.map.num_territories() {
        s.owner[t] = 0;
        s.armies[t] = 2;
        s.cavalry[t] = 0;
        s.artillery[t] = 0;
    }
    s.owner[b as usize] = 1;
    let c = (0..s.map.num_territories() as u16).rev().find(|&t| t != a && t != b && !s.map.adjacent(a, t)).unwrap();
    s.owner[c as usize] = 1;
    s.territory_count = vec![s.map.num_territories() as u32 - 2, 2];
    for m in s.marshals.iter_mut() {
        m.territory = Some(if m.owner == 0 { a } else { b });
        m.set_kinds(&[0; 3]);
        m.moves_left = m.movement;
    }
    s.current = 0;
    s.phase = Phase::Attack;
    s.pool = 0;
    s
}

fn set(s: &mut GameState, t: TerritoryId, k: Kinds) {
    s.armies[t as usize] = units::total(&k);
    s.cavalry[t as usize] = k[CAV];
    s.artillery[t as usize] = k[ART];
}

fn b_of() -> TerritoryId {
    twin_seas().neighbours(0)[0]
}

/// Defender losses of the first battle round of army 0 (4 infantry) attacking `b` (8 infantry).
fn first_round_defender_losses(r: RulesConfig, face: u32) -> u32 {
    let b = b_of();
    let mut s = duel(r, 0, b);
    set(&mut s, 0, [5, 0, 0]);
    s.marshals[0].set_kinds(&[4, 0, 0]);
    set(&mut s, b, [8, 0, 0]);
    s.marshals[3].set_kinds(&[7, 0, 0]);
    let mut ev = Vec::new();
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Face(face), &mut ev).unwrap();
    ev.iter()
        .find_map(|e| match e {
            Event::Battle { defender_losses, .. } => Some(*defender_losses),
            _ => None,
        })
        .unwrap()
}

#[test]
fn infantry_attack_value_is_a_rule() {
    // A face of 2 hits at value 2, not 1.
    assert_eq!(first_round_defender_losses(rules(false), 2), 0);
    let mut r = rules(false);
    r.units.infantry_attack = 2;
    assert_eq!(first_round_defender_losses(r.clone(), 2), 4);
    // Estimates follow the rule.
    let s = GameState::new(twin_seas(), Arc::new(r), 2, 1);
    assert!(units::p_win_with(&[6, 0, 0], &[4, 0, 0], true, &s.combat()) > units::p_win(&[6, 0, 0], &[4, 0, 0], true) + 0.1);
}

#[test]
fn marshal_die_rolls_at_cavalry_values() {
    // A face of 3 hits only at value 3: the attacking marshal's die (infantry attack at 1).
    assert_eq!(first_round_defender_losses(rules(false), 3), 0);
    let mut r = rules(false);
    r.units.marshal_die = true;
    assert_eq!(first_round_defender_losses(r.clone(), 3), 1);
    // The defending marshal's die is at 2: a face of 2 hits for the defender's 3 infantry and
    // its marshal (4 attacker losses).
    let b = b_of();
    let mut s = duel(r, 0, b);
    set(&mut s, 0, [13, 0, 0]);
    s.marshals[0].set_kinds(&[12, 0, 0]);
    set(&mut s, b, [3, 0, 0]);
    s.marshals[3].set_kinds(&[2, 0, 0]);
    let mut ev = Vec::new();
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut Face(2), &mut ev).unwrap();
    let al = ev.iter().find_map(|e| match e {
        Event::Battle { attacker_losses, .. } => Some(*attacker_losses),
        _ => None,
    });
    assert_eq!(al, Some(4));
}

#[test]
fn garrison_attack_opens_a_battle_with_retreat() {
    let b = b_of();
    let mut s = duel(rules(true), 0, b);
    // Player 0's marshals stand elsewhere, so no army can join.
    let away = s.map.neighbours(0).iter().copied().find(|&t| t != b).unwrap();
    for m in s.marshals.iter_mut().filter(|m| m.owner == 0) {
        m.territory = Some(away);
        m.moves_left = 0;
    }
    set(&mut s, 0, [7, 0, 0]);
    set(&mut s, b, [6, 0, 0]);
    // Only `blitz` is offered for garrisons; `attack` is accepted as the same.
    let legal = s.legal_actions();
    assert!(legal.contains(&Action::Blitz { from: 0, to: b }));
    assert!(!legal.iter().any(|a| matches!(a, Action::Attack { .. })));
    // Nothing hits in round 1: the attacker decides.
    s.apply(Action::Attack { from: 0, to: b, dice: 3 }, &mut Face(6), &mut ()).unwrap();
    assert_eq!(s.phase, Phase::Battle);
    assert_eq!(s.battle.as_ref().unwrap().garrison, Some([6, 0, 0]));
    assert_eq!(s.battle_strength(), (6, 6));
    assert!(s.legal_actions().contains(&Action::RetreatBattle));
    // Retreat: a free round of the defenders' fire (face 2 hits at defence 2).
    let mut ev = Vec::new();
    s.apply(Action::RetreatBattle, &mut Face(2), &mut ev).unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Pursuit { territory: 0, count: 6, .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::Retreat { attacker: true, .. })));
    assert_eq!(s.kinds_at(0), [1, 0, 0]);
    assert_eq!(s.phase, Phase::Attack);
    assert!(s.battle.is_none());
    // The garrison fought this turn: it can't attack again.
    assert_eq!(s.attack_units(0), 0);
}

#[test]
fn garrison_battle_won_occupies_and_armies_join() {
    let b = b_of();
    let mut s = duel(rules(true), 0, b);
    // Player 0's first army stands next to `b` (on another territory) and may join.
    let side = s.map.neighbours(b).iter().copied().find(|&t| t != 0 && s.owner[t as usize] == 0).unwrap();
    for m in s.marshals.iter_mut().filter(|m| m.owner == 0) {
        m.territory = Some(side);
        m.moves_left = 0;
    }
    s.marshals[0].moves_left = 1;
    set(&mut s, side, [6, 0, 0]);
    s.marshals[0].set_kinds(&[5, 0, 0]);
    set(&mut s, 0, [4, 0, 1]);
    set(&mut s, b, [5, 0, 0]);
    s.marshals[3].set_kinds(&[4, 0, 0]);
    s.apply(Action::Attack { from: 0, to: b, dice: 3 }, &mut Face(1), &mut ()).unwrap();
    assert_eq!(s.phase, Phase::Join);
    assert!(s.legal_actions().contains(&Action::JoinBattle { marshal: 0 }));
    let mut ev = Vec::new();
    // Every die hits: the defenders fall in round 1; the garrison takes the defenders' hits.
    s.apply(Action::JoinBattle { marshal: 0 }, &mut Face(1), &mut ev).unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::Conquered { player: 0, .. })));
    assert_eq!(s.owner[b as usize], 0);
    // The joined army stays where it fought from (no forage rule); the garrison occupies.
    assert_eq!(s.marshals[0].territory, Some(side));
    assert!(s.marshals[3].territory.is_none(), "the defending marshal lost his army");
    match s.phase {
        Phase::Occupy { from: 0, to, .. } => assert_eq!(to, b),
        Phase::Attack => assert!(s.armies[b as usize] > 0),
        p => panic!("unexpected phase {p:?}"),
    }
}

/// Random play with garrison battles (and the marshal die and infantry attack 2): every
/// territory keeps a unit, armies stay within their territories, and replaying the typed events
/// reproduces every territory's composition.
#[test]
fn random_garrison_battle_games_keep_invariants_and_replay() {
    let mut garrison_battles = 0;
    let mut retreats = 0;
    for seed in 0..40 {
        let mut r = rules(true);
        r.forage = ForageRules { enabled: seed % 2 == 0, ..Default::default() };
        r.units.marshal_die = seed % 3 == 0;
        r.units.infantry_attack = 1 + (seed % 2) as u32;
        let mut s = GameState::new(twin_seas(), Arc::new(r), 4, seed);
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed);
        let n = s.map.num_territories();
        let mut mirror: Vec<Kinds> = (0..n as u16).map(|t| s.kinds_at(t)).collect();
        while !s.is_over() && s.turn < 300 {
            let legal = s.legal_actions();
            assert!(!legal.iter().any(|a| matches!(a, Action::Attack { .. })));
            let a = *rng.choose(&legal).unwrap();
            if matches!(a, Action::Blitz { .. }) {
                garrison_battles += 1;
            }
            retreats += (a == Action::RetreatBattle) as u32;
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            for e in &ev {
                replay(&mut mirror, e);
            }
            if let Some(b) = &s.battle {
                if let Some(g) = &b.garrison {
                    assert!(units::within(g, &s.garrison_kinds(b.from)), "seed {seed}: garrison in battle within the garrison");
                }
            }
            for t in 0..n as u16 {
                if !matches!(s.phase, Phase::Occupy { .. }) {
                    assert!(s.armies[t as usize] >= 1, "seed {seed}: territory {t} empty after {a:?}: {ev:?}");
                }
                assert_eq!(mirror[t as usize], s.kinds_at(t), "seed {seed}: replay of {t} after {a:?}: {ev:?}");
                let mut armies = [0u32; 3];
                for m in s.marshals.iter().filter(|m| m.territory == Some(t)) {
                    units::add(&mut armies, &m.kinds());
                }
                assert!(units::within(&armies, &s.kinds_at(t)), "seed {seed}: armies within the territory's units at {t}");
            }
        }
    }
    assert!(garrison_battles > 100 && retreats > 10, "{garrison_battles} {retreats}");
}

fn replay(m: &mut [Kinds], e: &Event) {
    let sub = |m: &mut [Kinds], t: TerritoryId, k: &Kinds| units::sub(&mut m[t as usize], k);
    let add = |m: &mut [Kinds], t: TerritoryId, k: &Kinds| units::add(&mut m[t as usize], k);
    match e {
        Event::Placed { territory, count, unit, .. } => {
            let mut k = [0; 3];
            k[unit.map_or(0, |u| u.index())] = *count;
            add(m, *territory, &k);
        }
        Event::Battle { from, to, by_unit: Some(u), .. } => {
            sub(m, *from, &u.attacker);
            sub(m, *to, &u.defender);
        }
        Event::Moved { from, to, units: Some(k), .. } | Event::ArmyMoved { from, to, units: Some(k), .. } => {
            sub(m, *from, k);
            add(m, *to, k);
        }
        Event::ArmyLosses { territory, by_unit: Some(k), .. }
        | Event::Pursuit { territory, by_unit: Some(k), .. }
        | Event::Attrition { territory, by_unit: Some(k), .. } => sub(m, *territory, k),
        Event::Battle { .. } | Event::Moved { .. } | Event::ArmyMoved { .. } | Event::ArmyLosses { .. } | Event::Pursuit { .. } | Event::Attrition { .. } => {
            panic!("untyped event with unit types on: {e:?}")
        }
        _ => {}
    }
}
