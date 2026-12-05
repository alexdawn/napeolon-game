//! Standing access (`nations.access_stay`, second diplomacy round; `docs/europe.md`,
//! "Standing access"): armies end their march in a partner's land as guests, without taking it;
//! overstaying costs unrest and the host's friendliness unless the territory is threatened;
//! guests are expelled when access ends; a guest shields its territory from powers at peace
//! with it; losses fall on guests first.

use engine::politics::{Treaty, TreatyKind};
use engine::rules::RulesConfig;
use engine::*;
use std::sync::Arc;

fn europe() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn game(seed: u64) -> GameState {
    let map = europe();
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
    r.nations.access_stay = true;
    // The second diplomacy round's rules (rules round 3's options are tested in rules3.rs).
    r.nations.overstay_host_unrest = false;
    r.nations.access_end_choice = false;
    GameState::new(map, Arc::new(r), n, seed)
}

fn seat(s: &GameState, name: &str) -> PlayerId {
    s.scenario.as_ref().unwrap().def.nations.iter().position(|n| n.name == name).unwrap() as PlayerId
}

/// Play to `p`'s attack phase, ending every other turn at once (offers refused).
fn to_attack_of(s: &mut GameState, p: PlayerId, ev: &mut Vec<Event>) {
    let mut dice = RngDice::for_game(1);
    while !(s.current == p && s.phase == Phase::Attack) {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Respond { accept: false, .. }))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::Bank)))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool)))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        s.apply(a, &mut dice, ev).unwrap();
    }
}

fn treaty(a: PlayerId, b: PlayerId, kind: TreatyKind, until: u32) -> Treaty {
    Treaty { a, b, kind, until, start: None }
}

/// Austria with access to Prussia (and nothing else), in Austria's attack phase, with an army
/// next to Prussian land: (state, austria, prussia, marshal, Prussian territory).
fn guest_setup() -> (GameState, PlayerId, PlayerId, MarshalId, TerritoryId) {
    let mut s = game(1);
    let (austria, prussia) = (seat(&s, "Austria"), seat(&s, "Prussia"));
    to_attack_of(&mut s, austria, &mut Vec::new());
    s.nations.treaties = vec![treaty(austria, prussia, TreatyKind::Access, 20)];
    let (id, to) = s
        .marshals
        .iter()
        .filter(|m| m.owner == austria && m.units > 1)
        .find_map(|m| {
            let t = m.territory?;
            s.map.neighbours(t).iter().copied().find(|&u| s.owner[u as usize] == prussia).map(|u| (m.id, u))
        })
        .expect("an Austrian army next to Prussia");
    s.marshals[id as usize].moves_left = 1;
    (s, austria, prussia, id, to)
}

fn check_invariants(s: &GameState) {
    for t in s.map.territory_ids() {
        let on: u32 = s.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| m.units).sum();
        assert!(s.armies[t as usize] >= on, "armies below the armies' units on {t}");
        if s.guest_units_at(t) > 0 {
            assert!(s.own_units_at(t) >= 1, "a territory held only by guests: {t}");
        }
    }
}

#[test]
fn an_army_stays_in_a_partners_land_without_taking_it() {
    let (mut s, austria, prussia, id, to) = guest_setup();
    let a = Action::MarchArmy { marshal: id, to };
    assert!(s.legal_actions().contains(&a), "the stay is offered");
    let (ta, tp) = (s.army_total(austria), s.army_total(prussia));
    let (before, garrison) = (s.armies[to as usize], s.garrison(to));
    let movers = s.march_attackers(id);
    let mut ev = Vec::new();
    s.apply(a, &mut RngDice::for_game(1), &mut ev).unwrap();
    assert_eq!(s.owner[to as usize], prussia, "not annexed");
    assert_eq!(s.marshals[id as usize].territory, Some(to));
    assert_eq!(s.armies[to as usize], before + movers);
    assert_eq!(s.garrison(to), garrison, "the host's garrison is its own");
    assert_eq!(s.guest_units_at(to), movers);
    assert_eq!((s.army_total(austria), s.army_total(prussia)), (ta, tp), "guests count for their own nation");
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyMoved { to: t, .. } if *t == to)));
    assert!(!ev.iter().any(|e| matches!(e, Event::Conquered { .. } | Event::Battle { .. })));
    check_invariants(&s);
    // Without the rule the march is no move at all (at peace with the holder).
    let (mut off, _, _, id2, to2) = guest_setup();
    let mut r = (*off.rules).clone();
    r.nations.access_stay = false;
    off.rules = Arc::new(r);
    assert!(off.check(&Action::MarchArmy { marshal: id2, to: to2 }).is_err());
}

