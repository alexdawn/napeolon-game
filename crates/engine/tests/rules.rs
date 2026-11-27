//! Rule tests: invariants over many random games, determinism, perft regression and
//! hand-built scenarios.

use engine::cards::{Card, CardKind};
use engine::mapgen::{generate, MapGenConfig};
use engine::rules::{FortifyMode, SetupMode};
use engine::*;
use std::sync::Arc;

fn twin_seas() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn check_invariants(s: &GameState) {
    let n = s.map.num_territories();
    let np = s.num_players as usize;
    // Territory counts match ownership; alive <=> owns territory.
    let mut counts = vec![0u32; np];
    for t in 0..n {
        counts[s.owner[t] as usize] += 1;
    }
    assert_eq!(counts, s.territory_count, "territory counts");
    for p in 0..np {
        assert_eq!(s.alive[p], counts[p] > 0, "alive flag for {p}");
        if !s.alive[p] {
            assert!(s.hands[p].is_empty(), "dead player holds cards");
        }
    }
    // Every territory holds an army, except the conquered one while waiting to occupy.
    for t in 0..n {
        let occupying = matches!(s.phase, Phase::Occupy { to, .. } if to as usize == t);
        if occupying {
            assert_eq!(s.armies[t], 0);
        } else {
            assert!(s.armies[t] >= 1, "territory {t} empty in {:?}", s.phase);
        }
    }
    // Cards are conserved.
    let total: usize = s.deck.len() + s.discard.len() + s.hands.iter().map(|h| h.len()).sum::<usize>();
    assert_eq!(total, n + s.rules.wild_cards as usize, "card conservation");
    // Current player is alive while the game runs.
    if !s.is_over() {
        assert!(s.alive[s.current as usize]);
    }
    // (During Occupy straight after an elimination the hand may be large; ForcedTrade follows.)
    if matches!(s.phase, Phase::Attack | Phase::Fortify) {
        assert!(s.hands[s.current as usize].len() < s.rules.elimination_trade_hand);
    }
}

/// Play a random game, checking invariants and that every legal action really is legal.
fn random_game(map: Arc<Map>, rules: RulesConfig, players: u8, seed: u64) -> GameState {
    let rules = Arc::new(rules);
    let mut s = GameState::new(map, rules, players, seed);
    let mut dice = RngDice::for_game(seed);
    let mut rng = Rng::new(seed ^ 0xABCD);
    let mut legal = Vec::new();
    let mut steps = 0;
    check_invariants(&s);
    while !s.is_over() {
        s.legal_actions_into(&mut legal);
        assert!(!legal.is_empty(), "no legal actions in {:?}", s.phase);
        for a in &legal {
            s.check(a).unwrap_or_else(|e| panic!("listed action rejected: {e}"));
        }
        // Prefer ending phases sometimes so games progress, but stay random.
        let a = *rng.choose(&legal).unwrap();
        let mut events = Vec::new();
        s.apply(a, &mut dice, &mut events).unwrap();
        check_invariants(&s);
        steps += 1;
        assert!(steps < 2_000_000, "game did not terminate");
    }
    let r = s.result.as_ref().unwrap();
    assert_eq!(r.placements.len(), players as usize);
    let mut sorted = r.placements.clone();
    sorted.sort();
    assert_eq!(sorted, (0..players).collect::<Vec<_>>());
    if r.reason == EndReason::Conquest {
        assert_eq!(s.alive.iter().filter(|&&a| a).count(), 1);
        assert_eq!(r.winner, Some(r.placements[0]));
    }
    s
}

#[test]
fn random_games_keep_invariants() {
    let map = twin_seas();
    for seed in 0..150 {
        let players = 2 + (seed % 5) as u8;
        random_game(map.clone(), RulesConfig { max_rounds: 60, ..Default::default() }, players, seed);
    }
}

#[test]
fn rule_variants_keep_invariants() {
    let map = twin_seas();
    for seed in 0..60 {
        let rules = RulesConfig {
            setup: if seed % 2 == 0 { SetupMode::DealAndPlace } else { SetupMode::DealAndRandomPlace },
            fortify: if seed % 3 == 0 { FortifyMode::Adjacent } else { FortifyMode::Connected },
            card_bonus: if seed % 4 < 2 { cards::CardBonus::Fixed } else { cards::CardBonus::Escalating },
            max_rounds: 40,
            ..Default::default()
        };
        random_game(map.clone(), rules, 3 + (seed % 3) as u8, seed);
    }
}

