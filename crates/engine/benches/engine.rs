//! Micro-benchmarks of the engine's hot paths: `cargo bench -p engine`.

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use engine::*;
use std::sync::Arc;

fn map() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

/// A state partway through a random game, so the board isn't trivial.
fn mid_game(players: u8) -> GameState {
    let mut s = GameState::new(map(), Arc::new(RulesConfig::default()), players, 7);
    let mut dice = RngDice::for_game(7);
    let mut r = Rng::new(3);
    for _ in 0..300 {
        let legal = s.legal_actions();
        s.apply(*r.choose(&legal).unwrap(), &mut dice, &mut ()).unwrap();
        if s.is_over() {
            break;
        }
    }
    s
}

fn random_playout(s: &GameState, seed: u64) -> u32 {
    let mut s = s.clone();
    let mut dice = RngDice::for_game(seed);
    let mut r = Rng::new(seed);
    let mut legal = Vec::new();
    while !s.is_over() {
        s.legal_actions_into(&mut legal);
        s.apply(*r.choose(&legal).unwrap(), &mut dice, &mut ()).unwrap();
    }
    s.turn
}

fn benches(c: &mut Criterion) {
    let s = mid_game(4);
    c.bench_function("state_clone", |b| b.iter(|| black_box(&s).clone()));
    let mut buf = Vec::new();
    c.bench_function("legal_actions", |b| b.iter(|| black_box(&s).legal_actions_into(&mut buf)));
    c.bench_function("reinforcement", |b| b.iter(|| black_box(&s).reinforcement(0)));

    let mut dice = RngDice::new(Rng::new(1));
    c.bench_function("roll_3v2", |b| b.iter(|| dice.roll(black_box(3), black_box(2))));
    c.bench_function("blitz_rolled_20v15", |b| b.iter(|| dice.blitz(black_box(20), black_box(15))));
    let odds = BattleOdds::new(60);
    let mut oracle = OracleDice { odds: &odds, rng: Rng::new(1) };
    c.bench_function("blitz_oracle_20v15", |b| b.iter(|| oracle.blitz(black_box(20), black_box(15))));
    c.bench_function("p_win_lookup", |b| b.iter(|| odds.p_win(black_box(20), black_box(15))));
    c.bench_function("odds_table_build_60", |b| b.iter(|| BattleOdds::new(black_box(60))));

    let start = GameState::new(map(), Arc::new(RulesConfig { max_rounds: 100, ..Default::default() }), 4, 1);
    let mut seed = 0;
    c.bench_function("random_playout_full_game_4p", |b| {
        b.iter(|| {
            seed += 1;
            random_playout(&start, seed)
        })
    });
}

criterion_group!(engine_benches, benches);
criterion_main!(engine_benches);
