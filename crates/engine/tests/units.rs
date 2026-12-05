//! Unit types (docs/rules-napoleonic.md, step 4): raising and rows, typed moves, typed
//! combat, attrition infantry first, and invariants (with a typed replay of the events) over
//! random games.

use engine::rules::{BattleRules, ForageRules, MarshalRules, UnitRules};
use engine::units::{self, ART, CAV, INF};
use engine::*;
use std::sync::Arc;

fn twin_seas() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn rules(forage: bool) -> RulesConfig {
    RulesConfig {
        forage: ForageRules { enabled: forage, ..Default::default() },
        marshals: MarshalRules { enabled: true, ..Default::default() },
        battles: BattleRules { enabled: true, ..Default::default() },
        units: UnitRules { enabled: true, ..Default::default() },
        ..Default::default()
    }
}

/// Every die hits (or none does).
struct AllHit(bool);
impl Dice for AllHit {
    fn roll(&mut self, att: u8, def: u8) -> (u8, u8) {
        (att.min(def), 0)
    }
    fn below(&mut self, _n: u32) -> u32 {
        0
    }
    fn fleet_hits(&mut self, n: u32, _hit_on: u8) -> u32 {
        if self.0 { n } else { 0 }
    }
}

/// Player 0 owns everything but `b` (player 1) and a far territory (player 1, so taking `b`
/// doesn't end the game). Every territory holds 2 infantry; marshals stand on `a` / `b` with
/// empty armies.
fn duel(a: TerritoryId, b: TerritoryId) -> GameState {
    let mut s = GameState::new(twin_seas(), Arc::new(rules(false)), 2, 1);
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

#[test]
fn raising_fills_the_garrison_then_army_rows_then_spills() {
    let mut s = duel(0, s_neighbour());
    s.phase = Phase::Reinforce;
    s.pool = 40;
    set(&mut s, 0, [6, 0, 0]);
    s.marshals[0].set_kinds(&[4, 0, 0]);
    // The other armies stand elsewhere.
    let away = s.map.neighbours(0).iter().copied().find(|&t| t != s_neighbour()).unwrap();
    s.marshals[1].territory = Some(away);
    s.marshals[2].territory = Some(away);
    // The army's cavalry row (6) first, then garrison room (4); 2 spill.
    let mut ev = Vec::new();
    s.apply(Action::Raise { territory: 0, unit: UnitKind::Cavalry, count: 12 }, &mut AllHit(true), &mut ev).unwrap();
    assert_eq!(s.pool, 40 - 24);
    assert_eq!(s.marshals[0].kinds(), [4, 6, 0]);
    assert_eq!(s.garrison_kinds(0), [2, 4, 0]);
    // Artillery goes into the army's row.
    s.apply(Action::Raise { territory: 0, unit: UnitKind::Artillery, count: 2 }, &mut AllHit(true), &mut ()).unwrap();
    assert_eq!(s.marshals[0].kinds(), [4, 6, 2]);
    let placed: u32 = ev.iter().filter_map(|e| match e {
        Event::Placed { unit: Some(UnitKind::Cavalry), count, .. } => Some(*count),
        _ => None,
    }).sum();
    assert_eq!(placed, 12);
    // Plain placement stays infantry (the garrison is full, so into the army).
    s.apply(Action::Place { territory: 0, count: 2 }, &mut AllHit(true), &mut ()).unwrap();
    assert_eq!(s.marshals[0].kinds(), [6, 6, 2]);
    // Not enough points for a raise.
    s.pool = 1;
    assert!(s.check(&Action::Raise { territory: 0, unit: UnitKind::Artillery, count: 1 }).is_err());
}

fn s_neighbour() -> TerritoryId {
    twin_seas().neighbours(0)[0]
}

#[test]
fn typed_fortify_and_occupy_take_any_mix_within_the_limits() {
    let b = s_neighbour();
    let mut s = duel(0, b);
    let to = s.map.neighbours(0).iter().copied().find(|&t| t != b).unwrap();
    set(&mut s, 0, [1, 2, 1]);
    s.phase = Phase::Fortify;
    // One unit stays (the infantry), so the three others may go in any mix.
    assert_eq!(s.attack_kinds(0), [0, 2, 1]);
    assert!(s.check(&Action::FortifyUnits { from: 0, to, units: [1, 0, 0] }).is_err());
    s.apply(Action::FortifyUnits { from: 0, to, units: [0, 2, 0] }, &mut AllHit(true), &mut ()).unwrap();
    assert_eq!(s.kinds_at(0), [1, 0, 1]);
    assert_eq!(s.kinds_at(to), [2, 2, 0]);

    // Occupation after a blitz that wipes out the defender.
    let mut s = duel(0, b);
    set(&mut s, 0, [6, 2, 1]);
    set(&mut s, b, [1, 0, 0]);
    s.apply(Action::Blitz { from: 0, to: b }, &mut AllHit(true), &mut ()).unwrap();
    // The salvo (1 gun) kills the defender: no losses, choose how many move.
    assert!(matches!(s.phase, Phase::Occupy { .. }));
    assert!(s.legal_actions().iter().any(|a| matches!(a, Action::OccupyUnits { .. })));
    s.apply(Action::OccupyUnits { units: [0, 2, 1] }, &mut AllHit(true), &mut ()).unwrap();
    assert_eq!(s.kinds_at(b), [0, 2, 1]);
    assert_eq!(s.kinds_at(0), [6, 0, 0]);
}

#[test]
fn army_battles_fire_a_salvo_then_ranged_and_melee_phases() {
    let b = s_neighbour();
    let mut s = duel(0, b);
    set(&mut s, 0, [9, 2, 2]);
    s.marshals[0].set_kinds(&[8, 2, 2]);
    set(&mut s, b, [5, 0, 0]);
    s.marshals[3].set_kinds(&[4, 0, 0]);
    let mut ev = Vec::new();
    // Every die hits: salvo 2 (defender to 3); ranged 2 (to 1); melee kills the rest, while the
    // defenders' 1 melee hit takes an attacking infantry.
    s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut AllHit(true), &mut ev).unwrap();
    let battle = ev.iter().find_map(|e| match e {
        Event::Battle { by_unit: Some(u), rolls, .. } => Some((*u, *rolls)),
        _ => None,
    });
    assert_eq!(battle, Some((UnitLosses { attacker: [1, 0, 0], defender: [5, 0, 0] }, 3)));
    assert_eq!(s.owner[b as usize], 0);
    assert_eq!(s.marshals[0].territory, Some(b));
    assert_eq!(s.marshals[0].kinds(), [7, 2, 2]);
    assert_eq!(s.kinds_at(0), [1, 0, 0]);
}