#[test]
fn generated_maps_play() {
    for seed in 0..30 {
        let cfg = MapGenConfig { territories: 20 + (seed as usize % 4) * 15, regions: 4 + seed as usize % 5, ..Default::default() };
        let map = Arc::new(generate(&cfg, seed).unwrap());
        random_game(map, RulesConfig { max_rounds: 30, ..Default::default() }, 4, seed);
    }
}

fn game_fingerprint(seed: u64) -> (Vec<u8>, Vec<u32>, GameResult) {
    let s = random_game(twin_seas(), RulesConfig { max_rounds: 50, ..Default::default() }, 4, seed);
    (s.owner.clone(), s.armies.clone(), s.result.unwrap())
}

#[test]
fn deterministic_given_seed() {
    for seed in [1, 2, 99] {
        assert_eq!(game_fingerprint(seed), game_fingerprint(seed));
    }
    assert_ne!(game_fingerprint(1), game_fingerprint(2));
}

/// Count leaf states after `depth` decisions, with fixed dice. Like chess "perft", this
/// catches unintended changes to move generation.
fn perft(s: &GameState, depth: u32, seed: u64) -> u64 {
    if depth == 0 || s.is_over() {
        return 1;
    }
    let mut total = 0;
    for a in s.legal_actions() {
        let mut c = s.clone();
        let mut dice = RngDice::for_game(seed);
        c.apply(a, &mut dice, &mut ()).unwrap();
        total += perft(&c, depth - 1, seed);
    }
    total
}

#[test]
fn perft_regression() {
    let s = GameState::new(twin_seas(), Arc::new(RulesConfig::default()), 3, 5);
    let counts: Vec<u64> = (1..=3).map(|d| perft(&s, d, 5)).collect();
    // If these change, check whether the change to move generation was intended, then update.
    assert_eq!(counts, PERFT_EXPECTED.to_vec(), "perft counts changed");
}
const PERFT_EXPECTED: [u64; 3] = [18, 579, 18101];

#[test]
fn reinforcement_rules() {
    let map = twin_seas();
    let mut s = GameState::new(map.clone(), Arc::new(RulesConfig::default()), 3, 1);
    // Give player 0 all of Southern Isles (region 3: 14, 15, 16; bonus 2) and 12 territories in total.
    for t in 0..25 {
        s.owner[t] = if t < 9 || (14..=16).contains(&t) { 0 } else { 1 + (t % 2) as u8 };
    }
    s.territory_count = vec![12, 0, 0];
    for t in 0..25 {
        if s.owner[t] != 0 {
            s.territory_count[s.owner[t] as usize] += 1;
        }
    }
    // 12/3 = 4, plus Southern Isles 2, plus Northreach (0-3, bonus 3) and Westmarch (4-7, bonus 3).
    assert_eq!(s.reinforcement(0), 4 + 2 + 3 + 3);
    // The minimum of 3 applies.
    assert_eq!(s.reinforcement(1), 3.max(s.territory_count[1] / 3));

    // Upkeep: one army less per `upkeep` armies held, down to 1.
    let mut rules = RulesConfig { upkeep: 10, ..Default::default() };
    s.rules = Arc::new(rules.clone());
    for t in 0..25 {
        s.armies[t] = if s.owner[t] == 0 { 5 } else { 1 };
    }
    assert_eq!(s.army_total(0), 60);
    assert_eq!(s.reinforcement(0), 12 - 6);
    rules.upkeep = 4;
    s.rules = Arc::new(rules);
    assert_eq!(s.reinforcement(0), 1);
    assert!(!serde_json::to_string(&RulesConfig::default()).unwrap().contains("upkeep"));
}

#[test]
fn upkeep_games_keep_invariants() {
    let map = twin_seas();
    for seed in 0..20 {
        let rules = RulesConfig { upkeep: 5 + seed as u32, max_rounds: 60, ..Default::default() };
        random_game(map.clone(), rules, 3 + (seed % 3) as u8, seed);
    }
}

