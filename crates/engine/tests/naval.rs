//! Naval ruleset tests (docs/rules-naval.md): building, loading, moving, naval combat,
//! amphibious assaults, and invariants over random games on a map with seas.

use engine::*;
use std::sync::Arc;

fn naval_map() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

// Twin Seas Naval ids used below.
const HORSEFIELD: u16 = 18; // coast of the Northern Gulf
const KHANATE: u16 = 20; // coast of the Northern Gulf
const JADEPORT: u16 = 22; // Far East island, coast of the Northern Gulf
const LOTUS_BAY: u16 = 23; // Far East island, Northern Gulf and Eastern Sound
const DRAGON_ISLE: u16 = 24; // Far East island
const FAR_EAST: [u16; 3] = [JADEPORT, LOTUS_BAY, DRAGON_ISLE];
const NORTHERN_GULF: u16 = 5;
const EASTERN_SOUND: u16 = 4;
const CORAL_STRAITS: u16 = 3;

/// Dice with fixed outcomes: in land battles the attacker wins every roll; in naval rounds
/// the attacker's fleets always hit and the defender's never do (or the reverse).
struct Fixed {
    attacker_hits: bool,
    calls: u32,
}
impl Dice for Fixed {
    fn roll(&mut self, att: u8, def: u8) -> (u8, u8) {
        (0, att.min(def))
    }
    fn below(&mut self, _n: u32) -> u32 {
        0
    }
    fn fleet_hits(&mut self, fleets: u32, _hit_on: u8) -> u32 {
        // Called once for the attacker, then once for the defender, each round.
        let attacker = self.calls.is_multiple_of(2);
        self.calls += 1;
        if attacker == self.attacker_hits { fleets } else { 0 }
    }
}

fn wins() -> Fixed {
    Fixed { attacker_hits: true, calls: 0 }
}

/// Two players: 1 holds the Far East islands (1 army each), 0 holds the rest (5 each).
/// Player 0 to move, in the reinforce phase with `pool` points.
fn position(pool: u32) -> GameState {
    let mut s = GameState::new(naval_map(), Arc::new(RulesConfig::default()), 2, 1);
    for t in 0..s.map.num_territories() as u16 {
        let enemy = FAR_EAST.contains(&t);
        s.owner[t as usize] = enemy as u8;
        s.armies[t as usize] = if enemy { 1 } else { 5 };
    }
    s.territory_count = vec![s.map.num_territories() as u32 - 3, 3];
    s.current = 0;
    s.phase = Phase::Reinforce;
    s.pool = pool;
    s
}

fn apply(s: &mut GameState, a: Action) -> Vec<Event> {
    let mut ev = Vec::new();
    s.apply(a, &mut wins(), &mut ev).unwrap_or_else(|e| panic!("{e}"));
    ev
}

/// Place the whole pool on Horsefield.
fn place_all(s: &mut GameState) {
    let count = s.pool;
    apply(s, Action::Place { territory: HORSEFIELD, count });
}

/// Finish the current player's turn: place the pool on their first territory, end attack and
/// end the turn.
fn pass_turn(s: &mut GameState) {
    let p = s.current;
    if s.pool > 0 {
        let t = s.owned_by(p).next().unwrap();
        apply(s, Action::Place { territory: t, count: s.pool });
    }
    apply(s, Action::EndAttack);
    apply(s, Action::EndTurn);
}

/// Pass a full round so it is player 0's turn again.
fn next_round(s: &mut GameState) {
    let me = s.current;
    pass_turn(s);
    while s.current != me {
        pass_turn(s);
    }
}

fn build(s: &mut GameState, zone: SeaId, ship_kind: ShipKind) -> ShipId {
    let id = s.next_ship_id;
    apply(s, Action::Build { zone, ship_kind });
    id
}

