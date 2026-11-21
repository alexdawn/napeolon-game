//! Micro-benchmarks of the engine's hot paths: `cargo bench -p engine`.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion};
use engine::battle::{BlitzMethod, BlitzSampler, SampledDice};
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
    random_playout_with(s, seed, &mut RngDice::for_game(seed))
}

fn random_playout_with(s: &GameState, seed: u64, dice: &mut dyn Dice) -> u32 {
    let mut s = s.clone();
    let mut r = Rng::new(seed);
    let mut legal = Vec::new();
    while !s.is_over() {
        s.legal_actions_into(&mut legal);
        s.apply(*r.choose(&legal).unwrap(), dice, &mut ()).unwrap();
    }
    s.turn
}

/// Blitz resolution methods compared across battle sizes.
fn blitz_methods(c: &mut Criterion) {
    let sampler = BlitzSampler::new(60);
    sampler.warm();
    let odds = BattleOdds::new(60);
    let mut g = c.benchmark_group("blitz");
    for &(a, d) in &[(2u32, 1u32), (3, 2), (5, 3), (10, 8), (20, 15), (40, 30)] {
        let id = format!("{a}v{d}");
        let mut rolled = RngDice::new(Rng::new(1));
        g.bench_with_input(BenchmarkId::new("rolled", &id), &(a, d), |b, &(a, d)| {
            b.iter(|| rolled.blitz(black_box(a), black_box(d)))
        });
        let mut old = OracleDice { odds: &odds, rng: Rng::new(1) };
        g.bench_with_input(BenchmarkId::new("oracle_rebuild", &id), &(a, d), |b, &(a, d)| {
            b.iter(|| old.blitz(black_box(a), black_box(d)))
        });
        for (name, m) in [("roll_table", BlitzMethod::RollTable), ("cached_cdf", BlitzMethod::Cdf), ("cached_alias", BlitzMethod::Alias)] {
            let mut sd = SampledDice { sampler: &sampler, rng: Rng::new(1), method: m };
            g.bench_with_input(BenchmarkId::new(name, &id), &(a, d), |b, &(a, d)| {
                b.iter(|| sd.blitz(black_box(a), black_box(d)))
            });
        }
    }
    g.finish();

    // Whole random games: does the dice method matter end to end?
    let start = GameState::new(map(), Arc::new(RulesConfig { max_rounds: 100, ..Default::default() }), 4, 1);
    let mut g = c.benchmark_group("playout_dice");
    let mut seed = 0;
    g.bench_function("rolled", |b| b.iter(|| { seed += 1; random_playout(&start, seed) }));
    for (name, m) in [("roll_table", BlitzMethod::RollTable), ("cached_cdf", BlitzMethod::Cdf), ("cached_alias", BlitzMethod::Alias)] {
        g.bench_function(name, |b| {
            b.iter(|| {
                seed += 1;
                let mut d = SampledDice { sampler: &sampler, rng: Rng::new(seed), method: m };
                random_playout_with(&start, seed, &mut d)
            })
        });
    }
    g.finish();
    c.bench_function("blitz_sampler_warm_60", |b| b.iter(|| BlitzSampler::new(60).warm()));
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

criterion_group!(engine_benches, benches, blitz_methods);
criterion_main!(engine_benches);
