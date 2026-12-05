//! Runner tests: log determinism, log replay consistency (the viewer contract), tournaments.

use ai::{build_agent, Agent, AgentSpec, AGENT_KINDS};
use arena::*;
use engine::mapgen::{generate, MapGenConfig};
use engine::{Map, RulesConfig};
use serde_json::Value;
use std::sync::Arc;

fn twin_seas() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

fn agents(specs: &[&str]) -> (Vec<Box<dyn Agent>>, Vec<String>) {
    let s: Vec<AgentSpec> = specs.iter().map(|x| AgentSpec::parse(x).unwrap()).collect();
    (s.iter().map(|x| build_agent(x).unwrap()).collect(), s.iter().map(|x| x.label.clone()).collect())
}

fn log_game(map: Arc<Map>, specs: &[&str], seed: u64) -> Vec<u8> {
    let (mut a, labels) = agents(specs);
    let ms = MatchSpec { map, map_file: Some("maps/x.json".into()), rules: Arc::new(RulesConfig::default()), seed };
    let mut buf = Vec::new();
    play_match(&ms, &mut a, &labels, Some(&mut buf), true).unwrap();
    buf
}

#[test]
fn logs_are_byte_identical_for_same_seed() {
    let specs = ["greedy", "aggressive", "random", "passive"];
    assert_eq!(log_game(twin_seas(), &specs, 11), log_game(twin_seas(), &specs, 11));
    assert_ne!(log_game(twin_seas(), &specs, 11), log_game(twin_seas(), &specs, 12));

    // MCTS traces include wall-clock `time_us`; everything else must match exactly.
    let strip = |log: Vec<u8>| {
        let s = String::from_utf8(log).unwrap();
        let mut out = String::new();
        let mut rest = s.as_str();
        while let Some(i) = rest.find("\"time_us\":") {
            let j = i + "\"time_us\":".len();
            out.push_str(&rest[..j]);
            rest = rest[j..].trim_start_matches(|c: char| c.is_ascii_digit());
        }
        out.push_str(rest);
        out
    };
    let specs = ["mcts:iterations=40", "greedy", "mcts:iterations=30,selection=puct,rollout_policy=greedy,rollout_epsilon=0.2", "aggressive"];
    assert_eq!(strip(log_game(twin_seas(), &specs, 4)), strip(log_game(twin_seas(), &specs, 4)));
}

/// Rebuild the board from `setup` + events exactly as docs/log-format.md says, and check it
/// against every `turn_end` line.
fn replay_and_check(log: &[u8], map: &Map) {
    let lines: Vec<Value> = std::str::from_utf8(log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[0]["type"], "header");
    assert_eq!(lines[1]["type"], "setup");
    assert_eq!(lines.last().unwrap()["type"], "result");
    let np = lines[0]["players"].as_array().unwrap().len();
    let mut owner: Vec<usize> = serde_json::from_value(lines[1]["owner"].clone()).unwrap();
    let mut armies: Vec<i64> = serde_json::from_value(lines[1]["armies"].clone()).unwrap();
    // Ships by id: (owner, zone, cargo).
    let mut ships: std::collections::BTreeMap<usize, (usize, usize, i64)> = Default::default();
    let mut seq = 0;
    for l in &lines[2..] {
        match l["type"].as_str().unwrap() {
            "action" => {
                assert_eq!(l["seq"], seq);
                seq += 1;
                for e in l["events"].as_array().unwrap() {
                    let u = |k: &str| e[k].as_u64().unwrap() as usize;
                    match e["kind"].as_str().unwrap() {
                        "placed" => armies[u("territory")] += u("count") as i64,
                        "battle" => {
                            armies[u("from")] -= u("attacker_losses") as i64;
                            armies[u("to")] -= u("defender_losses") as i64;
                        }
                        "conquered" => {
                            assert_eq!(armies[u("to")], 0);
                            assert_eq!(owner[u("to")], u("previous_owner"));
                            owner[u("to")] = u("player");
                        }
                        "moved" => {
                            armies[u("from")] -= u("count") as i64;
                            armies[u("to")] += u("count") as i64;
                        }
                        "army_moved" => {
                            assert_eq!(owner[u("to")], u("player"));
                            armies[u("from")] -= u("count") as i64;
                            armies[u("to")] += u("count") as i64;
                        }
                        "army_battle" | "marshal_victory" | "marshal_level" | "marshal_lost" | "marshal_placed" | "army_size"
                        | "reinforcements_lost" | "retreat" | "army_joined" => {}
                        "army_losses" | "pursuit" => {
                            armies[u("territory")] -= u("count") as i64;
                        }
                        "attrition" => {
                            assert_eq!(owner[u("territory")], u("player"));
                            armies[u("territory")] -= u("count") as i64;
                        }
                        "ship_built" => {
                            assert!(ships.insert(u("ship"), (u("player"), u("zone"), 0)).is_none());
                        }
                        "loaded" => {
                            armies[u("from")] -= u("count") as i64;
                            ships.get_mut(&u("ship")).unwrap().2 += u("count") as i64;
                        }
                        "ship_moved" => {
                            let sh = ships.get_mut(&u("ship")).unwrap();
                            assert_eq!((sh.0, sh.1), (u("player"), u("from")));
                            sh.1 = u("to");
                        }
                        "naval_battle" => {}
                        "ship_sunk" => {
                            let sh = ships.remove(&u("ship")).unwrap();
                            assert_eq!((sh.0, sh.1, sh.2), (u("owner"), u("zone"), u("cargo") as i64));
                        }
                        "unloaded" => {
                            let sh = ships.get_mut(&u("ship")).unwrap();
                            assert!(sh.2 >= u("count") as i64);
                            sh.2 -= u("count") as i64;
                            assert_eq!(owner[u("to")], u("player"));
                            armies[u("to")] += u("count") as i64;
                        }
                        "landed" => {
                            let sh = ships.get_mut(&u("ship")).unwrap();
                            assert_eq!(sh.2, u("count") as i64);
                            sh.2 = 0;
                            assert_eq!(owner[u("to")], u("previous_owner"));
                            armies[u("to")] -= u("defender_losses") as i64;
                            if e["conquered"].as_bool().unwrap() {
                                assert_eq!(armies[u("to")], 0);
                                owner[u("to")] = u("player");
                                armies[u("to")] = (u("count") - u("attacker_losses")) as i64;
                            }
                        }
                        "cards_traded" | "card_drawn" | "eliminated" | "turn_started" | "game_over" | "ship_grouped" => {}
                        other => panic!("unknown event {other}"),
                    }
                }
                assert!(armies.iter().all(|&a| a >= 0));
            }
            "turn_end" => {
                let mut terr = vec![0u64; np];
                let mut arm = vec![0i64; np];
                for t in 0..map.num_territories() {
                    terr[owner[t]] += 1;
                    arm[owner[t]] += armies[t];
                }
                for &(o, _, cargo) in ships.values() {
                    arm[o] += cargo;
                }
                let want_t: Vec<u64> = serde_json::from_value(l["territories"].clone()).unwrap();
                let want_a: Vec<i64> = serde_json::from_value(l["armies"].clone()).unwrap();
                assert_eq!(terr, want_t, "territories at turn {}", l["turn"]);
                assert_eq!(arm, want_a, "armies at turn {}", l["turn"]);
            }
            "result" => {}
            other => panic!("unknown line type {other}"),
        }
    }
}