#[test]
fn illegal_actions_rejected() {
    let s = GameState::new(twin_seas(), Arc::new(RulesConfig::default()), 3, 1);
    assert_eq!(s.phase, Phase::Reinforce);
    let theirs = (0..25u16).find(|&t| s.owner[t as usize] != 0).unwrap();
    let mine = (0..25u16).find(|&t| s.owner[t as usize] == 0).unwrap();
    assert!(s.check(&Action::Place { territory: theirs, count: 1 }).is_err());
    assert!(s.check(&Action::Place { territory: mine, count: s.pool + 1 }).is_err());
    assert!(s.check(&Action::Place { territory: mine, count: 0 }).is_err());
    assert!(s.check(&Action::EndAttack).is_err());
    assert!(s.check(&Action::TradeCards { cards: [0, 1, 2] }).is_err());
    assert!(s.check(&Action::Place { territory: 999, count: 1 }).is_err());
    assert!(s.check(&Action::Place { territory: mine, count: s.pool }).is_ok());
}

/// Dice that always give the same result: the attacker wins every roll.
struct AttackerWins;
impl Dice for AttackerWins {
    fn roll(&mut self, att: u8, def: u8) -> (u8, u8) {
        (0, att.min(def))
    }
    fn below(&mut self, _n: u32) -> u32 {
        0
    }
}

/// Set up a two-player position: player 0 on everything except `enemy`, which player 1 holds
/// with 1 army each.
fn two_player_position(enemy: &[u16]) -> GameState {
    let mut s = GameState::new(twin_seas(), Arc::new(RulesConfig::default()), 2, 1);
    for t in 0..25u16 {
        s.owner[t as usize] = if enemy.contains(&t) { 1 } else { 0 };
        s.armies[t as usize] = if enemy.contains(&t) { 1 } else { 5 };
    }
    s.territory_count = vec![25 - enemy.len() as u32, enemy.len() as u32];
    s.current = 0;
    s.phase = Phase::Attack;
    s.pool = 0;
    s
}

#[test]
fn conquest_occupy_and_win() {
    // Player 1 holds Frostholm (0) and Pinegate (1).
    let mut s = two_player_position(&[0, 1]);
    let mut ev = Vec::new();
    s.apply(Action::Attack { from: 2, to: 0, dice: 3 }, &mut AttackerWins, &mut ev).unwrap();
    assert_eq!(s.phase, Phase::Occupy { from: 2, to: 0, min: 3 });
    assert!(s.check(&Action::Occupy { count: 2 }).is_err());
    assert!(s.check(&Action::Occupy { count: 5 }).is_err());
    s.apply(Action::Occupy { count: 4 }, &mut AttackerWins, &mut ev).unwrap();
    assert_eq!((s.armies[2], s.armies[0], s.owner[0]), (1, 4, 0));
    assert_eq!(s.phase, Phase::Attack);
    // Taking the last territory wins at once and moves armies in automatically.
    s.apply(Action::Blitz { from: 3, to: 1 }, &mut AttackerWins, &mut ev).unwrap();
    assert!(s.is_over());
    let r = s.result.clone().unwrap();
    assert_eq!((r.winner, r.reason, r.placements.clone()), (Some(0), EndReason::Conquest, vec![0, 1]));
    assert!(s.armies[1] >= 1);
    assert!(ev.iter().any(|e| matches!(e, Event::Eliminated { player: 1, by: 0, .. })));
}

