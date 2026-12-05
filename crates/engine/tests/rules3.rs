//! Rules round 3 (`docs/europe.md`, "Rules round 3"): counter offers, overstay unrest for the
//! host, leaving or staying regardless when access ends, rookie marshals, Britain's third
//! marshal, and slower level-ups that take effect after the turn.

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
    GameState::new(map, Arc::new(RulesConfig::preset("napoleonic-europe").unwrap()), n, seed)
}

fn seat(s: &GameState, name: &str) -> PlayerId {
    s.scenario.as_ref().unwrap().def.nations.iter().position(|n| n.name == name).unwrap() as PlayerId
}

fn treaty(a: PlayerId, b: PlayerId, kind: TreatyKind, until: u32) -> Treaty {
    Treaty { a, b, kind, until, start: None }
}

/// Play on (refusing offers, leaving when access ends) until `stop` holds.
fn play_until(s: &mut GameState, ev: &mut Vec<Event>, stop: impl Fn(&GameState) -> bool) {
    let mut dice = RngDice::for_game(1);
    let mut steps = 0;
    while !stop(s) {
        let legal = s.legal_actions();
        let a = legal
            .iter()
            .copied()
            .find(|a| matches!(a, Action::Respond { accept: false, .. } | Action::AccessEnd { stay: false, .. }))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::Bank)))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::Place { count, .. } if *count == s.pool)))
            .or_else(|| legal.iter().copied().find(|a| matches!(a, Action::EndAttack | Action::EndTurn)))
            .unwrap_or(legal[0]);
        s.apply(a, &mut dice, ev).unwrap();
        steps += 1;
        assert!(steps < 20000, "stuck");
    }
}

#[test]
fn the_preset_has_the_round_3_options_and_britain_three_marshals() {
    let s = game(1);
    let r = &s.rules;
    assert!(r.nations.counter_offers && r.nations.overstay_host_unrest && r.nations.access_end_choice);
    assert!(r.marshals.rookies && !r.marshals.dead_stay_dead);
    for p in (0..s.num_players).filter(|&p| !s.is_minor(p)) {
        assert_eq!(s.marshals.iter().filter(|m| m.owner == p).count(), 3, "{} has 3 marshals", s.scenario.as_ref().unwrap().def.nations[p as usize].name);
        assert!(!s.scenario.as_ref().unwrap().def.nations[p as usize].rookies.is_empty(), "rookie names");
    }
}

/// Preset round 4: infantry attack 2 (no support bonus), the marshal die, no Ottoman reform
/// penalty (Russia's and the Janissary decay stay), and a difficulty label for every major.
#[test]
fn the_preset_has_the_round_4_battle_values_and_difficulty_labels() {
    let s = game(1);
    let u = &s.rules.units;
    assert_eq!((u.infantry_attack, u.supported_attack, u.marshal_die), (2, 2, true));
    let sc = s.scenario.as_ref().unwrap();
    let (russia, ottomans) = (seat(&s, "Russia"), seat(&s, "Ottomans"));
    assert!(sc.reform[russia as usize].is_some());
    assert!(sc.reform[ottomans as usize].is_none());
    assert!(sc.politics.decay[ottomans as usize].is_some(), "Janissary decay");
    for (p, n) in sc.def.nations.iter().enumerate() {
        assert_eq!(n.difficulty.is_some(), !s.is_minor(p as PlayerId), "{}", n.name);
        assert_eq!(n.blurb.is_some(), n.difficulty.is_some());
    }
}