#[test]
fn log_replay_matches_engine_state() {
    let map = twin_seas();
    for seed in 0..10 {
        let log = log_game(map.clone(), &["greedy", "aggressive", "random", "greedy:attack_threshold=0.8"], seed);
        replay_and_check(&log, &map);
    }
    let gen = Arc::new(generate(&MapGenConfig::default(), 4).unwrap());
    for seed in 0..5 {
        replay_and_check(&log_game(gen.clone(), &["greedy", "random", "passive"], seed), &gen);
    }
}

/// Small-budget MCTS variants exercising every config option.
const MCTS_VARIANTS: &[&str] = &[
    "mcts:iterations=40",
    "mcts:iterations=40,rollout_policy=greedy",
    "mcts:iterations=40,rollout_policy=random,rollout_turns=2",
    "mcts:iterations=40,rollout_policy=greedy,rollout_epsilon=0.3",
    "mcts:iterations=40,selection=puct,c_puct=2.5,prior_temperature=0.5",
    "mcts:iterations=40,selection=puct,rollout_policy=greedy,backup=paranoid",
    "mcts:iterations=40,expansion=prior,eval=regions,w_regions=2",
    "mcts:iterations=40,coarse_actions=false,rollout_turns=0,selection=puct",
    "mcts:iterations=40,selection=puct,rollout_policy=greedy,eval=learned,reuse_tree=true",
    "mcts:iterations=40,selection=puct,rollout_policy=greedy,trade_sets=distinct,trade_prior=0,rollout_trade=forced,w_cards=0.5",
    "mcts:iterations=40,expansion=prior,trade_prior=-1.5,rollout_trade=full_value,rollout_policy=random",
];