#[test]
fn a_guest_shields_its_territory_from_powers_at_peace_with_it() {
    let (mut s, austria, _, id, to) = guest_setup();
    let france = seat(&s, "France");
    s.apply(Action::MarchArmy { marshal: id, to }, &mut RngDice::for_game(1), &mut ()).unwrap();
    assert!(!s.attack_blocked(france, to));
    s.nations.treaties.push(treaty(france, austria, TreatyKind::Peace, 20));
    assert!(s.attack_blocked(france, to), "France at peace with the guest");
    // Ending the peace with the guest opens the territory again.
    s.nations.treaties.retain(|t| !(t.kind == TreatyKind::Peace && t.involves(france)));
    assert!(!s.attack_blocked(france, to));
}

#[test]
fn overstaying_costs_unrest_and_friendliness_unless_threatened() {
    let (mut s, austria, prussia, id, to) = guest_setup();
    s.apply(Action::MarchArmy { marshal: id, to }, &mut RngDice::for_game(1), &mut ()).unwrap();
    // Peace among all majors: nothing threatens the territory.
    let majors: Vec<PlayerId> = (0..s.num_players).filter(|&q| !s.is_minor(q)).collect();
    for &a in &majors {
        for &b in &majors {
            if a < b && !(a == austria && b == prussia || a == prussia && b == austria) {
                s.nations.treaties.push(treaty(a, b, TreatyKind::Peace, 20));
            }
        }
    }
    s.nations.treaties.push(treaty(austria, prussia, TreatyKind::Peace, 20));
    assert!(!s.guest_threatened(to, austria));
    // Make sure the army is over the forage limit.
    let extra = (s.forage_limit(to) + 1).saturating_sub(s.armies[to as usize]);
    s.marshals[id as usize].units += extra;
    s.armies[to as usize] += extra;
    assert_eq!(s.overstay(&s.marshals[id as usize]), (true, true));
    let unrest = s.unrest[austria as usize];
    let mut ev = Vec::new();
    s.apply(Action::EndAttack, &mut RngDice::for_game(1), &mut ev).unwrap();
    if s.current == austria {
        s.apply(Action::EndTurn, &mut RngDice::for_game(1), &mut ev).unwrap();
    }
    let rise = s.rules.nations.guest_unrest;
    assert!(
        ev.iter().any(|e| matches!(e, Event::Overstay { player, host, unrest: u, .. } if *player == austria && *host == prussia && *u == rise)),
        "{ev:?}"
    );
    assert!(s.unrest[austria as usize] >= unrest + rise);
    assert!((s.grievance(prussia, austria) - s.rules.nations.guest_beta).abs() < 1e-9);
    // Threatened: an enemy of the host borders it, so no cost.
    let (mut t, a2, p2, id2, to2) = guest_setup();
    t.apply(Action::MarchArmy { marshal: id2, to: to2 }, &mut RngDice::for_game(1), &mut ()).unwrap();
    if t.guest_threatened(to2, a2) {
        assert_eq!(t.overstay(&t.marshals[id2 as usize]), (false, false));
        let mut ev = Vec::new();
        t.apply(Action::EndAttack, &mut RngDice::for_game(1), &mut ev).unwrap();
        assert!(!ev.iter().any(|e| matches!(e, Event::Overstay { .. })));
        assert_eq!(t.grievance(p2, a2), 0.0);
    }
}