#[test]
fn a_counter_offer_is_answered_by_the_proposer() {
    let mut s = game(2);
    let (france, prussia) = (seat(&s, "France"), seat(&s, "Prussia"));
    play_until(&mut s, &mut Vec::new(), |s| s.current == france && s.phase == Phase::Reinforce);
    s.nations.treaties.clear();
    let pool = s.pool;
    assert!(pool >= 4);
    let mut dice = RngDice::for_game(1);
    s.apply(Action::Offer { to: prussia, deal: TreatyKind::Peace, rounds: 6, payment: 0 }, &mut dice, &mut ()).unwrap();
    assert_eq!(s.actor(), prussia);
    let counters: Vec<Action> = s.legal_actions().into_iter().filter(|a| matches!(a, Action::Counter { .. })).collect();
    assert!(!counters.is_empty(), "canonical counters offered");
    // The same terms are no counter; a payment beyond the pool isn't either.
    assert!(s.check(&Action::Counter { from: france, deal: TreatyKind::Peace, rounds: 6, payment: 0 }).is_err());
    assert!(s.check(&Action::Counter { from: france, deal: TreatyKind::Peace, rounds: 3, payment: pool + 1 }).is_err());
    let mut ev = Vec::new();
    s.apply(Action::Counter { from: france, deal: TreatyKind::Peace, rounds: 3, payment: 2 }, &mut dice, &mut ev).unwrap();
    assert!(matches!(ev[..], [Event::OfferCountered { player, to, rounds: 3, payment: 2, .. }] if player == prussia && to == france));
    assert_eq!((s.phase, s.actor(), s.current), (Phase::Respond, france, france));
    // One counter per offer: the proposer only accepts or rejects.
    let legal = s.legal_actions();
    assert_eq!(legal, vec![Action::Respond { from: prussia, accept: true }, Action::Respond { from: prussia, accept: false }]);
    let mut ev = Vec::new();
    s.apply(Action::Respond { from: prussia, accept: true }, &mut dice, &mut ev).unwrap();
    assert!(
        matches!(ev[0], Event::OfferAnswered { player, from, accepted: true, payment: 2, counter: true, .. } if player == france && from == prussia),
        "{ev:?}"
    );
    assert_eq!(s.pool, pool - 2);
    assert!(s.has_treaty(france, prussia, TreatyKind::Peace));
    assert_eq!(s.treaties_between(france, prussia).next().unwrap().until, s.round + 3);
    assert_eq!(s.phase, Phase::Reinforce);
    // Off: no counters.
    let mut t = game(2);
    let mut r = (*t.rules).clone();
    r.nations.counter_offers = false;
    t.rules = Arc::new(r);
    play_until(&mut t, &mut Vec::new(), |s| s.current == france && s.phase == Phase::Reinforce);
    t.nations.treaties.clear();
    t.apply(Action::Offer { to: prussia, deal: TreatyKind::Peace, rounds: 6, payment: 0 }, &mut dice, &mut ()).unwrap();
    assert!(!t.legal_actions().iter().any(|a| matches!(a, Action::Counter { .. })));
}

/// Austria with access to Prussia, an army of its standing in Prussian land, in Austria's
/// attack phase: (state, austria, prussia, marshal, territory).
fn guest_in_place(seed: u64) -> (GameState, PlayerId, PlayerId, MarshalId, TerritoryId) {
    let mut s = game(seed);
    let (austria, prussia) = (seat(&s, "Austria"), seat(&s, "Prussia"));
    play_until(&mut s, &mut Vec::new(), |s| s.current == austria && s.phase == Phase::Attack);
    s.nations.treaties = vec![treaty(austria, prussia, TreatyKind::Access, 20)];
    let (id, to) = s
        .marshals
        .iter()
        .filter(|m| m.owner == austria && m.units > 1)
        .find_map(|m| {
            let t = m.territory?;
            s.map.neighbours(t).iter().copied().find(|&u| s.owner[u as usize] == prussia && s.territory_count[prussia as usize] > 1).map(|u| (m.id, u))
        })
        .expect("an Austrian army next to Prussia");
    s.marshals[id as usize].moves_left = 1;
    s.apply(Action::MarchArmy { marshal: id, to }, &mut RngDice::for_game(1), &mut ()).unwrap();
    assert_eq!(s.marshals[id as usize].territory, Some(to));
    (s, austria, prussia, id, to)
}

#[test]
fn overstaying_raises_the_hosts_unrest() {
    let (mut s, austria, prussia, id, to) = guest_in_place(1);
    let majors: Vec<PlayerId> = (0..s.num_players).filter(|&q| !s.is_minor(q)).collect();
    for &a in &majors {
        for &b in &majors {
            if a < b && !(a == austria && b == prussia || a == prussia && b == austria) {
                s.nations.treaties.push(treaty(a, b, TreatyKind::Peace, 20));
            }
        }
    }
    assert!(!s.guest_threatened(to, austria));
    let extra = (s.forage_limit(to) + 1).saturating_sub(s.armies[to as usize]);
    s.marshals[id as usize].units += extra;
    s.armies[to as usize] += extra;
    let (ua, up) = (s.unrest[austria as usize], s.unrest[prussia as usize]);
    let mut ev = Vec::new();
    s.apply(Action::EndAttack, &mut RngDice::for_game(1), &mut ev).unwrap();
    if s.current == austria {
        s.apply(Action::EndTurn, &mut RngDice::for_game(1), &mut ev).unwrap();
    }
    let rise = s.rules.nations.guest_unrest;
    assert!(ev.iter().any(|e| matches!(e, Event::Overstay { player, host, unrest, host_unrest: true, level, .. }
        if *player == austria && *host == prussia && *unrest == rise && *level == up + rise)), "{ev:?}");
    assert_eq!(s.unrest[austria as usize], ua, "the guest's people don't care");
    assert!(s.grievance(prussia, austria) > 0.0, "the host's friendliness still falls");
}