#[test]
fn only_cavalry_pursues_a_retreat() {
    let b = s_neighbour();
    for (cav, expect_pursuit) in [(0u32, false), (3, true)] {
        let mut s = duel(0, b);
        set(&mut s, 0, [13, 0, 0]);
        s.marshals[0].set_kinds(&[12, 0, 0]);
        set(&mut s, b, [12, cav, 0]);
        s.marshals[3].set_kinds(&[11, cav, 0]);
        // Nothing hits in round 1, so the attacker is still whole when it retreats.
        let mut dice = AllHit(false);
        s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut dice, &mut ()).unwrap();
        assert_eq!(s.phase, Phase::Battle);
        let mut ev = Vec::new();
        s.apply(Action::RetreatBattle, &mut AllHit(true), &mut ev).unwrap();
        let pursuit: u32 = ev.iter().filter_map(|e| match e {
            Event::Pursuit { pursuit, .. } => Some(*pursuit),
            _ => None,
        }).sum();
        assert_eq!(pursuit > 0, expect_pursuit, "cavalry {cav}");
        assert_eq!(s.phase, Phase::Attack);
    }
}

#[test]
fn attrition_takes_infantry_first() {
    let b = s_neighbour();
    let mut s = duel(0, b);
    let mut r = (*s.rules).clone();
    r.forage = ForageRules {
        enabled: true,
        base: 2,
        bonus_scale: 0.0,
        divisor: 1,
        attrition_timing: engine::rules::AttritionTiming::EndOfTurn,
        ..Default::default()
    };
    s.rules = Arc::new(r);
    let away = s.map.neighbours(0).iter().copied().find(|&t| t != b).unwrap();
    s.marshals[1].territory = Some(away);
    s.marshals[2].territory = Some(away);
    set(&mut s, 0, [8, 6, 6]);
    s.marshals[0].set_kinds(&[2, 6, 6]);
    let loss = 20u32.saturating_sub(s.forage_limit(0)).min(19);
    assert!(loss > 8);
    s.phase = Phase::Fortify;
    let mut ev = Vec::new();
    s.apply(Action::EndTurn, &mut AllHit(true), &mut ev).unwrap();
    let lost = ev.iter().find_map(|e| match e {
        Event::Attrition { territory: 0, by_unit, .. } => *by_unit,
        _ => None,
    });
    // All 8 infantry first (garrison and army), then artillery.
    assert_eq!(lost, Some([8, 0, loss - 8]));
    assert_eq!(s.marshals[0].kinds()[INF], 0);
}