#[test]
fn building_costs_points_and_needs_an_own_coast() {
    let mut s = position(6);
    let legal = s.legal_actions();
    assert!(legal.contains(&Action::Build { zone: NORTHERN_GULF, ship_kind: ShipKind::Fleet }));
    // Player 0 has a coast on all six seas, so both kinds can be built in each.
    let builds = legal.iter().filter(|a| matches!(a, Action::Build { .. })).count();
    assert_eq!(builds, 2 * 6);
    let f = build(&mut s, NORTHERN_GULF, ShipKind::Fleet);
    assert_eq!(s.pool, 3);
    build(&mut s, NORTHERN_GULF, ShipKind::Transport);
    assert_eq!(s.pool, 2);
    build(&mut s, NORTHERN_GULF, ShipKind::Transport);
    assert_eq!(s.pool, 1);
    // A fleet (3) no longer fits in the pool; a transport (1) still does.
    assert!(s.check(&Action::Build { zone: NORTHERN_GULF, ship_kind: ShipKind::Fleet }).is_err());
    assert!(s.check(&Action::Build { zone: NORTHERN_GULF, ship_kind: ShipKind::Transport }).is_ok());
    apply(&mut s, Action::Place { territory: HORSEFIELD, count: 1 });
    assert_eq!(s.phase, Phase::Attack);
    // Built this turn: no moves yet.
    assert!(s.check(&Action::MoveShip { ship: f, to: EASTERN_SOUND }).is_err());
    assert!(!s.legal_actions().iter().any(|a| matches!(a, Action::MoveShip { .. })));
    next_round(&mut s);
    place_all(&mut s);
    assert!(s.check(&Action::MoveShip { ship: f, to: EASTERN_SOUND }).is_ok());

    // No building in a sea with enemy fleets, or one with no coast of your own.
    let mut s = position(6);
    s.current = 1;
    build(&mut s, NORTHERN_GULF, ShipKind::Fleet);
    s.current = 0;
    assert!(s.check(&Action::Build { zone: NORTHERN_GULF, ship_kind: ShipKind::Fleet }).is_err());
    for t in [HORSEFIELD, KHANATE] {
        s.owner[t as usize] = 1;
    }
    assert!(!s.can_build_in(NORTHERN_GULF, 0));
}

#[test]
fn loading_and_unloading_rules() {
    let mut s = position(1);
    let tr = build(&mut s, NORTHERN_GULF, ShipKind::Transport);
    assert_eq!(s.phase, Phase::Attack);
    // A fresh transport may load (it just can't move); capacity 2, one army stays behind.
    assert!(s.legal_actions().contains(&Action::Load { ship: tr, from: KHANATE, count: 2 }));
    assert!(s.legal_actions().contains(&Action::Load { ship: tr, from: KHANATE, count: 1 }));
    assert!(s.check(&Action::Load { ship: tr, from: KHANATE, count: 3 }).is_err());
    s.armies[HORSEFIELD as usize] = 2;
    assert!(s.check(&Action::Load { ship: tr, from: HORSEFIELD, count: 2 }).is_err());
    // Not from a territory off this sea, nor from an enemy one.
    assert!(s.check(&Action::Load { ship: tr, from: 0, count: 1 }).is_err());
    assert!(s.check(&Action::Load { ship: tr, from: JADEPORT, count: 1 }).is_err());
    apply(&mut s, Action::Load { ship: tr, from: KHANATE, count: 2 });
    assert_eq!((s.armies[KHANATE as usize], s.ship(tr).unwrap().cargo), (3, 2));
    // No unloading in the turn of loading.
    assert!(s.check(&Action::Unload { ship: tr, to: JADEPORT }).is_err());
    // Cargo counts in the player's armies.
    let before = s.stats().armies[0];
    next_round(&mut s);
    assert!(s.stats().armies[0] >= before);
    place_all(&mut s);
    apply(&mut s, Action::MoveShip { ship: tr, to: EASTERN_SOUND });
    // Moved: no more loading this turn.
    assert!(s.check(&Action::Load { ship: tr, from: KHANATE, count: 1 }).is_err());
    assert!(s.legal_actions().contains(&Action::Unload { ship: tr, to: DRAGON_ISLE }));
    // Unloading into a friendly coast is a plain move.
    let ev = apply(&mut s, Action::Unload { ship: tr, to: 21 });
    assert!(matches!(ev[..], [Event::Unloaded { count: 2, .. }]));
    assert_eq!(s.armies[21], 7);
    assert_eq!(s.ship(tr).unwrap().cargo, 0);
}