/// End Austria's turn after its access to Prussia lapsed: the next turn starts with the guest's
/// decision.
fn access_lapses(s: &mut GameState, austria: PlayerId) -> Vec<Event> {
    s.nations.treaties.clear();
    let mut ev = Vec::new();
    s.apply(Action::EndAttack, &mut RngDice::for_game(1), &mut ev).unwrap();
    if s.current == austria && s.phase == Phase::Fortify {
        s.apply(Action::EndTurn, &mut RngDice::for_game(1), &mut ev).unwrap();
    }
    ev
}

#[test]
fn when_access_ends_the_guest_may_leave() {
    let (mut s, austria, prussia, id, to) = guest_in_place(1);
    let ev = access_lapses(&mut s, austria);
    assert!(ev.iter().any(|e| matches!(e, Event::AccessLost { player, host, marshal, territory } if *player == austria && *host == prussia && *marshal == id && *territory == to)));
    assert_eq!((s.phase, s.actor()), (Phase::AccessEnd, austria));
    assert_ne!(s.current, austria);
    let legal = s.legal_actions();
    assert!(legal.contains(&Action::AccessEnd { marshal: id, stay: false }) && legal.contains(&Action::AccessEnd { marshal: id, stay: true }));
    let mut ev = Vec::new();
    s.apply(Action::AccessEnd { marshal: id, stay: false }, &mut RngDice::for_game(1), &mut ev).unwrap();
    assert!(ev.iter().any(|e| matches!(e, Event::ArmyExpelled { marshal, .. } if *marshal == id)));
    assert_ne!(s.phase, Phase::AccessEnd);
    assert_eq!(s.owner[s.marshals[id as usize].territory.unwrap() as usize], austria);
}

#[test]
fn staying_regardless_breaks_the_treaty_and_fights_for_the_territory() {
    let (mut won, mut lost) = (0, 0);
    for seed in 1..12u64 {
        let (mut s, austria, prussia, id, to) = guest_in_place(seed);
        // A big army against the host's garrison (sometimes a weak one, so both outcomes occur).
        let add = (seed % 3) as u32 * 4;
        s.marshals[id as usize].units += add;
        s.armies[to as usize] += add;
        access_lapses(&mut s, austria);
        assert_eq!(s.phase, Phase::AccessEnd);
        let total: u32 = s.armies.iter().sum();
        let unrest = s.unrest[austria as usize];
        let betrayals = s.nations.betrayals[austria as usize];
        let mut ev = Vec::new();
        s.apply(Action::AccessEnd { marshal: id, stay: true }, &mut RngDice::for_game(seed), &mut ev).unwrap();
        assert!(ev.iter().any(|e| matches!(e, Event::TreatyBroken { player, with, .. } if *player == austria && *with == prussia)));
        assert_eq!(s.unrest[austria as usize], unrest + s.rules.nations.break_unrest);
        assert_eq!(s.nations.betrayals[austria as usize], betrayals + 1);
        let (al, dl, w) = ev
            .iter()
            .find_map(|e| match e {
                Event::StayedRegardless { attacker_losses, defender_losses, won, .. } => Some((*attacker_losses, *defender_losses, *won)),
                _ => None,
            })
            .expect("stayed_regardless");
        assert_eq!(s.armies.iter().sum::<u32>(), total - units::total(&al) - units::total(&dl), "only battle losses");
        if w {
            won += 1;
            assert_eq!(s.owner[to as usize], austria);
            assert_eq!(s.marshals[id as usize].territory, Some(to));
            assert_eq!(s.armies[to as usize], s.marshals[id as usize].units);
        } else {
            lost += 1;
            assert_eq!(s.owner[to as usize], prussia);
            assert_eq!(s.marshals[id as usize].territory, None);
            assert_eq!(s.guest_units_at(to), 0);
        }
        assert_ne!(s.phase, Phase::AccessEnd);
        for t in s.map.territory_ids() {
            let on: u32 = s.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| m.units).sum();
            assert!(s.armies[t as usize] >= on);
        }
    }
    assert!(won > 0, "never won ({lost} lost)");
}