/// Random play with unit types (raises, typed moves, battles, forage): the types stay
/// consistent, rows and caps hold, and replaying the typed events reproduces every
/// territory's composition (what the viewer and `arena features` rely on).
#[test]
fn random_unit_games_keep_invariants_and_replay() {
    let mut raised = 0;
    let mut typed_moves = 0;
    for seed in 0..60 {
        let mut s = GameState::new(twin_seas(), Arc::new(rules(seed % 2 == 0)), 4, seed);
        let mut dice = RngDice::for_game(seed);
        let mut r = Rng::new(seed);
        let n = s.map.num_territories();
        let mut mirror: Vec<Kinds> = (0..n as u16).map(|t| s.kinds_at(t)).collect();
        while !s.is_over() && s.turn < 300 {
            let legal = s.legal_actions();
            let a = *r.choose(&legal).unwrap();
            raised += matches!(a, Action::Raise { .. }) as u32;
            typed_moves += matches!(a, Action::OccupyUnits { .. } | Action::FortifyUnits { .. }) as u32;
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            for e in &ev {
                replay(&mut mirror, e);
            }
            for t in 0..n as u16 {
                if !matches!(s.phase, Phase::Occupy { .. }) {
                    assert!(s.armies[t as usize] >= 1, "seed {seed}: territory {t} empty after {a:?}: {ev:?}");
                }
                let k = s.kinds_at(t);
                assert_eq!(mirror[t as usize], k, "seed {seed}: replay of {t} after {a:?}: {ev:?}");
                let mut armies = [0u32; 3];
                for m in s.marshals.iter().filter(|m| m.territory == Some(t)) {
                    assert!(m.cavalry <= 6 && m.artillery <= 6 && m.units <= 18, "rows and cap");
                    units::add(&mut armies, &m.kinds());
                }
                assert!(units::within(&armies, &k), "seed {seed}: armies within the territory's units at {t}");
            }
            if let Some(b) = &s.battle {
                if s.phase == Phase::Battle {
                    for (i, x) in b.attackers.iter().enumerate() {
                        assert_eq!(x.2, units::total(&b.attacker_units[i]));
                        assert!(units::within(&b.attacker_units[i], &s.marshals[x.0 as usize].kinds()));
                    }
                }
            }
        }
    }
    assert!(raised > 0 && typed_moves > 0);
}

