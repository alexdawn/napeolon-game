//! Naval play under the Napoleonic rules (phase 4; `docs/europe.md`, section 2, items 3–7):
//! typed cargo, marshals embarking, ship groups, landings as army battles, the garrison cap on
//! unloading; and the treasury.

use engine::rules::RulesConfig;
use engine::*;
use std::sync::Arc;

fn europe() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn game(rules: RulesConfig) -> GameState {
    let map = europe();
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    GameState::new(map, Arc::new(rules), n, 1)
}

fn preset() -> RulesConfig {
    RulesConfig::preset("napoleonic-europe").unwrap()
}

fn tid(s: &GameState, name: &str) -> TerritoryId {
    s.map.territory_ids().find(|&t| s.map.territory_name(t) == name).unwrap()
}

fn sid(s: &GameState, name: &str) -> SeaId {
    (0..s.map.num_seas() as SeaId).find(|&z| s.map.sea_name(z) == name).unwrap()
}

fn dice(seed: u64) -> RngDice {
    RngDice::new(Rng::new(seed))
}

/// France (seat 0) in its attack phase with `n` transports grouped in the English Channel,
/// the Channel cleared of other ships, Napoleon (marshal 0) ready to march.
fn channel_position(n: usize) -> (GameState, Vec<ShipId>) {
    let mut s = game(preset());
    let channel = sid(&s, "English Channel");
    s.ships.retain(|x| x.zone != channel);
    s.phase = Phase::Attack;
    s.current = 0;
    s.pool = 0;
    let mut ids = Vec::new();
    for _ in 0..n {
        let id = s.next_ship_id;
        s.next_ship_id += 1;
        let mut sh = Ship::new(id, 0, ShipKind::Transport, channel);
        sh.moves_left = 2;
        sh.group = ids.first().copied().unwrap_or(id);
        s.ships.push(sh);
        ids.push(id);
    }
    s.marshals[0].moves_left = 1;
    (s, ids)
}

/// Give marshal `m` on territory `t` an army of `k` (and the territory one more garrison unit).
fn set_army(s: &mut GameState, m: MarshalId, t: TerritoryId, k: Kinds) {
    for x in s.marshals.iter_mut().filter(|x| x.territory == Some(t)) {
        x.set_kinds(&[0; 3]);
    }
    s.marshals[m as usize].territory = Some(t);
    s.marshals[m as usize].set_kinds(&k);
    s.armies[t as usize] = units::total(&k) + 1;
    s.cavalry[t as usize] = k[1];
    s.artillery[t as usize] = k[2];
}

#[test]
fn a_marshal_embarks_his_army_on_the_groups_transports() {
    let (mut s, ids) = channel_position(7);
    let paris = tid(&s, "Île-de-France and Picardy");
    set_army(&mut s, 0, paris, [12, 4, 2]);
    assert!(s.legal_actions().contains(&Action::Embark { marshal: 0, ship: ids[0] }));
    let mut ev = Vec::new();
    s.apply(Action::Embark { marshal: 0, ship: ids[0] }, &mut dice(1), &mut ev).unwrap();
    let m = &s.marshals[0];
    assert!(m.aboard && m.territory.is_none());
    assert_eq!(m.kinds(), [12, 4, 2]);
    // An army of 18 fills 6 transports of 3; the seventh stays empty and out of the army.
    let army = s.army_ships(0);
    assert_eq!(army.len(), 6);
    let mut cargo = [0; 3];
    for &i in &army {
        let sh = s.ship(i).unwrap();
        assert_eq!(sh.cargo, 3);
        units::add(&mut cargo, &sh.units);
    }
    assert_eq!(cargo, [12, 4, 2]);
    assert_eq!(s.ship(ids[6]).unwrap().cargo, 0);
    // The garrison unit stays.
    assert_eq!(s.armies[paris as usize], 1);
    assert_eq!(s.kinds_at(paris), [1, 0, 0]);
    assert!(ev.iter().any(|e| matches!(e, Event::Embarked { marshal: 0, count: 18, .. })));
    assert_eq!(ev.iter().filter(|e| matches!(e, Event::Loaded { .. })).count(), 6);
    // Army totals still count the cargo.
    assert!(s.army_total(0) >= 19);
    // The army's transports move together: not one by one, nor split off.
    let north = sid(&s, "North Sea");
    assert!(s.check(&Action::MoveShip { ship: army[0], to: north }).is_err());
    assert!(s.check(&Action::SplitShip { ship: army[0] }).is_err());
    assert!(s.check(&Action::SplitShip { ship: ids[6] }).is_ok());
    // No unloading in the turn of loading.
    let kent = tid(&s, "Southern England");
    assert!(s.check(&Action::Unload { ship: army[0], to: kent }).is_err());
}