#[test]
fn elimination_card_transfer_forces_trade() {
    // Three players. Player 2 holds only Frostholm and 4 cards; player 0 holds 2 cards.
    let mut s = GameState::new(twin_seas(), Arc::new(RulesConfig::default()), 3, 1);
    for t in 0..25u16 {
        s.owner[t as usize] = if t == 0 { 2 } else if t >= 20 { 1 } else { 0 };
        s.armies[t as usize] = if t == 0 { 1 } else { 5 };
    }
    s.territory_count = vec![19, 5, 1];
    let inf = |t| Card { territory: Some(t), kind: CardKind::Infantry };
    let all: Vec<Card> = s.deck.clone();
    s.deck.clear();
    s.hands = vec![vec![inf(5), inf(6)], vec![], vec![inf(7), inf(8), inf(9), inf(10)]];
    // Keep card conservation: put the rest in the discard pile.
    s.discard = all.into_iter().filter(|c| !matches!(c.territory, Some(5..=10))).collect();
    s.current = 0;
    s.phase = Phase::Attack;
    s.pool = 0;
    let mut ev = Vec::new();
    s.apply(Action::Blitz { from: 2, to: 0 }, &mut AttackerWins, &mut ev).unwrap();
    assert!(!s.alive[2]);
    assert_eq!(s.hands[0].len(), 6);
    if let Phase::Occupy { .. } = s.phase {
        s.apply(Action::Occupy { count: 3 }, &mut AttackerWins, &mut ev).unwrap();
    }
    assert_eq!(s.phase, Phase::ForcedTrade);
    let legal = s.legal_actions();
    assert!(legal.iter().all(|a| matches!(a, Action::TradeCards { .. })));
    s.apply(legal[0], &mut AttackerWins, &mut ev).unwrap();
    // 3 cards left (< 5), and armies to place -> place, then back to attack.
    assert_eq!(s.phase, Phase::PlaceAfterTrade);
    let pool = s.pool;
    assert!(pool >= 4);
    s.apply(Action::Place { territory: 5, count: pool }, &mut AttackerWins, &mut ev).unwrap();
    assert_eq!(s.phase, Phase::Attack);
}

#[test]
fn card_drawn_only_after_conquest() {
    let mut s = two_player_position(&[0, 1, 24]);
    let mut ev = Vec::new();
    s.apply(Action::EndAttack, &mut AttackerWins, &mut ev).unwrap();
    s.apply(Action::EndTurn, &mut AttackerWins, &mut ev).unwrap();
    assert!(s.hands[0].is_empty());
    assert_eq!(s.current, 1);
    // Player 1's turn: just end it.
    let pool = s.pool;
    s.apply(Action::Place { territory: 0, count: pool }, &mut AttackerWins, &mut ev).unwrap();
    s.apply(Action::EndAttack, &mut AttackerWins, &mut ev).unwrap();
    s.apply(Action::EndTurn, &mut AttackerWins, &mut ev).unwrap();
    // Player 0 conquers once and gets one card.
    let pool = s.pool;
    s.apply(Action::Place { territory: 23, count: pool }, &mut AttackerWins, &mut ev).unwrap();
    s.apply(Action::Blitz { from: 23, to: 24 }, &mut AttackerWins, &mut ev).unwrap();
    if let Phase::Occupy { min, .. } = s.phase {
        s.apply(Action::Occupy { count: min }, &mut AttackerWins, &mut ev).unwrap();
    }
    s.apply(Action::EndAttack, &mut AttackerWins, &mut ev).unwrap();
    s.apply(Action::EndTurn, &mut AttackerWins, &mut ev).unwrap();
    assert_eq!(s.hands[0].len(), 1);
}

#[test]
fn fortify_modes() {
    let mut s = two_player_position(&[24]);
    s.phase = Phase::Fortify;
    // 0 and 22 are not adjacent but are connected through territories player 0 owns.
    let a = Action::Fortify { from: 0, to: 22, count: 2 };
    assert!(s.check(&a).is_ok());
    let mut rules = (*s.rules).clone();
    rules.fortify = FortifyMode::Adjacent;
    s.rules = Arc::new(rules);
    assert!(s.check(&a).is_err());
    assert!(s.check(&Action::Fortify { from: 0, to: 1, count: 4 }).is_ok());
    assert!(s.check(&Action::Fortify { from: 0, to: 1, count: 5 }).is_err(), "must leave one behind");
}

#[test]
fn turn_limit_adjudicates() {
    let s = random_game(twin_seas(), RulesConfig { max_rounds: 2, ..Default::default() }, 4, 3);
    let r = s.result.clone().unwrap();
    assert_eq!(r.reason, EndReason::TurnLimit);
    assert_eq!(r.winner, None);
    let st = s.stats();
    // Alive players are ranked by territory count.
    let alive: Vec<u8> = r.placements.iter().copied().filter(|&p| s.alive[p as usize]).collect();
    for w in alive.windows(2) {
        assert!(st.territories[w[0] as usize] >= st.territories[w[1] as usize]);
    }
}
