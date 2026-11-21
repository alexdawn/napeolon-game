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
                        "cards_traded" | "card_drawn" | "eliminated" | "turn_started" | "game_over" => {}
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

#[test]
fn every_agent_plays_legally_on_many_maps() {
    let mut maps = vec![twin_seas()];
    for seed in 0..4 {
        maps.push(Arc::new(generate(&MapGenConfig { territories: 30 + seed as usize * 10, ..Default::default() }, seed).unwrap()));
    }
    for (i, map) in maps.iter().enumerate() {
        for seed in 0..5 {
            let mut specs: Vec<&str> = AGENT_KINDS.to_vec();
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