#[test]
fn guests_leave_when_access_ends() {
    let (mut s, austria, prussia, id, to) = guest_setup();
    s.apply(Action::MarchArmy { marshal: id, to }, &mut RngDice::for_game(1), &mut ()).unwrap();
    let total: u32 = s.armies.iter().sum();
    let units = s.marshals[id as usize].units;
    // Attrition (guests first): over the limit on the host's land, the guest pays.
    let own = s.own_units_at(to);
    // Access ends: at the next turn start the guest goes to the nearest own territory.
    s.nations.treaties.retain(|t| t.kind != TreatyKind::Access);
    let mut ev = Vec::new();
    s.apply(Action::EndAttack, &mut RngDice::for_game(1), &mut ev).unwrap();
    if s.current == austria {
        s.apply(Action::EndTurn, &mut RngDice::for_game(1), &mut ev).unwrap();
    }
    let ex = ev.iter().find_map(|e| match e {
        Event::ArmyExpelled { player, marshal, from, to: dest, count, .. } if *marshal == id => Some((*player, *from, *dest, *count)),
        _ => None,
    });
    let (player, from, dest, count) = ex.expect("expelled");
    assert_eq!((player, from), (austria, to));
    let dest = dest.expect("Austria has land");
    assert_eq!(s.owner[dest as usize], austria);
    assert_eq!(s.marshals[id as usize].territory, Some(dest));
    assert!(count <= units);
    assert_eq!(s.guest_units_at(to), 0);
    assert!(s.own_units_at(to) <= own, "the host lost none of its own to the guest leaving");
    let lost: u32 = ev.iter().map(|e| if let Event::Attrition { count, .. } = e { *count } else { 0 }).sum();
    assert_eq!(s.armies.iter().sum::<u32>() + lost, total, "expulsion moves units, it doesn't create any");
    let _ = prussia;
}

#[test]
fn random_games_with_access_everywhere_keep_guests_consistent() {
    for seed in 0..4u64 {
        let mut s = game(seed + 10);
        let majors: Vec<PlayerId> = (0..s.num_players).filter(|&q| !s.is_minor(q)).collect();
        for &a in &majors {
            for &b in &majors {
                if a < b {
                    s.nations.treaties.push(treaty(a, b, TreatyKind::Access, 12));
                }
            }
        }
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed + 3);
        let (mut steps, mut stays, mut expelled) = (0, 0, 0);
        while !s.is_over() && s.round < 18 && steps < 20000 {
            let legal = s.legal_actions();
            let stay = legal.iter().copied().find(|a| matches!(a, Action::MarchArmy { to, .. } if s.can_stay(s.current, *to)));
            let a = match stay {
                Some(a) if rng.below(2) == 0 => {
                    stays += 1;
                    a
                }
                _ => legal[rng.below(legal.len() as u32) as usize],
            };
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            expelled += ev.iter().filter(|e| matches!(e, Event::ArmyExpelled { .. })).count();
            for m in s.marshals.iter().filter(|m| s.is_guest(m)) {
                let t = m.territory.unwrap();
                assert!(s.alive[m.owner as usize]);
                assert!(s.own_units_at(t) >= 1, "seed {seed}: {t} held only by guests");
            }
            check_invariants(&s);
            steps += 1;
        }
        assert!(stays > 0, "seed {seed}: no stays");
        let _ = expelled;
    }
}

#[test]
fn attrition_on_the_hosts_land_falls_on_guests_first() {
    let (mut s, _, prussia, id, to) = guest_setup();
    s.apply(Action::MarchArmy { marshal: id, to }, &mut RngDice::for_game(1), &mut ()).unwrap();
    // Well over the limit: the host's attrition at its next turn start takes guests first.
    let extra = (s.forage_limit(to) + 6).saturating_sub(s.armies[to as usize]);
    s.marshals[id as usize].units += extra;
    s.armies[to as usize] += extra;
    let (guest, own) = (s.marshals[id as usize].units, s.own_units_at(to));
    let mut ev = Vec::new();
    to_attack_of(&mut s, prussia, &mut ev);
    let lost: u32 = ev.iter().map(|e| if let Event::Attrition { territory, count, .. } = e { if *territory == to { *count } else { 0 } } else { 0 }).sum();
    assert!(lost > 0 && lost < guest, "attrition {lost} on the guest's territory");
    assert_eq!(s.marshals[id as usize].units, guest - lost, "the guest paid it all");
    assert!(s.own_units_at(to) >= own, "the host lost nothing to it");
}
