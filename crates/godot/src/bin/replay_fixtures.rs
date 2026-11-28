//! Writes fresh game logs from the current engine plus `reference.json`: owners and armies at
//! several positions of each log, re-simulated by the engine from the seed. The Godot check
//! (tools/godot_check.sh, godot/tests/replay_check.gd) compares `ReplayLog` against it.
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
        let owner: Vec<_> = pos.iter().map(|&p| json!(sim[p].0)).collect();
        let armies: Vec<_> = pos.iter().map(|&p| json!(sim[p].1)).collect();
        println!("{}: {} actions -> {}", f.name, n, path.display());
        logs.push(json!({"name": f.name, "file": path.to_string_lossy(), "map_file": f.map_file,
            "steps": n, "positions": pos, "owner": owner, "armies": armies}));
    }
    let r = json!({"logs": logs});
    std::fs::write(out.join("reference.json"), serde_json::to_string(&r).unwrap()).unwrap();
}