#[test]
fn a_group_moves_with_shared_moves_and_joins_and_splits_freely() {
    let (mut s, ids) = channel_position(3);
    let north = sid(&s, "North Sea");
    s.ships.retain(|x| x.zone != north);
    s.ships.iter_mut().find(|x| x.id == ids[2]).unwrap().moves_left = 1;
    assert_eq!(s.group_moves(ids[0]), 1);
    let mut ev = Vec::new();
    s.apply(Action::MoveGroup { ship: ids[0], to: north }, &mut dice(1), &mut ev).unwrap();
    assert!(ids.iter().all(|&i| s.ship(i).unwrap().zone == north));
    assert_eq!(ev.iter().filter(|e| matches!(e, Event::ShipMoved { .. })).count(), 3);
    assert_eq!(s.group_moves(ids[0]), 0);
    // Split one off (the key ship: the others keep a group of their own) and join it back.
    s.apply(Action::SplitShip { ship: ids[0] }, &mut dice(1), &mut ()).unwrap();
    assert_eq!(s.group_of(ids[0]), vec![ids[0]]);
    assert_eq!(s.group_of(ids[1]), vec![ids[1], ids[2]]);
    s.apply(Action::JoinGroup { ship: ids[0], into: ids[1] }, &mut dice(1), &mut ()).unwrap();
    assert_eq!(s.group_of(ids[2]).len(), 3);
}

#[test]
fn a_fleet_group_fights_as_one_side_and_escorts_its_transports() {
    let (mut s, ids) = channel_position(2);
    let channel = sid(&s, "English Channel");
    let north = sid(&s, "North Sea");
    let britain = s.scenario.as_ref().unwrap().def.nations.iter().position(|n| n.name == "Britain").unwrap() as PlayerId;
    s.ships.retain(|x| x.zone != north);
    for _ in 0..2 {
        let id = s.next_ship_id;
        s.next_ship_id += 1;
        s.ships.push(Ship::new(id, britain, ShipKind::Fleet, north));
    }
    // Transports alone can't enter; with three fleets in the group they can.
    assert!(s.check(&Action::MoveGroup { ship: ids[0], to: north }).is_err());
    for _ in 0..3 {
        let id = s.next_ship_id;
        s.next_ship_id += 1;
        let mut sh = Ship::new(id, 0, ShipKind::Fleet, channel);
        sh.moves_left = 2;
        sh.group = ids[0];
        s.ships.push(sh);
    }
    let mut ev = Vec::new();
    s.apply(Action::MoveGroup { ship: ids[0], to: north }, &mut dice(3), &mut ev).unwrap();
    // One battle with all three fleets against both British ones.
    let battles: Vec<_> = ev.iter().filter(|e| matches!(e, Event::NavalBattle { .. })).collect();
    assert_eq!(battles.len(), 1);
    let Event::NavalBattle { attacker_losses, defender_losses, .. } = battles[0] else { unreachable!() };
    let french_fleets = s.ships.iter().filter(|x| x.owner == 0 && x.kind == ShipKind::Fleet && x.zone == north).count() as u32;
    assert!(french_fleets == 3 - attacker_losses);
    if *defender_losses == 2 && french_fleets > 0 {
        assert!(ids.iter().all(|&i| s.ship(i).is_some()), "escorted transports survive a win");
    } else {
        assert!(ids.iter().all(|&i| s.ship(i).is_none()), "a lost escort loses its transports");
    }
}