#[test]
fn killed_marshals_return_as_rookies_and_levels_wait_for_the_turn_end() {
    // Random games: every killed marshal (rookies on) comes back as a named rookie with no
    // levels; no level is spent in the turn it was won.
    let mut rookies = 0;
    for seed in 0..6u64 {
        let mut s = game(seed + 40);
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed + 9);
        let mut won_now: Vec<MarshalId> = Vec::new();
        let mut turn = s.turn;
        while !s.is_over() && s.round < 20 {
            let legal = s.legal_actions();
            // Prefer marches (battles) to see deaths, and level-ups when allowed.
            let lv = legal.iter().copied().find(|a| matches!(a, Action::LevelUp { .. }));
            let march = legal.iter().copied().find(|a| matches!(a, Action::MarchArmy { .. }));
            let a = match (lv, march) {
                (Some(a), _) => a,
                (_, Some(a)) if rng.below(2) == 0 => a,
                _ => legal[rng.below(legal.len() as u32) as usize],
            };
            if let Action::LevelUp { marshal, .. } = a {
                assert!(!won_now.contains(&marshal), "a level spent in the turn it was won");
            }
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            if s.turn != turn {
                won_now.clear();
                turn = s.turn;
            }
            for e in &ev {
                match e {
                    Event::MarshalVictory { marshal, .. } => won_now.push(*marshal),
                    Event::MarshalRookie { player, marshal, name } => {
                        rookies += 1;
                        let m = &s.marshals[*marshal as usize];
                        assert_eq!((m.owner, m.movement, m.supply, m.pending, m.wins), (*player, 1, 0, 0, 0));
                        assert!(m.rookie > 0);
                        assert_eq!(&s.marshal_name(*marshal), name);
                        let list = &s.scenario.as_ref().unwrap().def.nations[*player as usize].rookies;
                        assert!(list.iter().any(|n| name.starts_with(n.as_str())), "{name} from the nation's list");
                    }
                    _ => {}
                }
            }
            for m in &s.marshals {
                let levels = m.movement as u32 - 1 + m.supply as u32 + m.pending as u32 + m.earned as u32;
                assert!(levels <= m.wins / s.rules.marshals.level_wins, "levels need {} wins each", s.rules.marshals.level_wins);
            }
        }
    }
    assert!(rookies > 0, "no rookies in 6 games");
}

#[test]
fn random_games_with_counters_and_stays_keep_the_board_consistent() {
    let (mut counters, mut stayed, mut decisions) = (0, 0, 0);
    for seed in 0..6u64 {
        let mut s = game(seed + 60);
        let majors: Vec<PlayerId> = (0..s.num_players).filter(|&q| !s.is_minor(q)).collect();
        for &a in &majors {
            for &b in &majors {
                if a < b {
                    s.nations.treaties.push(treaty(a, b, TreatyKind::Access, 4 + (a + b) as u32 % 5));
                }
            }
        }
        let mut dice = RngDice::for_game(seed);
        let mut rng = Rng::new(seed + 5);
        let mut steps = 0;
        while !s.is_over() && s.round < 16 && steps < 30000 {
            let legal = s.legal_actions();
            let pref = legal.iter().copied().find(|a| match a {
                Action::MarchArmy { to, .. } => s.can_stay(s.current, *to),
                Action::Counter { .. } | Action::AccessEnd { stay: true, .. } | Action::Offer { .. } => true,
                _ => false,
            });
            let a = match pref {
                Some(a) if rng.below(2) == 0 => a,
                _ => legal[rng.below(legal.len() as u32) as usize],
            };
            if s.phase == Phase::AccessEnd {
                decisions += 1;
                assert_eq!(s.actor(), s.marshals[s.pending_access_end().unwrap() as usize].owner);
            }
            let mut ev = Vec::new();
            s.apply(a, &mut dice, &mut ev).unwrap();
            counters += ev.iter().filter(|e| matches!(e, Event::OfferCountered { .. })).count();
            stayed += ev.iter().filter(|e| matches!(e, Event::StayedRegardless { .. })).count();
            for t in s.map.territory_ids() {
                let on: u32 = s.marshals.iter().filter(|m| m.territory == Some(t)).map(|m| m.units).sum();
                assert!(s.armies[t as usize] >= on, "seed {seed}: armies below the armies' units on {t}");
                let k = s.kinds_at(t);
                assert_eq!(units::total(&k), s.armies[t as usize], "seed {seed}: unit types on {t}");
                if s.guest_units_at(t) > 0 {
                    assert!(s.own_units_at(t) >= 1, "seed {seed}: {t} held only by guests");
                }
            }
            steps += 1;
        }
    }
    assert!(counters > 0 && decisions > 0 && stayed > 0, "counters {counters}, decisions {decisions}, stayed {stayed}");
}
