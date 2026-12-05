//! Rule options of the Europe balance round (`docs/europe.md`, "Balance round"): fortresses and
//! mountain strongholds (walls), and scaled province income.

use engine::rules::RulesConfig;
use engine::*;
use std::sync::Arc;

fn europe() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

/// The preset with the balance-round options off, then `f`.
fn game_with(f: impl Fn(&mut RulesConfig)) -> GameState {
    let map = europe();
    let n = map.scenario(Some("1805")).unwrap().seats() as u8;
    let mut r = RulesConfig::preset("napoleonic-europe").unwrap();
    r.scenario_rules.fortresses = false;
    r.scenario_rules.income_scale = 0;
    r.nations = Default::default();
    f(&mut r);
    GameState::new(map, Arc::new(r), n, 1)
}

fn tid(s: &GameState, name: &str) -> TerritoryId {
    s.map.territory_ids().find(|&t| s.map.territory_name(t) == name).unwrap()
}

fn seat(s: &GameState, name: &str) -> PlayerId {
    s.scenario.as_ref().unwrap().def.nations.iter().position(|n| n.name == name).unwrap() as PlayerId
}

fn give(s: &mut GameState, name: &str, p: PlayerId) {
    let t = tid(s, name);
    let old = s.owner[t as usize];
    s.territory_count[old as usize] -= 1;
    s.territory_count[p as usize] += 1;
    s.owner[t as usize] = p;
}

/// Every die hits.
struct AllHit;
impl Dice for AllHit {
    fn roll(&mut self, att: u8, def: u8) -> (u8, u8) {
        (att.min(def), 0)
    }
    fn below(&mut self, _n: u32) -> u32 {
        0
    }
    fn fleet_hits(&mut self, n: u32, _hit_on: u8) -> u32 {
        n
    }
}

// ---------------------------------------------------------------- fortresses

#[test]
fn walls_count_only_with_the_rule_and_for_the_right_holder() {
    let off = game_with(|_| {});
    let mut s = game_with(|r| r.scenario_rules.fortresses = true);
    let (swiss, bohemia, paris) = (tid(&s, "Switzerland"), tid(&s, "Bohemia"), tid(&s, "Île-de-France and Picardy"));
    assert_eq!(off.walls(swiss), 0);
    assert_eq!(off.defence_kinds(swiss), off.kinds_at(swiss));
    assert_eq!(s.walls(swiss), 3);
    assert_eq!(s.walls(bohemia), 2);
    assert_eq!(s.walls(paris), 0);
    assert_eq!(s.defence_kinds(swiss)[0], s.kinds_at(swiss)[0] + 3);
    assert_eq!(s.defence_armies(bohemia), s.armies[bohemia as usize] + 2);
    // The Alps serve whoever holds them; the Bohemian fortresses only Austria.
    let france = seat(&s, "France");
    give(&mut s, "Switzerland", france);
    give(&mut s, "Bohemia", france);
    assert_eq!(s.walls(swiss), 3);
    assert_eq!(s.walls(bohemia), 0);
    // Without unit types the walls do nothing.
    let plain = game_with(|r| {
        r.scenario_rules.fortresses = true;
        r.units.enabled = false;
    });
    assert_eq!(plain.walls(swiss), 0);
}

/// France blitzes Switzerland (3 infantry) from Burgundy with 4 infantry; every die hits.
fn blitz_switzerland(fortresses: bool) -> (GameState, Vec<Event>) {
    // The skirmish rules (garrison battles off), fought to the end at once.
    let mut s = game_with(|r| {
        r.scenario_rules.fortresses = fortresses;
        r.battles.garrison = false;
    });
    let (burgundy, swiss) = (tid(&s, "Burgundy and Lyonnais"), tid(&s, "Switzerland"));
    assert_eq!(s.current, seat(&s, "France"));
    assert_eq!(s.armies[swiss as usize], 3);
    s.armies[burgundy as usize] = 5;
    s.pool = 0;
    s.phase = Phase::Attack;
    let mut ev = Vec::new();
    s.apply(Action::Blitz { from: burgundy, to: swiss }, &mut AllHit, &mut ev).unwrap();
    (s, ev)
}

#[test]
fn walls_take_the_hits_first_and_are_not_reported_as_losses() {
    // Without walls: 4 hits kill the 3 Swiss, and France takes the canton.
    let (s, _) = blitz_switzerland(false);
    let swiss = tid(&s, "Switzerland");
    assert_eq!(s.owner[swiss as usize], seat(&s, "France"));
    // With the Alps (3 walls): the 4 hits take the walls and one Swiss; the 6 defenders' hits
    // destroy the attack. Only the real loss is in the battle event, so replays stay exact.
    let (s, ev) = blitz_switzerland(true);
    assert_eq!(s.owner[swiss as usize], seat(&s, "Switzerland"));
    assert_eq!(s.armies[swiss as usize], 2);
    let losses: Vec<(u32, u32)> = ev
        .iter()
        .filter_map(|e| match e {
            Event::Battle { attacker_losses, defender_losses, .. } => Some((*attacker_losses, *defender_losses)),
            _ => None,
        })
        .collect();
    assert_eq!(losses, vec![(4, 1)]);
    assert_eq!(s.armies[tid(&s, "Burgundy and Lyonnais") as usize], 1);
}