#[test]
fn a_marshal_led_landing_is_an_army_battle_to_the_end() {
    let (mut s, ids) = channel_position(6);
    let paris = tid(&s, "Île-de-France and Picardy");
    let kent = tid(&s, "Southern England");
    set_army(&mut s, 0, paris, [12, 4, 2]);
    s.apply(Action::Embark { marshal: 0, ship: ids[0] }, &mut dice(1), &mut ()).unwrap();
    // Next turn: a weak defence (and no British armies near).
    s.turn += 1;
    let britain = s.owner[kent as usize];
    for m in s.marshals.iter_mut().filter(|m| m.owner == britain) {
        m.territory = None;
        m.set_kinds(&[0; 3]);
        m.away = 9;
    }
    s.armies[kent as usize] = 2;
    s.cavalry[kent as usize] = 0;
    s.artillery[kent as usize] = 0;
    let mut ev = Vec::new();
    s.apply(Action::Unload { ship: ids[0], to: kent }, &mut dice(5), &mut ev).unwrap();
    assert_eq!(s.phase, Phase::Attack);
    assert!(s.battle.is_none());
    assert!(ev.iter().any(|e| matches!(e, Event::LandingStarted { count: 18, .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::Battle { landing: true, .. })));
    assert_eq!(s.owner[kent as usize], 0);
    let m = &s.marshals[0];
    assert_eq!(m.territory, Some(kent));
    assert!(!m.aboard);
    assert_eq!(m.moves_left, 0);
    // The army (whatever survived) stands on Kent and is all that's there; ships are empty.
    assert_eq!(s.armies[kent as usize], m.units);
    assert_eq!(s.kinds_at(kent), m.kinds());
    assert!(ids.iter().all(|&i| s.ship(i).unwrap().cargo == 0 && s.ship(i).unwrap().marshal.is_none()));
    assert!(ev.iter().any(|e| matches!(e, Event::LandingEnded { conquered: true, .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyLanded { marshal: 0, .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyBattle { attacker: Some(0), attacker_won: true, .. })));
}

#[test]
fn a_failed_landing_loses_the_army_and_its_marshal() {
    let (mut s, ids) = channel_position(1);
    let paris = tid(&s, "Île-de-France and Picardy");
    let kent = tid(&s, "Southern England");
    set_army(&mut s, 0, paris, [2, 0, 0]);
    s.apply(Action::Embark { marshal: 0, ship: ids[0] }, &mut dice(1), &mut ()).unwrap();
    s.turn += 1;
    s.armies[kent as usize] = 12;
    let mut ev = Vec::new();
    s.apply(Action::Unload { ship: ids[0], to: kent }, &mut dice(5), &mut ev).unwrap();
    assert_ne!(s.owner[kent as usize], 0);
    assert!(s.marshals[0].territory.is_none() && !s.marshals[0].aboard);
    assert!(ev.iter().any(|e| matches!(e, Event::MarshalLost { marshal: 0, .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::LandingEnded { conquered: false, .. })));
    assert!(s.check(&Action::RetreatBattle).is_err());
}

#[test]
fn the_landing_penalty_gives_the_defender_a_free_round() {
    let mut r = preset();
    r.naval.landing_first_round = true;
    let mut s = game(r);
    let channel = sid(&s, "English Channel");
    let kent = tid(&s, "Southern England");
    s.phase = Phase::Attack;
    s.current = 0;
    let id = s.next_ship_id;
    s.next_ship_id += 1;
    let mut sh = Ship::new(id, 0, ShipKind::Transport, channel);
    sh.set_units([3, 0, 0]);
    s.ships.push(sh);
    s.armies[kent as usize] = 6;
    let mut ev = Vec::new();
    s.apply(Action::Unload { ship: id, to: kent }, &mut dice(2), &mut ev).unwrap();
    let first = ev.iter().find(|e| matches!(e, Event::Battle { .. })).unwrap();
    assert!(matches!(first, Event::Battle { defender_losses: 0, landing: true, rolls: 2, .. }), "{first:?}");
}

#[test]
fn unloading_on_an_own_coast_respects_the_garrison_cap() {
    let mut s = game(preset());
    let channel = sid(&s, "English Channel");
    let brittany = tid(&s, "Brittany and Normandy");
    s.phase = Phase::Attack;
    s.current = 0;
    assert_eq!(s.owner[brittany as usize], 0);
    for m in s.marshals.iter_mut().filter(|m| m.territory == Some(brittany)) {
        m.territory = None;
        m.set_kinds(&[0; 3]);
    }
    s.armies[brittany as usize] = 5;
    s.cavalry[brittany as usize] = 0;
    s.artillery[brittany as usize] = 0;
    let id = s.next_ship_id;
    s.next_ship_id += 1;
    let mut sh = Ship::new(id, 0, ShipKind::Transport, channel);
    sh.set_units([1, 1, 1]);
    s.ships.push(sh);
    let mut ev = Vec::new();
    s.apply(Action::Unload { ship: id, to: brittany }, &mut dice(1), &mut ev).unwrap();
    assert_eq!(s.armies[brittany as usize], 6);
    assert_eq!(s.ship(id).unwrap().cargo, 2, "two units stay aboard");
    assert!(ev.iter().any(|e| matches!(e, Event::CargoChanged { count: 2, .. })));
    // Now full: unloading there is illegal.
    s.ships.iter_mut().find(|x| x.id == id).unwrap().moved = false;
    assert!(s.check(&Action::Unload { ship: id, to: brittany }).is_err());
}

#[test]
fn typed_loading_takes_garrison_units_only() {
    let (mut s, ids) = channel_position(1);
    let paris = tid(&s, "Île-de-France and Picardy");
    set_army(&mut s, 0, paris, [5, 1, 1]);
    // Garrison: 1 infantry + 1 cavalry more (the army holds the territory, so all may go).
    s.armies[paris as usize] += 1;
    s.cavalry[paris as usize] += 1;
    assert_eq!(s.load_kinds(paris), [1, 1, 0]);
    assert!(s.check(&Action::LoadUnits { ship: ids[0], from: paris, units: [0, 0, 1] }).is_err());
    assert!(s.check(&Action::Load { ship: ids[0], from: paris, count: 3 }).is_err());
    let mut ev = Vec::new();
    s.apply(Action::LoadUnits { ship: ids[0], from: paris, units: [0, 1, 0] }, &mut dice(1), &mut ev).unwrap();
    assert_eq!(s.ship(ids[0]).unwrap().units, [0, 1, 0]);
    assert_eq!(s.marshals[0].kinds(), [5, 1, 1]);
    assert!(ev.iter().any(|e| matches!(e, Event::Loaded { units: Some([0, 1, 0]), .. })));
}

#[test]
fn a_marshal_whose_last_transport_sinks_is_lost_at_sea() {
    let (mut s, ids) = channel_position(2);
    let paris = tid(&s, "Île-de-France and Picardy");
    let channel = sid(&s, "English Channel");
    set_army(&mut s, 0, paris, [5, 0, 0]);
    s.apply(Action::Embark { marshal: 0, ship: ids[0] }, &mut dice(1), &mut ()).unwrap();
    assert_eq!(s.army_ships(0).len(), 2);
    // A British fleet built in the Channel sinks the unescorted transports.
    let britain = s.owner[tid(&s, "Southern England") as usize];
    s.current = britain;
    s.phase = Phase::Reinforce;
    s.pool = 10;
    let mut ev = Vec::new();
    s.apply(Action::Build { zone: channel, ship_kind: ShipKind::Fleet }, &mut dice(1), &mut ev).unwrap();
    assert!(s.army_ships(0).is_empty());
    assert!(!s.marshals[0].aboard && s.marshals[0].territory.is_none() && s.marshals[0].away > 0);
    assert!(ev.iter().any(|e| matches!(e, Event::MarshalLostAtSea { marshal: 0, .. })));
}

#[test]
fn the_treasury_keeps_the_rest_of_the_pool() {
    // On in the preset since phase 4.
    let r = preset();
    assert!(r.treasury.enabled);
    let mut s = game(r);
    assert_eq!(s.phase, Phase::Reinforce);
    let pool = s.pool;
    assert!(pool > 2);
    assert!(s.legal_actions().contains(&Action::Bank));
    let mut ev = Vec::new();
    s.apply(Action::Bank, &mut dice(1), &mut ev).unwrap();
    assert_eq!(s.phase, Phase::Attack);
    assert_eq!(s.treasury[0], pool);
    assert!(ev.iter().any(|e| matches!(e, Event::Banked { amount, .. } if *amount == pool)));
    // France's next turn: the treasury comes back into the pool.
    let mut d = dice(1);
    let mut last = None;
    while !(s.current == 0 && s.turn > 1) {
        let a = if s.legal_actions().contains(&Action::EndAttack) {
            Action::EndAttack
        } else if s.legal_actions().contains(&Action::EndTurn) {
            Action::EndTurn
        } else if s.legal_actions().contains(&Action::Bank) {
            Action::Bank
        } else {
            s.legal_actions()[0]
        };
        let mut ev = Vec::new();
        s.apply(a, &mut d, &mut ev).unwrap();
        last = ev.into_iter().find(|e| matches!(e, Event::TurnStarted { player: 0, .. })).or(last);
    }
    assert_eq!(s.treasury[0], 0);
    // The banked points come back on top of the turn's income (read from the event: with
    // scaled income `reinforcement` already counts the next turn's carried points).
    let Some(Event::TurnStarted { reinforcements, treasury, .. }) = last else { panic!("no turn start") };
    assert_eq!(treasury, pool);
    assert_eq!(s.pool, reinforcements);
    assert!(reinforcements > pool);
    // Without the rule there is no banking.
    let mut off = preset();
    off.treasury.enabled = false;
    let mut s2 = game(off);
    assert!(s2.apply(Action::Bank, &mut dice(1), &mut ()).is_err());
}