/// Army battle rounds log their combat phases (`battle.phases`): one per phase fought, the
/// dice each side rolled match its units at the start of the round's first phase, no more
/// hits than dice, and the losses never exceed the other side's hits; the round's losses add
/// up to the lead's and joined armies' typed losses.
#[test]
fn army_battle_rounds_log_their_phases() {
    let mut seen = 0;
    for seed in 0..40 {
        let mut s = GameState::new(twin_seas(), Arc::new(rules(seed % 2 == 0)), 4, seed);
        let mut dice = RngDice::for_game(seed);
        let mut r = Rng::new(seed);
        while !s.is_over() && s.turn < 300 {
            let legal = s.legal_actions();
            let a = *r.choose(&legal).unwrap();
            // A round pressed on (in the join phase more armies join before the first round).
            let before = (s.phase == Phase::Battle && a == Action::ContinueBattle).then(|| s.battle_kinds());
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            for e in &ev {
                let Event::Battle { rolls, phases, by_unit, landing: false, .. } = e else { continue };
                if phases.is_empty() {
                    continue;
                }
                seen += 1;
                assert_eq!(phases.len() as u32, *rolls);
                let (mut la, mut ld) = ([0u32; 3], [0u32; 3]);
                for ph in phases {
                    for (side, other) in [(&ph.attacker, &ph.defender), (&ph.defender, &ph.attacker)] {
                        assert!((0..4).all(|k| side.hits[k] <= side.dice[k]), "{ph:?}");
                        assert!(units::total(&side.lost) + side.walls <= other.hits.iter().sum::<u32>(), "{ph:?}");
                    }
                    let ranged = ph.phase != CombatPhase::Melee;
                    assert!(!ranged || (ph.attacker.dice[INF] + ph.attacker.dice[CAV] + ph.attacker.dice[3] == 0), "{ph:?}");
                    assert!(ranged || ph.attacker.dice[ART] == 0, "{ph:?}");
                    units::add(&mut la, &ph.attacker.lost);
                    units::add(&mut ld, &ph.defender.lost);
                }
                // The lead's losses are part of the attacking side's.
                let u = by_unit.unwrap();
                assert!(units::within(&u.attacker, &la) && units::within(&u.defender, &ld), "{u:?} vs {la:?} {ld:?}");
                if let Some((ka, kd)) = before {
                    let p0 = &phases[0];
                    let want = |k: &Kinds, ranged: bool| if ranged { [0, 0, k[ART]] } else { [k[INF], k[CAV], 0] };
                    let ranged = p0.phase != CombatPhase::Melee;
                    assert_eq!([p0.attacker.dice[0], p0.attacker.dice[1], p0.attacker.dice[2]], want(&ka, ranged), "attacker dice");
                    assert_eq!([p0.defender.dice[0], p0.defender.dice[1], p0.defender.dice[2]], want(&kd, ranged), "defender dice");
                }
            }
        }
    }
    assert!(seen > 20, "battle rounds with phases: {seen}");
}

fn replay(m: &mut [Kinds], e: &Event) {
    let sub = |m: &mut [Kinds], t: TerritoryId, k: &Kinds| units::sub(&mut m[t as usize], k);
    let add = |m: &mut [Kinds], t: TerritoryId, k: &Kinds| units::add(&mut m[t as usize], k);
    match e {
        Event::Placed { territory, count, unit, .. } => {
            let mut k = [0; 3];
            k[unit.map_or(INF, |u| u.index())] = *count;
            add(m, *territory, &k);
        }
        Event::Battle { from, to, by_unit: Some(u), .. } => {
            sub(m, *from, &u.attacker);
            sub(m, *to, &u.defender);
        }
        Event::Moved { from, to, units: Some(k), .. } => {
            sub(m, *from, k);
            add(m, *to, k);
        }
        Event::ArmyMoved { from, to, units: Some(k), .. } => {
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

/// `marshals.battle_dice`: the lead marshal adds that many melee dice per level gained.
#[test]
fn marshal_levels_add_battle_dice() {
    let b = s_neighbour();
    let mut losses = Vec::new();
    for bonus in [0u32, 1] {
        let mut s = duel(0, b);
        let mut r = (*s.rules).clone();
        r.marshals.battle_dice = bonus;
        s.rules = Arc::new(r);
        set(&mut s, 0, [4, 0, 0]);
        s.marshals[0].set_kinds(&[3, 0, 0]);
        s.marshals[0].movement = 2;
        s.marshals[0].supply = 1;
        s.marshals[0].moves_left = 2;
        set(&mut s, b, [8, 0, 0]);
        s.marshals[3].set_kinds(&[7, 0, 0]);
        assert_eq!(s.marshal_level(0), 2);
        assert_eq!(s.marshal_level(3), 0);
        let mut ev = Vec::new();
        s.apply(Action::MarchArmy { marshal: 0, to: b }, &mut AllHit(true), &mut ev).unwrap();
        let d = ev.iter().find_map(|e| match e {
            Event::Battle { defender_losses, .. } => Some(*defender_losses),
            _ => None,
        });
        losses.push(d.unwrap());
    }
    // Every die hits: 3 infantry dice, plus 2 bonus dice (level 2) with the rule.
    assert_eq!(losses, vec![3, 5]);
}