#[test]
fn amphibious_assault_conquers_and_earns_a_card() {
    let mut s = position(1);
    let tr = build(&mut s, NORTHERN_GULF, ShipKind::Transport);
    apply(&mut s, Action::Load { ship: tr, from: KHANATE, count: 2 });
    next_round(&mut s);
    place_all(&mut s);
    s.armies[JADEPORT as usize] = 1; // player 1 reinforced it in their turn
    let ev = apply(&mut s, Action::Unload { ship: tr, to: JADEPORT });
    assert!(matches!(
        ev[..],
        [Event::Landed { count: 2, attacker_losses: 0, defender_losses: 1, conquered: true, previous_owner: 1, .. }]
    ));
    assert_eq!((s.owner[JADEPORT as usize], s.armies[JADEPORT as usize]), (0, 2));
    assert_eq!(s.territory_count, vec![s.map.num_territories() as u32 - 2, 2]);
    assert!(s.conquered_this_turn);
    assert_eq!(s.phase, Phase::Attack);
    // A failed landing loses the cargo and leaves the defender in place.
    let mut s = position(1);
    let tr = build(&mut s, NORTHERN_GULF, ShipKind::Transport);
    apply(&mut s, Action::Load { ship: tr, from: KHANATE, count: 1 });
    next_round(&mut s);
    place_all(&mut s);
    s.armies[JADEPORT as usize] = 3;
    struct DefenderWins;
    impl Dice for DefenderWins {
        fn roll(&mut self, att: u8, def: u8) -> (u8, u8) {
            (att.min(def), 0)
        }
        fn below(&mut self, _n: u32) -> u32 {
            0
        }
    }
    let mut ev = Vec::new();
    s.apply(Action::Unload { ship: tr, to: JADEPORT }, &mut DefenderWins, &mut ev).unwrap();
    assert!(matches!(ev[..], [Event::Landed { count: 1, attacker_losses: 1, conquered: false, .. }]));
    assert_eq!((s.owner[JADEPORT as usize], s.armies[JADEPORT as usize]), (1, 3));
}