#[test]
fn army_battles_and_previews_count_the_walls() {
    let mut s = game_with(|r| r.scenario_rules.fortresses = true);
    let austria = seat(&s, "Austria");
    let prussia = seat(&s, "Prussia");
    let bohemia = tid(&s, "Bohemia");
    // A Prussian army in Saxony (next to Bohemia) previews the battle with the walls in it.
    let m = s.marshals.iter().position(|m| m.owner == prussia).unwrap() as MarshalId;
    let (_, d) = s.preview_battle_kinds(m, bohemia);
    let mut plain = s.clone();
    plain.rules = Arc::new(RulesConfig { scenario_rules: ScenarioRules { fortresses: false, ..s.rules.scenario_rules.clone() }, ..(*s.rules).clone() });
    let (_, d0) = plain.preview_battle_kinds(m, bohemia);
    assert_eq!(units::total(&d), units::total(&d0) + 2);
    // The home-only walls fall away once Austria has lost Bohemia.
    give(&mut s, "Bohemia", prussia);
    assert_eq!(s.walls(bohemia), 0);
    let _ = austria;
}

/// Random games with the walls and scaled income on run to the end without breaking the
/// invariants (no territory left empty outside an occupation or a battle; no underflow).
#[test]
fn random_games_with_fortresses_replay() {
    for seed in 0..4 {
        let mut s = game_with(|r| {
            r.scenario_rules.fortresses = true;
            r.scenario_rules.income_scale = 5;
        });
        let mut dice = RngDice::for_game(seed);
        let mut pick = Rng::new(seed ^ 0xBA1A);
        let mut steps = 0;
        while s.result.is_none() && steps < 4000 {
            let legal = s.legal_actions();
            let a = legal[pick.below(legal.len() as u32) as usize];
            s.apply(a, &mut dice, &mut ()).unwrap();
            steps += 1;
            for t in 0..s.map.num_territories() {
                assert!(s.armies[t] > 0 || matches!(s.phase, Phase::Occupy { .. }) || s.battle.is_some(), "territory {t} empty");
            }
        }
    }
}

// ---------------------------------------------------------------- scaled province income

#[test]
fn scaled_income_pays_points_and_carries_the_rest() {
    let mut s = game_with(|r| r.scenario_rules.income_scale = 5);
    // Points: France 31 + 11 home x 2 = 53 -> 10 (3 carried); Britain 16 + 10 = 26 -> 5, + 3
    // trade; Austria 23 + 10 = 33 -> 6; Prussia 28 + 12 = 40 -> 8; Russia 26 + 14 = 40 -> 8,
    // - 2 until reformed; Spain 16 + 12 = 28 -> 5, + 1 trade; Ottomans 27 + 16 = 43 -> 8 (no reform penalty since
    // preset round 4).
    let want = [("France", 10), ("Britain", 8), ("Austria", 6), ("Prussia", 8), ("Russia", 6), ("Spain", 6), ("Ottomans", 8)];
    let france = seat(&s, "France");
    assert_eq!(s.pool, 10, "France's first turn has started");
    assert_eq!(s.income_carry[france as usize], 3);
    for (name, inc) in want {
        let p = seat(&s, name);
        if p != france {
            assert_eq!(s.reinforcement(p), inc, "{name}");
        }
    }
    // With the carried 3, France's next income is 56 / 5 = 11.
    assert_eq!(s.reinforcement(france), 11);
    assert_eq!(s.province_points(france), 53);
    // Every province pays something: Transylvania (1 point) to France.
    give(&mut s, "Transylvania", france);
    assert_eq!(s.province_points(france), 54);
    let austria = seat(&s, "Austria");
    assert_eq!(s.province_points(austria), 33 - 1 - 2);
    // Minors earn the same way: Bavaria 5 + 1 + 2 x 2 = 10 -> 2.
    assert_eq!(s.reinforcement(seat(&s, "Bavaria")), 2);
    // Off: the whole-unit values.
    let off = game_with(|_| {});
    assert_eq!(off.reinforcement(austria), 7);
    assert!(off.income_carry.iter().all(|&c| c == 0));
}

// ---------------------------------------------------------------- treaties

#[test]
fn treaty_partners_cannot_attack_each_other_while_it_holds() {
    let mut s = game_with(|r| r.nations.treaties = true);
    let (austria, prussia, france) = (seat(&s, "Austria"), seat(&s, "Prussia"), seat(&s, "France"));
    assert!(s.at_peace(austria, prussia) && s.at_peace(prussia, austria));
    assert!(!s.at_peace(austria, france));
    let off = game_with(|_| {});
    assert!(!off.at_peace(austria, prussia));
    // Austria's turn, attack phase: no attack or march on Prussia is legal; on Bavaria it is.
    s.current = austria;
    s.pool = 0;
    s.phase = Phase::Attack;
    let (bohemia, saxony, bavaria) = (tid(&s, "Bohemia"), tid(&s, "Saxony"), tid(&s, "Bavaria"));
    let legal = s.legal_actions();
    assert!(!legal.iter().any(|a| matches!(a, Action::Blitz { to, .. } | Action::Attack { to, .. } if *to == saxony)));
    assert!(legal.iter().any(|a| matches!(a, Action::Blitz { from, to } if *from == bohemia && *to == bavaria)));
    assert!(s.check(&Action::Blitz { from: bohemia, to: saxony }).is_err());
    for a in &legal {
        if let Action::MarchArmy { to, .. } = a {
            assert_ne!(s.owner[*to as usize], prussia);
        }
    }
    // After the treaty's last round it lapses.
    let until = s.politics().unwrap().peace_until(austria, prussia);
    s.round = until + 1;
    assert!(!s.at_peace(austria, prussia));
    assert!(s.check(&Action::Blitz { from: bohemia, to: saxony }).is_ok());
}
