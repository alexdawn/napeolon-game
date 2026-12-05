//! Writes fresh game logs from the current engine plus `reference.json`: owners, armies, unit
//! types (cavalry, artillery; empty without them) and marshal territories by id (-1: lost) at
//! several positions of each log, re-simulated by the engine from the seed. The Godot check
//! (tools/godot_check.sh, godot/tests/replay_check.gd) compares `ReplayLog` against it.
//! Also `march-through.jsonl` and `march_through.json` (file, action_index, seat, offer_index,
//! partner): a Europe game with military access, for the play check's diplomacy tests; and
//! `forks.json` (landing, access_end, counter: file, action_index, seat): positions in greedy
//! Europe preset games where a landing, an access-end choice or a countered offer waits.
//!   replay_fixtures OUT_DIR [REPO_ROOT]
use serde_json::json;
use std::path::PathBuf;
use strategy_godot::{fixtures::FIXTURES, replay};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = PathBuf::from(args.get(1).expect("usage: replay_fixtures OUT_DIR [REPO_ROOT]"));
    let root = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("."));
    std::fs::create_dir_all(&out).unwrap();
    let mut logs = Vec::new();
    for f in FIXTURES {
        let text = f.play(&root).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        let path = f.write(&text, &out).unwrap();
        let sim = replay::resimulate(&text, &root.join(f.map_file)).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        let n = sim.len() - 1;
        let mut pos: Vec<usize> = vec![0, 1, 2, 31, 32, 33, n / 3, n / 2, 2 * n / 3, n - 1, n];
        pos.retain(|&p| p <= n);
        pos.sort();
        pos.dedup();
        let pick = |f: &dyn Fn(&replay::Snapshot) -> serde_json::Value| -> Vec<_> { pos.iter().map(|&p| f(&sim[p])).collect() };
        let owner = pick(&|s| json!(s.owner));
        let armies = pick(&|s| json!(s.armies));
        let cavalry = pick(&|s| json!(s.cavalry));
        let artillery = pick(&|s| json!(s.artillery));
        let marshals = pick(&|s| json!(s.marshals));
        println!("{}: {} actions -> {}", f.name, n, path.display());
        logs.push(json!({"name": f.name, "file": path.to_string_lossy(), "map_file": f.map_file,
            "steps": n, "positions": pos, "owner": owner, "armies": armies,
            "cavalry": cavalry, "artillery": artillery, "marshals": marshals}));
    }
    // The diplomacy check's march-through position (play_check forks it for a human).
    let mt = strategy_godot::fixtures::march_through_game(&root).expect("a march-through position");
    let mt_path = out.join("march-through.jsonl");
    std::fs::write(&mt_path, &mt.log).unwrap();
    let mj = json!({"file": mt_path.to_string_lossy(), "action_index": mt.march_index, "seat": mt.seat,
        "offer_index": mt.offer_index, "partner": mt.partner});
    std::fs::write(out.join("march_through.json"), serde_json::to_string(&mj).unwrap()).unwrap();
    println!("march-through: seat {} at action {} -> {}", mt.seat, mt.march_index, mt_path.display());
    // Rules round 3 and phase 4 positions for the play check (forked for a human there).
    let mut forks = serde_json::Map::new();
    for (name, pos) in [
        ("landing", strategy_godot::fixtures::landing_position(&root)),
        ("access_end", strategy_godot::fixtures::access_end_position(&root)),
        ("counter", strategy_godot::fixtures::countered_position(&root)),
    ] {
        let pos = pos.unwrap_or_else(|| panic!("no {name} position"));
        let path = out.join(format!("fork-{name}.jsonl"));
        std::fs::write(&path, &pos.log).unwrap();
        println!("{name}: seat {} at action {} -> {}", pos.seat, pos.index, path.display());
        forks.insert(name.into(), json!({"file": path.to_string_lossy(), "action_index": pos.index, "seat": pos.seat}));
    }
    std::fs::write(out.join("forks.json"), serde_json::to_string(&forks).unwrap()).unwrap();
    let r = json!({"logs": logs});
    std::fs::write(out.join("reference.json"), serde_json::to_string(&r).unwrap()).unwrap();
}