/// The card options under both bonus schemes, where forced trades and eliminations happen.
#[test]
fn card_options_play_legally_under_both_bonus_schemes() {
    let variants = [
        "mcts:iterations=30,selection=puct,rollout_policy=greedy,trade_sets=distinct,trade_prior=0,rollout_trade=forced,w_cards=0.5",
        "mcts:iterations=30,selection=puct,rollout_policy=greedy,trade_sets=distinct,trade_prior=1,rollout_trade=full_value",
        "mcts:iterations=30,expansion=prior,trade_prior=0,rollout_trade=forced,rollout_epsilon=0.3",
    ];
    for (i, bonus) in ["escalating", "fixed"].iter().enumerate() {
        let rules: RulesConfig = serde_json::from_str(&format!(r#"{{"card_bonus":"{bonus}"}}"#)).unwrap();
        for seed in 0..3u64 {
            let specs = [variants[(seed as usize + i) % 3], "greedy", variants[(seed as usize + i + 1) % 3], "aggressive"];
            let (mut a, labels) = agents(&specs);
            let ms = MatchSpec { map: twin_seas(), map_file: None, rules: Arc::new(rules.clone()), seed };
            play_match(&ms, &mut a, &labels, None, false).unwrap();
        }
    }
}

#[test]
fn every_agent_plays_legally_on_many_maps() {
    let mut maps = vec![twin_seas()];
    for seed in 0..4 {
        maps.push(Arc::new(generate(&MapGenConfig { territories: 30 + seed as usize * 10, ..Default::default() }, seed).unwrap()));
    }
    for (i, map) in maps.iter().enumerate() {
        for seed in 0..5 {
            let mut specs: Vec<&str> = AGENT_KINDS.iter().filter(|&&k| k != "mcts").copied().collect();
            specs.push(MCTS_VARIANTS[(seed as usize + i) % MCTS_VARIANTS.len()]);
            let k = specs.len();
            specs.rotate_left((seed as usize + i) % k);
            let (mut a, labels) = agents(&specs);
            let ms = MatchSpec { map: map.clone(), map_file: None, rules: Arc::new(RulesConfig::default()), seed };
            play_match(&ms, &mut a, &labels, None, false).unwrap();
        }
    }
}

#[test]
fn tournament_is_thread_count_independent() {
    let spec = TournamentSpec {
        maps: vec![NamedMap { file: "maps/twin-seas.json".into(), map: twin_seas() }],
        agents: ["greedy", "aggressive", "random"].iter().map(|s| AgentSpec::parse(s).unwrap()).collect(),
        players: 3,
        deals: 4,
        seed: 9,
        rules: Arc::new(RulesConfig::default()),
        log_dir: None,
        trace: false,
        resume: false,
    };
    let jobs = schedule(&spec);
    assert_eq!(jobs.len(), 4 * 3);
    let key = |rows: &[SeatResult]| rows.iter().map(|r| (r.job.id, r.seat, r.agent, r.placement)).collect::<Vec<_>>();
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| run_tournament(&spec, &jobs).unwrap());
    let many = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap().install(|| run_tournament(&spec, &jobs).unwrap());
    assert_eq!(key(&one), key(&many));
    // Every agent sits in every seat once per deal.
    for a in 0..3 {
        for seat in 0..3 {
            assert_eq!(one.iter().filter(|r| r.agent == a && r.seat == seat).count(), 4);
        }
    }
}

/// FNV-1a, so a golden log can be pinned by a short constant.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Pins greedy's log (with traces). Originally taken before greedy's policy-API refactor;
/// retaken on 2026-11-28 when the defaults became `compact_weight=1, attack_threshold=0.7`
/// (`old_greedy_defaults_reproduce_old_logs` checks the old defaults still play as before).
#[test]
fn greedy_log_matches_golden() {
    let log = log_game(twin_seas(), &["greedy", "greedy", "greedy", "greedy:attack_threshold=0.8"], 5);
    assert_eq!(fnv1a(&log), GREEDY_GOLDEN, "greedy log changed: got {:#018x}", fnv1a(&log));
}
const GREEDY_GOLDEN: u64 = 0x711c89dc5d2cf66b;

/// An interrupted tournament resumed with `resume` gives the same results as an uninterrupted
/// one: finished games are read back (from `.done` records, or from the log alone for logs
/// written before records existed), and unfinished or missing games are replayed.
#[test]
fn resumed_tournament_matches_uninterrupted() {
    let dir = std::env::temp_dir().join(format!("arena-resume-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let spec = TournamentSpec {
        maps: vec![NamedMap { file: "maps/twin-seas.json".into(), map: twin_seas() }],
        agents: ["greedy", "mcts:iterations=20", "aggressive"].iter().map(|s| AgentSpec::parse(s).unwrap()).collect(),
        players: 3,
        deals: 2,
        seed: 4,
        rules: Arc::new(RulesConfig::default()),
        log_dir: Some(dir.clone()),
        trace: true,
        resume: false,
    };
    let jobs = schedule(&spec);
    let full = run_tournament(&spec, &jobs).unwrap();
    // Simulate an interruption: job 0 untouched, job 1 an old-style log (no record), job 2 cut
    // off mid-game, job 3 never started, job 4 a log from a different lineup.
    let paths = |j: usize| job_paths(&spec, &dir, &jobs[j]);
    std::fs::remove_file(paths(1).1).unwrap();
    let log2 = std::fs::read_to_string(paths(2).0).unwrap();
    std::fs::write(paths(2).0, &log2[..log2.len() / 2]).unwrap();
    std::fs::remove_file(paths(2).1).unwrap();
    std::fs::remove_file(paths(3).0).unwrap();
    std::fs::remove_file(paths(3).1).unwrap();
    std::fs::copy(paths(5).0, paths(4).0).unwrap();
    std::fs::remove_file(paths(4).1).unwrap();

    let resumed_spec = TournamentSpec { resume: true, ..spec };
    assert!(recover_job(&resumed_spec, &jobs[0]).is_some());
    assert!(recover_job(&resumed_spec, &jobs[1]).is_some());
    for job in &jobs[2..5] {
        assert!(recover_job(&resumed_spec, job).is_none(), "job {} must be replayed", job.id);
    }
    // The old-style recovery rebuilds everything but the timing.
    let old = recover_job(&resumed_spec, &jobs[1]).unwrap();
    let orig = &full.iter().find(|r| r.job.id == 1).unwrap().outcome;
    assert_eq!((&old.result, old.decisions, &old.final_territories, &old.final_armies),
        (&orig.result, orig.decisions, &orig.final_territories, &orig.final_armies));

    let resumed = run_tournament(&resumed_spec, &jobs).unwrap();
    let key = |rows: &[SeatResult]| {
        rows.iter()
            .map(|r| (r.job.id, r.seat, r.agent, r.placement, r.outcome.result.clone(), r.outcome.decisions,
                r.outcome.final_territories.clone(), r.outcome.final_armies.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(key(&full), key(&resumed));
    // Every game now has its record again.
    assert!(jobs.iter().all(|j| job_paths(&resumed_spec, &dir, j).1.exists()));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two agents in four seats: rotations 0/2 and 1/3 seat everyone identically, so only two
/// games per deal are played, with ids that count every rotation.
#[test]
fn schedule_skips_identical_rotations() {
    let spec = TournamentSpec {
        maps: vec![NamedMap { file: "maps/twin-seas.json".into(), map: twin_seas() }],
        agents: ["greedy", "aggressive"].iter().map(|s| AgentSpec::parse(s).unwrap()).collect(),
        players: 4,
        deals: 3,
        seed: 1,
        rules: Arc::new(RulesConfig::default()),
        log_dir: None,
        trace: false,
        resume: false,
    };
    let jobs = schedule(&spec);
    assert_eq!(jobs.len(), 3 * 2);
    assert_eq!(jobs.iter().map(|j| (j.id, j.rotation)).collect::<Vec<_>>(), vec![(0, 0), (1, 1), (4, 0), (5, 1), (8, 0), (9, 1)]);
    // Every agent still sits in every seat once per deal.
    for seat in 0..4 {
        assert_eq!(jobs[..2].iter().filter(|j| j.seats[seat] == 0).count(), 1);
    }
}

#[test]
fn features_replay_matches_log() {
    let map_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    for (seed, rules) in [(3, RulesConfig::default()), (5, RulesConfig { card_bonus: engine::cards::CardBonus::Fixed, ..Default::default() })] {
        let (mut a, labels) = agents(&["greedy", "aggressive", "mcts:iterations=30,eval=learned", "random"]);
        let ms = MatchSpec { map: twin_seas(), map_file: Some(map_path.into()), rules: Arc::new(rules), seed };
        let mut buf = Vec::new();
        play_match(&ms, &mut a, &labels, Some(&mut buf), true).unwrap();
        // rows_from_log checks the rebuilt board against every turn_end line.
        let g = arena::features::rows_from_log(std::str::from_utf8(&buf).unwrap(), "test", 1).unwrap();
        assert!(!g.rows.is_empty());
        let ncols = arena::features::rows_header().split(',').count();
        for r in &g.rows {
            assert_eq!(r.split(',').count(), ncols);
        }
        // At most one winner per snapshot (none after a turn limit), and the soft targets of
        // each snapshot sum to 1.
        let mut wins = std::collections::HashMap::new();
        let mut targets = std::collections::HashMap::new();
        for r in &g.rows {
            let c: Vec<&str> = r.split(',').collect();
            *wins.entry(c[1].to_string()).or_insert(0) += c[ncols - 2].parse::<u32>().unwrap();
            *targets.entry(c[1].to_string()).or_insert(0.0) += c[ncols - 1].parse::<f64>().unwrap();
        }
        assert!(wins.values().all(|&w| w <= 1), "{wins:?}");
        assert!(targets.values().all(|&t| (t - 1.0f64).abs() < 1e-3), "{targets:?}");
    }
}

/// Every Hahn configuration and both Wolf variants finish games legally, including the
/// placement setup phase.
#[test]
fn hahn_and_wolf_variants_play_legal_games() {
    let mut specs = Vec::new();
    for su in ["random", "border", "bsr"] {
        for at in ["random", "full", "high"] {
            for re in ["random", "border"] {
                specs.push(format!("hahn:supply={su},attack={at},reinforce={re}"));
            }
        }
    }
    specs.push("wolf".into());
    specs.push("wolf:plans=false".into());
    for (i, chunk) in specs.chunks(4).enumerate() {
        let mut lineup: Vec<&str> = chunk.iter().map(|s| s.as_str()).collect();
        while lineup.len() < 4 {
            lineup.push("greedy");
        }
        for setup in [engine::rules::SetupMode::DealAndRandomPlace, engine::rules::SetupMode::DealAndPlace] {
            let (mut a, labels) = agents(&lineup);
            let rules = RulesConfig { setup, ..Default::default() };
            let ms = MatchSpec { map: twin_seas(), map_file: None, rules: Arc::new(rules), seed: i as u64 };
            play_match(&ms, &mut a, &labels, None, false).unwrap();
        }
    }
}

fn twin_seas_naval() -> Arc<Map> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas-naval.json");
    Arc::new(Map::load(std::path::Path::new(path)).unwrap())
}

/// On a map with seas: every agent kind plays legally, and logs (format v2, with ship events)
/// replay to the engine's state. Random players build, sail, fight and land.
#[test]
fn naval_map_plays_and_replays() {
    let map = twin_seas_naval();
    let mut kinds = 0;
    for seed in 0..6 {
        let specs: [&str; 4] = match seed % 3 {
            0 => ["random", "random", "random", "greedy"],
            1 => ["random", "aggressive", "passive", "random"],
            _ => ["random", "mcts:iterations=20,selection=puct,rollout_policy=greedy", "random", "mcts:iterations=20"],
        };
        let log = log_game(map.clone(), &specs, seed);
        let text = std::str::from_utf8(&log).unwrap();
        let header: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!((header["version"].as_u64(), header["ruleset"].as_str()), (Some(2), Some("naval")));
        for k in ["\"ship_built\"", "\"ship_moved\"", "\"loaded\""] {
            kinds += text.contains(k) as u32;
        }
        replay_and_check(&log, &map);
    }
    // Every game builds and sails; loading may miss one game (seed 5, two random players and two
    // MCTS seats that only make the naval moves greedy would make, loads none).
    assert!(kinds >= 3 * 6 - 1, "every game builds, sails and loads ships: {kinds}");
}

/// MCTS with tree reuse plays legal games, deterministically apart from wall-clock times,
/// and actually reuses visits.
#[test]
fn mcts_tree_reuse_is_deterministic_and_reuses() {
    let specs = ["mcts:iterations=60,selection=puct,rollout_policy=greedy,reuse_tree=true", "greedy", "aggressive", "random"];
    let strip = |log: Vec<u8>| -> String {
        String::from_utf8(log)
            .unwrap()
            .lines()
            .map(|l| {
                let mut v: Value = serde_json::from_str(l).unwrap();
                if let Some(st) = v.pointer_mut("/decision/stats") {
                    st.as_object_mut().unwrap().remove("time_us");
                }
                v.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let a = strip(log_game(twin_seas(), &specs, 8));
    assert_eq!(a, strip(log_game(twin_seas(), &specs, 8)));
    assert!(a.contains("\"reused_visits\""), "some decision should reuse the previous tree");
}

/// Forage ruleset: logs with attrition events replay to the engine's state, and the feature
/// dump replays them too.
#[test]
fn forage_games_replay() {
    let map_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    use engine::rules::AttritionTiming::*;
    let mut attrition = 0;
    for seed in 0..6 {
        let timing = [StartOfTurn, EndOfTurn, EndOfRound][seed as usize % 3];
        let forage = engine::rules::ForageRules { enabled: true, winter_every: 4, attrition_timing: timing, ..Default::default() };
        let lineup = if seed < 3 { ["greedy", "aggressive", "hahn", "wolf"] } else { ["greedy", "mcts:iterations=20,selection=puct,rollout_policy=greedy", "aggressive", "greedy"] };
        let (mut a, labels) = agents(&lineup);
        let rules = RulesConfig { forage: forage.clone(), ..Default::default() };
        let ms = MatchSpec { map: twin_seas(), map_file: Some(map_path.into()), rules: Arc::new(rules), seed };
        let mut buf = Vec::new();
        play_match(&ms, &mut a, &labels, Some(&mut buf), true).unwrap();
        let text = std::str::from_utf8(&buf).unwrap();
        attrition += text.matches("\"attrition\"").count();
        replay_and_check(&buf, &twin_seas());
        arena::features::rows_from_log(text, "forage", 2).unwrap();
    }
    assert!(attrition > 0, "aggressive stacking should cause attrition");
}

/// Marshal ruleset: every agent kind plays legal games (with and without forage, on a land map
/// and the Europe map), logs replay to the engine's totals, the setup and turn_end lines carry
/// marshal snapshots, and greedy marches and levels its armies.
#[test]
fn marshal_games_replay() {
    let maps = [
        (twin_seas(), concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json")),
        (
            Arc::new(Map::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-napoleonic.json"))).unwrap()),
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-napoleonic.json"),
        ),
    ];
    let mut text_all = String::new();
    for seed in 0..6u64 {
        let (map, path) = &maps[seed as usize % 2];
        let rules = RulesConfig {
            forage: engine::rules::ForageRules { enabled: seed % 3 != 0, ..Default::default() },
            marshals: engine::rules::MarshalRules { enabled: true, ..Default::default() },
            ..Default::default()
        };
        let lineup = if seed < 4 {
            ["greedy", "wolf", "hahn", "aggressive"]
        } else {
            ["random", "passive", "greedy", "mcts:iterations=20,selection=puct,rollout_policy=greedy"]
        };
        let (mut a, labels) = agents(&lineup);
        let ms = MatchSpec { map: map.clone(), map_file: Some((*path).into()), rules: Arc::new(rules), seed };
        let mut buf = Vec::new();
        play_match(&ms, &mut a, &labels, Some(&mut buf), true).unwrap();
        replay_and_check(&buf, map);
        let text = String::from_utf8(buf).unwrap();
        arena::features::rows_from_log(&text, "marshals", 2).unwrap();
        let setup: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
        assert_eq!(setup["marshals"].as_array().unwrap().len(), 12);
        text_all.push_str(&text);
    }
    for k in ["\"kind\":\"march_army\"", "\"kind\":\"level_up\"", "\"kind\":\"army_battle\"", "\"marshals\":["] {
        assert!(text_all.contains(k), "{k} never appears");
    }
}

/// With marshals on, hahn, wolf and aggressive use their armies too (marshal_util), not only
/// greedy.
#[test]
fn every_main_agent_marches_its_armies() {
    let lineup = ["hahn", "wolf", "aggressive", "greedy"];
    let mut marched = [0u32; 4];
    for seed in 0..4u64 {
        let rules = RulesConfig {
            forage: engine::rules::ForageRules { enabled: seed % 2 == 0, ..Default::default() },
            marshals: engine::rules::MarshalRules { enabled: true, ..Default::default() },
            ..Default::default()
        };
        // Rotate seats so each agent plays every seat.
        let specs: Vec<&str> = (0..4).map(|i| lineup[(i + seed as usize) % 4]).collect();
        let (mut a, labels) = agents(&specs);
        let ms = MatchSpec { map: twin_seas(), map_file: None, rules: Arc::new(rules), seed };
        let mut buf = Vec::new();
        play_match(&ms, &mut a, &labels, Some(&mut buf), false).unwrap();
        for l in std::str::from_utf8(&buf).unwrap().lines() {
            let v: Value = serde_json::from_str(l).unwrap();
            if v["type"] == "action" && v["action"]["kind"] == "march_army" {
                let seat = v["player"].as_u64().unwrap() as usize;
                marched[(seat + seed as usize) % 4] += 1;
            }
        }
    }
    for (i, n) in marched.iter().enumerate() {
        assert!(*n > 0, "{} never marched", lineup[i]);
    }
}

/// Battle ruleset: the main agents (and random/MCTS) play legal games with army battles in
/// rounds, joining armies and retreats; no territory is ever emptied outside an occupation,
/// logs replay to the engine's totals, and battles, retreats and pursuit all happen.
#[test]
fn battle_games_keep_invariants_and_replay() {
    use engine::{GameState, RngDice};
    let mut seen = std::collections::HashSet::new();
    for seed in 0..8u64 {
        let rules = RulesConfig {
            forage: engine::rules::ForageRules { enabled: seed % 2 == 0, ..Default::default() },
            marshals: engine::rules::MarshalRules { enabled: true, ..Default::default() },
            battles: engine::rules::BattleRules { enabled: true, ..Default::default() },
            ..Default::default()
        };
        let lineup: Vec<&str> = if seed < 6 {
            let l = ["greedy", "wolf", "hahn", "aggressive"];
            (0..4).map(|i| l[(i + seed as usize) % 4]).collect()
        } else {
            vec!["random", "greedy", "mcts:iterations=20,selection=puct,rollout_policy=greedy", "passive"]
        };
        // Step the game directly to check the invariant after every action.
        let (mut a, _) = agents(&lineup);
        let mut s = GameState::new(twin_seas(), Arc::new(rules.clone()), 4, seed);
        let mut dice = RngDice::for_game(seed);
        for (i, ag) in a.iter_mut().enumerate() {
            ag.new_game(i as u8, &s, seed * 31 + i as u64);
        }
        let ctx = ai::ActContext::default();
        let mut ev = Vec::new();
        while !s.is_over() && s.turn < 400 {
            let legal = s.legal_actions();
            let act = a[s.current as usize].act(s.observe(s.current), &legal, &ctx).action;
            ev.clear();
            s.apply(act, &mut dice, &mut ev).unwrap();
            for e in &ev {
                seen.insert(serde_json::to_value(e).unwrap()["kind"].as_str().unwrap().to_string());
            }
            if !matches!(s.phase, engine::Phase::Occupy { .. }) {
                assert!(s.armies.iter().all(|&x| x >= 1), "seed {seed}: a territory emptied after {act:?}: {ev:?}");
            }
        }
        // And the logged version replays.
        let (mut a, labels) = agents(&lineup);
        let ms = MatchSpec { map: twin_seas(), map_file: None, rules: Arc::new(rules), seed };
        let mut buf = Vec::new();
        play_match(&ms, &mut a, &labels, Some(&mut buf), false).unwrap();
        replay_and_check(&buf, &twin_seas());
    }
    for k in ["army_battle", "retreat", "pursuit", "army_losses", "marshal_lost", "army_joined"] {
        assert!(seen.contains(k), "{k} never happened: {seen:?}");
    }
}

#[test]
fn gzipped_logs_read_like_plain_ones() {
    use std::io::Write;
    let map_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    let (mut a, labels) = agents(&["greedy", "aggressive"]);
    let ms = MatchSpec { map: twin_seas(), map_file: Some(map_path.into()), rules: Arc::new(RulesConfig::default()), seed: 7 };
    let mut buf = Vec::new();
    play_match(&ms, &mut a, &labels, Some(&mut buf), false).unwrap();
    let dir = std::env::temp_dir().join(format!("arena-gz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let plain = dir.join("g.jsonl");
    let gz = dir.join("g.jsonl.gz");
    std::fs::write(&plain, &buf).unwrap();
    // Two gzip members, as `cat a.gz b.gz` or pigz can produce.
    let mid = buf.len() / 2;
    let mut f = std::fs::File::create(&gz).unwrap();
    for part in [&buf[..mid], &buf[mid..]] {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(part).unwrap();
        f.write_all(&e.finish().unwrap()).unwrap();
    }
    drop(f);
    assert!(arena::is_log_file(&plain) && arena::is_log_file(&gz) && !arena::is_log_file(&dir.join("g.json")));
    assert_eq!(arena::read_log(&gz).unwrap(), arena::read_log(&plain).unwrap());
    let a = arena::features::game_rows(&plain, 1).unwrap();
    let b = arena::features::game_rows(&gz, 1).unwrap();
    assert_eq!(a.rows, b.rows);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Unit types: the main agents (and random/MCTS) play legal games; greedy raises cavalry or
/// artillery; logs replay through `arena features`, which checks the typed totals against
/// every turn_end's `units`.
#[test]
fn unit_games_replay_with_types() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json");
    let mut text_all = String::new();
    for seed in 0..6u64 {
        let rules = RulesConfig {
            forage: engine::rules::ForageRules { enabled: seed % 2 == 0, ..Default::default() },
            marshals: engine::rules::MarshalRules { enabled: true, ..Default::default() },
            battles: engine::rules::BattleRules { enabled: true, ..Default::default() },
            units: engine::rules::UnitRules { enabled: true, ..Default::default() },
            ..Default::default()
        };
        let lineup: Vec<&str> = if seed < 4 {
            let l = ["greedy", "wolf", "hahn", "aggressive"];
            (0..4).map(|i| l[(i + seed as usize) % 4]).collect()
        } else {
            vec!["random", "greedy", "mcts:iterations=20,selection=puct,rollout_policy=greedy", "passive"]
        };
        let (mut a, labels) = agents(&lineup);
        let ms = MatchSpec { map: twin_seas(), map_file: Some(path.into()), rules: Arc::new(rules), seed };
        let mut buf = Vec::new();
        play_match(&ms, &mut a, &labels, Some(&mut buf), false).unwrap();
        replay_and_check(&buf, &twin_seas());
        let text = String::from_utf8(buf).unwrap();
        arena::features::rows_from_log(&text, "units", 2).unwrap();
        text_all.push_str(&text);
    }
    for k in ["\"kind\":\"raise\"", "\"by_unit\":", "\"units\":[[", "\"artillery\":"] {
        assert!(text_all.contains(k), "{k} never appears");
    }
}

/// MCTS traces carry wall-clock `time_us`; zero it so the log can be hashed.
fn strip_times(log: &[u8]) -> Vec<u8> {
    let s = std::str::from_utf8(log).unwrap();
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("\"time_us\":") {
        let j = i + "\"time_us\":".len();
        out.push_str(&rest[..j]);
        out.push('0');
        rest = rest[j..].trim_start_matches(|c: char| c.is_ascii_digit());
    }
    out.push_str(rest);
    out.into_bytes()
}

/// With attitudes off (the default), every agent kind plays exactly as before attitudes were
/// added: these hashes were taken from logs written before the change (master cb591dd), and
/// retaken on 2026-11-28 for greedy's new defaults (greedy seats, and MCTS's greedy rollouts
/// and priors, changed; nothing else).
#[test]
fn attitudes_off_logs_match_golden() {
    let lineups: [(&[&str], u64, u64); 3] = [
        (&["wolf", "hahn", "greedy", "aggressive"], 3, WOLF_HAHN_GOLDEN),
        (&["mcts:iterations=60,selection=puct,rollout_policy=greedy,eval=learned", "greedy", "wolf", "hahn"], 7, MCTS_GOLDEN),
        (&["mcts:iterations=40", "greedy", "random", "passive"], 2, MCTS_SHARES_GOLDEN),
    ];
    for (specs, seed, golden) in lineups {
        let h = fnv1a(&strip_times(&log_game(twin_seas(), specs, seed)));
        assert_eq!(h, golden, "{specs:?} log changed: got {h:#018x}");
    }
}
const WOLF_HAHN_GOLDEN: u64 = 0xa65708dd509ac124;
const MCTS_GOLDEN: u64 = 0xe24535e735c0e848;
const MCTS_SHARES_GOLDEN: u64 = 0x9da40ca5d14813d5;

/// Greedy with the pre-2026-11-28 defaults given explicitly (`compact_weight=0,
/// attack_threshold=0.6`) plays exactly as default greedy did before: the hashes cover every
/// line after the header (the header's config now lists `compact_weight`) and were taken
/// from master 4c29a9e with plain `greedy` specs, whose labels are kept here.
#[test]
fn old_greedy_defaults_reproduce_old_logs() {
    let body = |specs: &[&str], labels: &[&str], seed: u64| {
        let (mut a, _) = agents(specs);
        let labels: Vec<String> = labels.iter().map(|x| x.to_string()).collect();
        let ms = MatchSpec { map: twin_seas(), map_file: Some("maps/x.json".into()), rules: Arc::new(RulesConfig::default()), seed };
        let mut log = Vec::new();
        play_match(&ms, &mut a, &labels, Some(&mut log), true).unwrap();
        let i = log.iter().position(|&b| b == b'\n').unwrap();
        fnv1a(&strip_times(&log[i + 1..]))
    };
    let old = "greedy:compact_weight=0,attack_threshold=0.6";
    let old8 = "greedy:compact_weight=0,attack_threshold=0.8";
    let g8 = "greedy:attack_threshold=0.8";
    let h = body(&[old, old, old, old8], &["greedy", "greedy", "greedy", g8], 5);
    assert_eq!(h, 0x2aec360f8f5cfaca, "got {h:#018x}");
    let h = body(&["wolf", "hahn", old, "aggressive"], &["wolf", "hahn", "greedy", "aggressive"], 3);
    assert_eq!(h, 0x59971ebda33aaf3b, "got {h:#018x}");
}

/// Attitude seats of every heuristic kind and MCTS play legal games; the log carries an
/// `attitudes` block on every `turn_end`, still replays exactly, and is deterministic.
#[test]
fn attitude_games_play_log_and_replay() {
    let specs = [
        "greedy:personality=vengeful",
        "wolf:personality=trusting",
        "hahn:personality=opportunist",
        "mcts:iterations=40,selection=puct,rollout_policy=greedy,eval=learned,personality=fearful",
    ];
    let log = log_game(twin_seas(), &specs, 6);
    assert_eq!(strip_times(&log), strip_times(&log_game(twin_seas(), &specs, 6)));
    replay_and_check(&log, &twin_seas());
    let lines: Vec<Value> = std::str::from_utf8(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines[0]["players"][1]["config"]["attitude"]["personality"]["name"], "trusting");
    let ends: Vec<&Value> = lines.iter().filter(|l| l["type"] == "turn_end").collect();
    assert!(ends.iter().all(|l| l["attitudes"]["beta"].as_array().unwrap().len() == 4));
    let incidents: usize = ends.iter().map(|l| l["attitudes"]["incidents"].as_array().unwrap().len()).sum();
    assert!(incidents > 0);
    // A human stand-in has no attitudes of its own, and AIs keep β toward it in its range.
    let log = log_game(twin_seas(), &["greedy:human=expert", "greedy:attitudes=true", "wolf:attitudes=true", "hahn"], 8);
    for l in std::str::from_utf8(&log).unwrap().lines().filter(|l| l.contains("\"turn_end\"")) {
        let v: Value = serde_json::from_str(l).unwrap();
        let beta = &v["attitudes"]["beta"];
        assert!(beta[0].as_array().unwrap().iter().all(|b| b.as_f64() == Some(0.0)));
        assert!(beta[3].as_array().unwrap().iter().all(|b| b.as_f64() == Some(0.0)));
        for i in 1..3 {
            let b = beta[i][0].as_f64().unwrap();
            assert!((-0.4..=-0.05).contains(&b), "beta toward the expert human {b}");
        }
    }
}

/// Europe 1805 scenario: agents rotate over the 7 major seats, the 13 minor seats (8 minor
/// powers and the sleeping rebel seats: Britain's unrest and the phase 5b uprisings) are added and
/// played by `minor`, results cover the majors only, logs mark the minors, and a resumed run
/// recovers the games.
#[test]
fn scenario_tournament_rotates_majors_and_adds_minors() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
    let dir = std::env::temp_dir().join(format!("arena-scenario-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut spec = TournamentSpec {
        maps: vec![NamedMap { file: path.into(), map }],
        agents: ["greedy", "mcts:iterations=10,eval=learned"].iter().map(|s| AgentSpec::parse(s).unwrap()).collect(),
        players: 7,
        deals: 1,
        seed: 4,
        rules: Arc::new(RulesConfig::parse_arg(r#"{"preset": "napoleonic-europe", "max_rounds": 4}"#).unwrap()),
        log_dir: Some(dir.clone()),
        trace: false,
        resume: false,
    };
    assert_eq!(minor_seats(&spec, 0), 13);
    let jobs = schedule(&spec);
    assert_eq!(jobs.len(), 7);
    let rows = run_tournament(&spec, &jobs).unwrap();
    assert_eq!(rows.len(), 7 * 7);
    for r in &rows {
        assert!(r.placement < 7);
        assert_eq!(r.outcome.result.placements.len(), 7);
    }
    let (log, _) = job_paths(&spec, &dir, &jobs[0]);
    let text = std::fs::read_to_string(&log).unwrap();
    let header: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    let players = header["players"].as_array().unwrap();
    assert_eq!(players.len(), 20, "7 majors, 8 minors, 5 rebel seats");
    assert!(players[7..].iter().all(|p| p["minor"] == true && p["agent"] == "minor"));
    assert!(players[..7].iter().all(|p| p.get("minor").is_none()));
    let setup: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    assert_eq!(setup["nations"][0]["name"], "France");
    assert_eq!(setup["marshal_names"][0], "Napoleon");
    assert_eq!(setup["nations"][15]["rebels"], true);
    assert_eq!(setup["game_length"], "middle");
    // Britain's unrest comes with the generic uprisings (on in the preset since the balance
    // round), not with `scenario_rules.unrest`.
    assert!(!spec.rules.scenario_rules.unrest && spec.rules.nations.uprisings);
    // Resume recovers every game.
    spec.resume = true;
    let key = |rows: &[SeatResult]| rows.iter().map(|r| (r.job.id, r.seat, r.agent, r.placement)).collect::<Vec<_>>();
    for j in &jobs {
        assert!(recover_job(&spec, j).is_some(), "job {} not recovered", j.id);
    }
    assert_eq!(key(&run_tournament(&spec, &jobs).unwrap()), key(&rows));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Round 5a economy options (`docs/europe.md`, "Economy"): every agent kind, MCTS with each
/// rollout policy included, plays legal moves under city-only recruiting (double cost away
/// from home), province income, no cards and fortress capitals, and the log names the cities.
#[test]
fn every_agent_plays_the_economy_options() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
    let dir = std::env::temp_dir().join(format!("arena-economy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rules = r#"{"preset": "napoleonic-europe", "max_rounds": 8, "region_bonuses": false, "card_bonus": "none",
        "scenario_rules": {"province_income": true, "city_recruiting": true, "minor_turtle": true, "minor_fortress": 3, "unrest": true}}"#;
    let spec = TournamentSpec {
        maps: vec![NamedMap { file: path.into(), map }],
        agents: ["greedy", "wolf", "hahn", "aggressive", "passive", "mcts:iterations=8,rollout_policy=greedy", "mcts:iterations=8"]
            .iter()
            .map(|s| AgentSpec::parse(s).unwrap())
            .collect(),
        players: 7,
        deals: 1,
        seed: 9,
        rules: Arc::new(RulesConfig::parse_arg(rules).unwrap()),
        log_dir: Some(dir.clone()),
        trace: false,
        resume: false,
    };
    let jobs: Vec<_> = schedule(&spec).into_iter().take(2).collect();
    let rows = run_tournament(&spec, &jobs).unwrap();
    assert_eq!(rows.len(), 2 * 7);
    let (log, _) = job_paths(&spec, &dir, &jobs[0]);
    let text = std::fs::read_to_string(&log).unwrap();
    let setup: Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    assert_eq!(setup["cities"].as_array().unwrap().len(), 16 + 22);
    assert!(setup["province_values"].as_array().is_some_and(|v| !v.is_empty()));
    assert!(!text.contains("\"card_drawn\""));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Phase 5b nation mechanics, all on, on top of the round 5a economy of the preset: every agent
/// kind (minors and rebel seats run by the minor agent) plays Europe 1805 without an illegal
/// action, and the logs replay (features) with the new events.
#[test]
fn every_agent_plays_with_the_nation_mechanics() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json");
    let map = Arc::new(Map::load(std::path::Path::new(path)).unwrap());
    let dir = std::env::temp_dir().join(format!("arena-nations-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rules = r#"{"preset": "napoleonic-europe", "max_rounds": 8, "nations": {"uprisings": true, "decay": true,
        "defeat_reform": true, "relations": "historical", "subsidies": true}}"#;
    let spec = TournamentSpec {
        maps: vec![NamedMap { file: path.into(), map }],
        agents: [
            "greedy:personality=neutral",
            "wolf",
            "hahn",
            "aggressive",
            "passive",
            "mcts:iterations=8,rollout_policy=greedy",
            "mcts:iterations=8,eval=learned",
        ]
            .iter()
            .map(|s| AgentSpec::parse(s).unwrap())
            .collect(),
        players: 7,
        deals: 1,
        seed: 9,
        rules: Arc::new(RulesConfig::parse_arg(rules).unwrap()),
        log_dir: Some(dir.clone()),
        trace: false,
        resume: false,
    };
    let jobs = schedule(&spec);
    let rows = run_tournament(&spec, &jobs[..2]).unwrap();
    assert_eq!(rows.len(), 2 * 7);
    let (log, _) = job_paths(&spec, &dir, &jobs[0]);
    let text = arena::read_log(&log).unwrap();
    let setup: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    assert!(setup["politics"]["resistance"].as_array().is_some_and(|r| !r.is_empty()));
    assert!(setup["politics"]["relations"].as_array().is_some_and(|r| !r.is_empty()));
    assert!(text.contains(r#""kind":"subsidy""#), "Britain pays subsidies");
    // The log replays to the same turn_end totals (features rebuild the board from events).
    let rows = arena::features::game_rows(&log, 1).unwrap();
    assert!(!rows.rows.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