#[test]
fn landing_on_the_last_territory_wins_and_removes_ships() {
    let mut s = position(9);
    // Player 1 keeps only Jadeport, plus a fleet in the Coral Straits.
    for t in [LOTUS_BAY, DRAGON_ISLE] {
        s.owner[t as usize] = 0;
    }
    s.territory_count = vec![s.map.num_territories() as u32 - 1, 1];
    let enemy_fleet = 99;
    s.ships.push(Ship {
        id: enemy_fleet,
        owner: 1,
        kind: ShipKind::Fleet,
        zone: CORAL_STRAITS,
        cargo: 0,
        moves_left: 0,
        moved: false,
        loaded_turn: 0,
    });
    let tr = build(&mut s, NORTHERN_GULF, ShipKind::Transport);
    place_all(&mut s);
    apply(&mut s, Action::Load { ship: tr, from: KHANATE, count: 2 });
    // Fake the next turn rather than passing through player 1's.
    s.turn += 2;
    let ev = apply(&mut s, Action::Unload { ship: tr, to: JADEPORT });
    assert!(ev.iter().any(|e| matches!(e, Event::Eliminated { player: 1, .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::ShipSunk { ship, .. } if *ship == enemy_fleet)));
    assert!(s.is_over());
    assert_eq!(s.result.as_ref().unwrap().winner, Some(0));
    assert!(s.ships.iter().all(|sh| sh.owner == 0));
}

#[test]
fn building_a_fleet_sinks_unescorted_enemy_transports() {
    let mut s = position(7);
    s.current = 1;
    let et = build(&mut s, NORTHERN_GULF, ShipKind::Transport);
    s.current = 0;
    let ev = apply(&mut s, Action::Build { zone: NORTHERN_GULF, ship_kind: ShipKind::Transport });
    assert_eq!(ev.len(), 1, "transports coexist");
    let ev = apply(&mut s, Action::Build { zone: NORTHERN_GULF, ship_kind: ShipKind::Fleet });
    assert!(matches!(ev[..], [Event::ShipBuilt { .. }, Event::ShipSunk { ship, owner: 1, .. }] if ship == et));
}

#[test]
fn fleets_fight_and_transports_need_protection() {
    let mut s = position(12);
    // Player 1: a fleet and a loaded transport in the Eastern Sound.
    s.current = 1;
    let ef = build(&mut s, EASTERN_SOUND, ShipKind::Fleet);
    let et = build(&mut s, EASTERN_SOUND, ShipKind::Transport);
    s.ships.iter_mut().find(|sh| sh.id == et).unwrap().cargo = 2;
    s.current = 0;
    let f = build(&mut s, NORTHERN_GULF, ShipKind::Fleet);
    let tr = build(&mut s, NORTHERN_GULF, ShipKind::Transport);
    place_all(&mut s);
    s.turn += 2; // as if a round had passed
    for sh in s.ships.iter_mut() {
        sh.moves_left = 2;
    }
    // A transport can't sail into enemy fleets.
    assert!(s.check(&Action::MoveShip { ship: tr, to: EASTERN_SOUND }).is_err());
    // The fleet attacks: it hits, the defender misses. The enemy fleet sinks, then the
    // unprotected transport with its cargo. The fleet stops there.
    let ev = apply(&mut s, Action::MoveShip { ship: f, to: EASTERN_SOUND });
    assert!(matches!(
        ev[..],
        [
            Event::ShipMoved { .. },
            Event::NavalBattle { attacker: 0, defender: 1, attacker_losses: 0, defender_losses: 1, rounds: 1, .. },
            Event::ShipSunk { ship: a, owner: 1, .. },
            Event::ShipSunk { ship: b, owner: 1, cargo: 2, .. },
        ] if a == ef && b == et
    ));
    assert_eq!(s.ship(f).unwrap().moves_left, 0);
    assert_eq!(s.stats().armies[1], 3, "the sunk cargo is gone");
    // Now the transport can follow.
    assert!(s.check(&Action::MoveShip { ship: tr, to: EASTERN_SOUND }).is_ok());

    // Losing: the attacker's fleet sinks and the defender keeps its ships.
    let mut s = position(6);
    s.current = 1;
    build(&mut s, EASTERN_SOUND, ShipKind::Fleet);
    s.current = 0;
    let f = build(&mut s, NORTHERN_GULF, ShipKind::Fleet);
    s.turn += 2;
    s.ships.iter_mut().for_each(|sh| sh.moves_left = 2);
    let mut ev = Vec::new();
    s.apply(Action::MoveShip { ship: f, to: EASTERN_SOUND }, &mut Fixed { attacker_hits: false, calls: 0 }, &mut ev)
        .unwrap();
    assert!(s.ship(f).is_none());
    assert_eq!(s.ships.len(), 1);
}

/// Ship-related invariants, on top of the land ones.
fn check_naval(s: &GameState) {
    let cap = s.rules.naval.transport_capacity;
    for sh in &s.ships {
        assert!(s.alive[sh.owner as usize], "dead player's ship");
        assert!((sh.zone as usize) < s.map.num_seas());
        match sh.kind {
            ShipKind::Fleet => assert_eq!(sh.cargo, 0),
            ShipKind::Transport => assert!(sh.cargo <= cap),
        }
        // No ship shares a sea with another player's fleet.
        assert!(!s.enemy_fleets_in(sh.zone, sh.owner), "ship {} shares a sea with enemy fleets", sh.id);
    }
    let mut ids: Vec<_> = s.ships.iter().map(|sh| sh.id).collect();
    ids.dedup();
    assert_eq!(ids.len(), s.ships.len());
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "ships in id order");
    for t in 0..s.map.num_territories() {
        let occupying = matches!(s.phase, Phase::Occupy { to, .. } if to as usize == t);
        assert!(occupying || s.armies[t] >= 1);
    }
}

