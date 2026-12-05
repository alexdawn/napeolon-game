//! One naval unit type (`naval.squadrons`, `docs/europe.md`, "Battle rules"): fleets carry
//! troops, transports are neither built nor set up, cargo sinks with its squadron.

use engine::rules::RulesConfig;
use engine::*;
use std::sync::Arc;

fn europe() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn squadrons() -> RulesConfig {
    let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
    r.naval.squadrons = true;
    r.naval.squadron_capacity = 3;
    r
}

fn game(rules: RulesConfig) -> GameState {
    let map = europe();
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    GameState::new(map, Arc::new(rules), n, 1)
}

fn tid(s: &GameState, name: &str) -> TerritoryId {
    s.map.territory_ids().find(|&t| s.map.territory_name(t) == name).unwrap()
}

fn sid(s: &GameState, name: &str) -> SeaId {
    (0..s.map.num_seas() as SeaId).find(|&z| s.map.sea_name(z) == name).unwrap()
}

#[test]
fn only_fleets_exist_and_they_carry() {
    let s = game(squadrons());
    assert!(s.ships.iter().all(|x| x.kind == ShipKind::Fleet), "no starting transports");
    assert!(s.carrier(ShipKind::Fleet) && !s.carrier(ShipKind::Transport));
    assert_eq!(s.cargo_cap(), 3);
    let plain = game(RulesConfig::preset("napoleonic-europe").unwrap());
    assert!(plain.ships.iter().any(|x| x.kind == ShipKind::Transport));
    assert!(!plain.carrier(ShipKind::Fleet));
}

/// France with `n` empty squadrons grouped in the Channel; Napoleon's army in Paris.
fn channel(n: usize) -> (GameState, Vec<ShipId>) {
    let mut s = game(squadrons());
    let z = sid(&s, "English Channel");
    s.ships.retain(|x| x.zone != z);
    s.phase = Phase::Attack;
    s.current = 0;
    s.pool = 0;
    let mut ids = Vec::new();
    for _ in 0..n {
        let id = s.next_ship_id;
        s.next_ship_id += 1;
        let mut sh = Ship::new(id, 0, ShipKind::Fleet, z);
        sh.moves_left = 2;
        sh.group = ids.first().copied().unwrap_or(id);
        s.ships.push(sh);
        ids.push(id);
    }
    let paris = tid(&s, "Île-de-France and Picardy");
    for x in s.marshals.iter_mut().filter(|x| x.territory == Some(paris)) {
        x.set_kinds(&[0; 3]);
    }
    s.marshals[0].territory = Some(paris);
    s.marshals[0].set_kinds(&[5, 1, 0]);
    s.marshals[0].moves_left = 1;
    s.armies[paris as usize] = 7;
    s.cavalry[paris as usize] = 1;
    s.artillery[paris as usize] = 0;
    (s, ids)
}

#[test]
fn an_army_embarks_on_squadrons_and_sinks_with_them() {
    let (mut s, ids) = channel(2);
    assert!(s.legal_actions().contains(&Action::Embark { marshal: 0, ship: ids[0] }));
    s.apply(Action::Embark { marshal: 0, ship: ids[0] }, &mut RngDice::new(Rng::new(1)), &mut ()).unwrap();
    assert_eq!(s.army_ships(0).len(), 2);
    assert_eq!(s.ships.iter().filter(|x| x.marshal == Some(0)).map(|x| x.cargo).sum::<u32>(), 6);
    // Britain may build only fleets.
    let britain = s.owner[tid(&s, "Southern England") as usize];
    let z = sid(&s, "English Channel");
    let mut b = s.clone();
    b.current = britain;
    b.phase = Phase::Reinforce;
    b.pool = 40;
    assert!(b.check(&Action::Build { zone: z, ship_kind: ShipKind::Transport }).is_err());
    assert!(!b.legal_actions().iter().any(|a| matches!(a, Action::Build { ship_kind: ShipKind::Transport, .. })));
    // The loaded squadrons sail into six British fleets: they fight (at full strength), and
    // when they sink the army and its marshal are lost at sea.
    let north = sid(&s, "North Sea");
    s.ships.retain(|x| x.zone != north);
    for _ in 0..6 {
        let id = s.next_ship_id;
        s.next_ship_id += 1;
        s.ships.push(Ship::new(id, britain, ShipKind::Fleet, north));
    }
    let (mut lost, mut fought) = (0, 0);
    for seed in 0..20 {
        let mut t = s.clone();
        let mut ev = Vec::new();
        t.apply(Action::MoveGroup { ship: ids[0], to: north }, &mut RngDice::new(Rng::new(seed)), &mut ev).unwrap();
        fought += ev.iter().any(|e| matches!(e, Event::NavalBattle { .. })) as u32;
        if t.army_ships(0).is_empty() {
            lost += 1;
            assert!(ev.iter().any(|e| matches!(e, Event::MarshalLostAtSea { marshal: 0, .. })));
        }
    }
    assert_eq!(fought, 20);
    assert!(lost > 10, "{lost}");
}

#[test]
fn garrison_units_load_onto_a_squadron() {
    let (mut s, ids) = channel(1);
    let calais = s.map.sea_coasts(sid(&s, "English Channel")).iter().copied().find(|&t| s.owner[t as usize] == 0 && s.attack_kinds(t)[0] >= 2).unwrap();
    let a = Action::Load { ship: ids[0], from: calais, count: 2 };
    s.check(&a).unwrap();
    s.apply(a, &mut RngDice::new(Rng::new(1)), &mut ()).unwrap();
    assert_eq!(s.ship(ids[0]).unwrap().cargo, 2);
    assert!(s.check(&Action::Load { ship: ids[0], from: calais, count: 2 }).is_err(), "capacity 3");
}