#[test]
fn random_games_on_a_naval_map_keep_invariants() {
    let map = naval_map();
    let (mut built, mut landed, mut battles, mut sunk) = (0, 0, 0, 0);
    for seed in 0..40u64 {
        let rules = Arc::new(RulesConfig { max_rounds: 60, ..RulesConfig::default() });
        let mut s = GameState::new(map.clone(), rules, 2 + (seed % 3) as u8, seed);
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed);
        let mut legal = Vec::new();
        let mut ev = Vec::new();
        while !s.is_over() {
            s.legal_actions_into(&mut legal);
            assert!(!legal.is_empty());
            for a in &legal {
                s.check(a).unwrap_or_else(|e| panic!("listed action is illegal: {e}"));
            }
            let a = legal[rng.below(legal.len() as u32) as usize];
            ev.clear();
            s.apply(a, &mut dice, &mut ev).unwrap();
            for e in &ev {
                match e {
                    Event::ShipBuilt { .. } => built += 1,
                    Event::Landed { .. } => landed += 1,
                    Event::NavalBattle { .. } => battles += 1,
                    Event::ShipSunk { .. } => sunk += 1,
                    _ => {}
                }
            }
            check_naval(&s);
        }
    }
    // Random play exercises every naval mechanic.
    assert!(built > 100 && landed > 10 && battles > 10 && sunk > 10, "{built} {landed} {battles} {sunk}");
}

#[test]
fn naval_rules_stay_out_of_default_configs() {
    let v = serde_json::to_value(RulesConfig::default()).unwrap();
    assert!(v.get("naval").is_none());
    let custom = RulesConfig { naval: rules::NavalRules { fleet_cost: 4, ..Default::default() }, ..Default::default() };
    let v = serde_json::to_value(&custom).unwrap();
    assert_eq!(v["naval"]["fleet_cost"], 4);
    let back: RulesConfig = serde_json::from_value(v).unwrap();
    assert_eq!(back, custom);
}

/// Napoleonic rules (forage, marshals, battles, unit types) on a naval map: random games keep
/// the unit-type and army bookkeeping consistent through loading and landings. Landings used
/// to subtract plain losses from the territory total, leaving stale unit types (and armies
/// larger than their territory), which could underflow the infantry count and loop a blitz.
#[test]
fn napoleonic_rules_on_a_naval_map_keep_unit_bookkeeping() {
    let map = naval_map();
    let rules: RulesConfig = serde_json::from_str(
        r#"{"max_rounds":40,"card_bonus":"fixed","forage":{"enabled":true},"marshals":{"enabled":true},
            "battles":{"enabled":true},"units":{"enabled":true}}"#,
    )
    .unwrap();
    let rules = Arc::new(rules);
    let mut landed = 0;
    for seed in 0..30u64 {
        let mut s = GameState::new(map.clone(), rules.clone(), 2 + (seed % 3) as u8, seed);
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed);
        let mut legal = Vec::new();
        let mut ev = Vec::new();
        let mut steps = 0;
        while !s.is_over() {
            steps += 1;
            assert!(steps < 200_000, "game {seed} doesn't end");
            s.legal_actions_into(&mut legal);
            let a = legal[rng.below(legal.len() as u32) as usize];
            ev.clear();
            s.apply(a, &mut dice, &mut ev).unwrap();
            landed += ev.iter().filter(|e| matches!(e, Event::Landed { .. })).count();
            for t in 0..s.map.num_territories() {
                assert!(s.cavalry[t] + s.artillery[t] <= s.armies[t], "game {seed}: unit types exceed armies on {t}");
                let army: u32 = s.marshals.iter().filter(|m| m.territory == Some(t as u16)).map(|m| m.units).sum();
                assert!(army <= s.armies[t], "game {seed}: armies exceed the territory total on {t}");
            }
        }
    }
    assert!(landed > 5, "random play should land: {landed}");
}
