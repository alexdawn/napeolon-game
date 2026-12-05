//! Scripted "humans" play full games through the session API and over HTTP: random choices
//! from the prompt's ranges plus deliberately illegal input, which must be rejected and
//! re-prompted without ever ending the game.

use engine::{Action, Map, Rng, RulesConfig};
use play::api::App;
use play::prompt::Prompt;
use play::session::{replay_state, NewGame, SeatSpec, Session};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn tmp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("play-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A random choice from the prompt, biased so games finish: mostly attack, place in chunks.
fn choose(p: &Prompt, rng: &mut Rng) -> Action {
    let all = p.all_actions();
    // Naval maps: ship actions often, so games build, sail, load and land.
    let naval: Vec<Action> = all
        .iter()
        .copied()
        .filter(|a| matches!(a, Action::Build { .. } | Action::Load { .. } | Action::MoveShip { .. } | Action::Unload { .. }))
        .collect();
    if !naval.is_empty() && rng.below(10) < 5 {
        return naval[rng.below(naval.len() as u32) as usize];
    }
    let attacks: Vec<Action> = all.iter().copied().filter(|a| matches!(a, Action::Blitz { .. } | Action::Attack { .. })).collect();
    if p.phase == "attack" && !attacks.is_empty() && rng.below(10) < 8 {
        return attacks[rng.below(attacks.len() as u32) as usize];
    }
    if p.phase == "fortify" && rng.below(2) == 0 {
        return Action::EndTurn;
    }
    if let Some(t) = &p.trade {
        if !t.sets.is_empty() && (t.forced || rng.below(2) == 0) {
            return Action::TradeCards { cards: t.sets[rng.below(t.sets.len() as u32) as usize].cards };
        }
    }
    all[rng.below(all.len() as u32) as usize]
}

/// Something the rules must reject in this prompt.
fn illegal(p: &Prompt, s: &engine::GameState, rng: &mut Rng) -> Action {
    let enemy = (0..s.owner.len() as u16).find(|&t| s.owner[t as usize] != p.seat).unwrap_or(0);
    match rng.below(5) {
        0 => Action::Place { territory: enemy, count: 1 },
        1 => Action::Place { territory: p.place.as_ref().map_or(0, |pl| pl.territories[0]), count: p.pool + 1 },
        2 => match p.attack.first() {
            Some(a) => Action::Attack { from: a.from, to: a.to[0], dice: a.max_dice + 1 },
            None => Action::Attack { from: enemy, to: enemy, dice: 1 },
        },
        3 => match &p.occupy {
            Some(o) => Action::Occupy { count: o.max + 1 },
            None => Action::Occupy { count: 1 },
        },
        _ => {
            if p.phase == "fortify" {
                Action::EndAttack
            } else {
                Action::EndTurn
            }
        }
    }
}

struct Outcome {
    lines: Vec<Value>,
    rejected: usize,
    prompts: usize,
}

/// Play a session to the end with scripted humans, checking every prompt against the engine.
fn drive(s: &Session, map: Arc<Map>, rules: Arc<RulesConfig>, seed: u64) -> Outcome {
    let mut rng = Rng::new(seed);
    let (mut since, mut rejected, mut prompts) = (0usize, 0usize, 0usize);
    let mut ui_lines: Vec<Value> = Vec::new();
    loop {
        let snap = s.snapshot(since, Some(Duration::from_secs(30)));
        ui_lines.extend(snap.lines.iter().cloned());
        since = snap.total;
        if snap.finished {
            assert_eq!(snap.error, None, "game ended with an error");
            break;
        }
        let p = snap.prompt.clone().expect("prompt when not finished");
        assert!(s.human_seats.contains(&p.seat));
        // The prompt must match the state rebuilt from the log.
        let state = replay_state(map.clone(), rules.clone(), &s.full_lines()).unwrap();
        assert_eq!(state.current, p.seat);
        assert_eq!(Prompt::new(&state, p.seat), p);
        prompts += 1;
        if rng.below(10) == 0 {
            let bad = illegal(&p, &state, &mut rng);
            if state.check(&bad).is_err() {
                assert!(s.submit(bad, Some(p.seat), Some(snap.prompt_id)).is_err(), "{bad:?} accepted");
                rejected += 1;
                let again = s.snapshot(since, None);
                assert_eq!(again.prompt.as_ref(), Some(&p), "same prompt after a rejected action");
                assert_eq!(again.prompt_id, snap.prompt_id);
                continue;
            }
        }
        // A stale prompt id or the wrong seat is refused too.
        assert!(s.submit(Action::EndTurn, Some(p.seat), Some(snap.prompt_id + 1)).is_err());
        let a = choose(&p, &mut rng);
        s.submit(a, Some(p.seat), Some(snap.prompt_id)).unwrap_or_else(|e| panic!("{a:?} rejected: {e}"));
    }
    // UI lines: card draws redacted, decision traces cut to their summary; same count as the
    // full log.
    let full = s.full_lines();
    assert_eq!(ui_lines.len(), full.len());
    for (l, f) in ui_lines.iter().zip(&full) {
        // Nothing else differs: in particular every naval event reaches the UI unchanged.
        let strip = |v: &Value| {
            let mut v = v.clone();
            v.as_object_mut().unwrap().remove("decision");
            for e in v.get_mut("events").and_then(|e| e.as_array_mut()).into_iter().flatten() {
                if e["kind"] == "card_drawn" {
                    e["card"] = Value::Null;
                }
            }
            v
        };
        assert_eq!(strip(l), strip(f));
        if let Some(d) = l.get("decision") {
            let keys: Vec<&String> = d.as_object().unwrap().keys().collect();
            assert_eq!(keys, ["agent", "summary"], "{d}");
        }
        for e in l["events"].as_array().into_iter().flatten() {
            if e["kind"] == "card_drawn" {
                assert!(e["card"].is_null());
            }
        }
    }
    Outcome { lines: full, rejected, prompts }
}

fn check_log(path: &std::path::Path, humans: &[usize]) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap();
    let lines: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines[0]["type"], "header");
    assert_eq!(lines[1]["type"], "setup");
    assert_eq!(lines.last().unwrap()["type"], "result");
    for &h in humans {
        assert_eq!(lines[0]["players"][h]["agent"], "human");
    }
    let mut seq = 0;
    for l in &lines {
        if l["type"] == "action" {
            assert_eq!(l["seq"], seq);
            seq += 1;
        }
    }
    lines
}

fn run_game(name: &str, seats: Vec<SeatSpec>, rules: Value, seed: u64) -> (Outcome, Vec<Value>) {
    run_game_on("maps/gen-1-42.json", name, seats, rules, seed)
}

fn run_game_on(map_file: &str, name: &str, seats: Vec<SeatSpec>, rules: Value, seed: u64) -> (Outcome, Vec<Value>) {
    let root = root();
    let dir = tmp_dir(name);
    let log = dir.join("game.jsonl");
    let req = NewGame { map: map_file.into(), seats: seats.clone(), seed: Some(seed), rules: Some(rules.clone()), attitudes: Default::default(), fork: None };
    let s = Session::start(name.into(), &root, &req, Some(log.clone())).unwrap();
    let map = Arc::new(Map::load(&root.join(map_file)).unwrap());
    let rules = RulesConfig::from_json_standard(&rules).unwrap();
    let out = drive(&s, map, Arc::new(rules), seed);
    assert!(s.is_finished());
    let humans: Vec<usize> = seats.iter().enumerate().filter(|(_, x)| matches!(x, SeatSpec::Human { .. })).map(|(i, _)| i).collect();
    let file_lines = check_log(&log, &humans);
    assert_eq!(file_lines, out.lines, "log file equals the session's full lines");
    let _ = std::fs::remove_dir_all(dir);
    (out, file_lines)
}

fn human(n: &str) -> SeatSpec {
    SeatSpec::Human { name: Some(n.into()) }
}
fn ai(spec: &str) -> SeatSpec {
    SeatSpec::Ai { spec: spec.into() }
}

#[test]
fn one_human_vs_ais() {
    for seed in [1, 2] {
        let (o, lines) = run_game(&format!("solo{seed}"), vec![human("Ann"), ai("greedy"), ai("random")], json!({"max_rounds": 40}), seed);
        assert!(o.prompts > 10 && o.rejected > 0, "prompts {} rejected {}", o.prompts, o.rejected);
        assert_eq!(lines[0]["players"][0]["name"], "Ann#0");
    }
}

#[test]
fn hot_seat_two_humans_and_ai() {
    let rules = json!({"max_rounds": 40, "setup": "deal_and_place", "card_bonus": "fixed"});
    let (o, lines) = run_game("hotseat", vec![human("Ann"), ai("aggressive"), human("Bob")], rules, 5);
    assert!(o.rejected > 0);
    // Both humans were prompted.
    let seats: std::collections::HashSet<u64> =
        lines.iter().filter(|l| l["type"] == "action").filter_map(|l| l["player"].as_u64()).collect();
    assert!(seats.contains(&0) && seats.contains(&2));
}

#[test]
fn hot_seat_humans_only() {
    let (o, _) = run_game("humans", vec![human("Ann"), human("Bob")], json!({"max_rounds": 30}), 9);
    assert!(o.prompts > 20);
}

/// Count the naval actions a seat took, and the naval events of the game.
fn naval_counts(lines: &[Value], seats: &[u64]) -> (std::collections::HashMap<String, usize>, std::collections::HashMap<String, usize>) {
    let (mut acts, mut evs) = (std::collections::HashMap::new(), std::collections::HashMap::new());
    for l in lines.iter().filter(|l| l["type"] == "action") {
        if seats.contains(&l["player"].as_u64().unwrap()) {
            *acts.entry(l["action"]["kind"].as_str().unwrap().to_string()).or_insert(0) += 1;
        }
        for e in l["events"].as_array().unwrap() {
            *evs.entry(e["kind"].as_str().unwrap().to_string()).or_insert(0) += 1;
        }
    }
    (acts, evs)
}

#[test]
fn naval_one_human_vs_ais() {
    let (o, lines) =
        run_game_on("maps/twin-seas-naval.json", "naval-solo", vec![human("Ann"), ai("greedy"), ai("random")], json!({"max_rounds": 30}), 5);
    assert!(o.prompts > 50 && o.rejected > 0, "prompts {} rejected {}", o.prompts, o.rejected);
    assert_eq!(lines[0]["ruleset"], "naval");
    let (acts, evs) = naval_counts(&lines, &[0]);
    for k in ["build", "load", "move_ship", "unload"] {
        assert!(acts.get(k).copied().unwrap_or(0) > 0, "human never did {k}: {acts:?}");
    }
    assert!(evs.contains_key("ship_built") && (evs.contains_key("landed") || evs.contains_key("unloaded")), "{evs:?}");
}

#[test]
fn naval_hot_seat_archipelago() {
    let rules = json!({"max_rounds": 25, "setup": "deal_regions"});
    let (o, lines) =
        run_game_on("maps/archipelago-8x5-1.json", "naval-hotseat", vec![human("Ann"), human("Bob"), ai("greedy"), ai("wolf")], rules, 7);
    assert!(o.prompts > 50);
    let (acts, evs) = naval_counts(&lines, &[0, 1]);
    for k in ["build", "load", "move_ship", "unload"] {
        assert!(acts.get(k).copied().unwrap_or(0) > 0, "humans never did {k}: {acts:?}");
    }
    assert!(evs.contains_key("landed"), "{evs:?}");
}

#[test]
fn setup_errors() {
    let root = root();
    let start = |map: &str, seats: Vec<SeatSpec>, rules: Option<Value>| {
        Session::start("x".into(), &root, &NewGame { map: map.into(), seats, seed: Some(1), rules, attitudes: Default::default(), fork: None }, None).map(|_| ())
    };
    // Naval maps are playable; so are the Napoleonic rules (the prompt carries their fields,
    // for the Godot client) and the Europe scenario with all its seats.
    start("maps/twin-seas-naval.json", vec![human("a"), ai("greedy")], None).unwrap();
    start("maps/twin-seas-naval.json", vec![human("a"), ai("greedy")], Some(json!({"naval": {"fleet_cost": 4}}))).unwrap();
    for key in ["marshals", "forage", "battles", "units"] {
        start("maps/gen-1-42.json", vec![human("a"), ai("greedy")], Some(json!({key: {"enabled": true}}))).unwrap();
    }
    start("maps/europe-naval.json", vec![human("a"), ai("greedy"), ai("greedy"), ai("greedy"), ai("greedy"), ai("greedy"), ai("greedy")],
        Some(json!({"preset": "napoleonic-europe"}))).unwrap();
    let e = start("maps/gen-1-42.json", vec![human("a"), ai("greedy")], Some(json!({"marshal": {}}))).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("rules"), "{e}");
    let e = start("maps/gen-1-42.json", vec![human("a"), ai("greedy:bogus=1")], None).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("seat 2"));
    let e = start("maps/gen-1-42.json", vec![human("a"), ai("nope")], None).unwrap_err();
    assert!(e.message.contains("unknown agent kind"), "{e}");
    let e = start("maps/gen-1-42.json", vec![human("a")], None).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("seats"));
    let e = start("maps/gen-1-42.json", vec![human("a"), ai("greedy")], Some(json!({"card_bonuss": "fixed"}))).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("rules"));
    let e = start("../etc/passwd", vec![human("a"), ai("greedy")], None).unwrap_err();
    assert_eq!(e.field.as_deref(), Some("map"));
    start("maps/gen-1-42.json", vec![human("a"), ai("mcts:time_ms=50,selection=puct,rollout_policy=greedy,eval=learned")], None).unwrap();
    start("maps/gen-1-42.json", vec![human("a"), ai("hahn:supply=border,attack=high,reinforce=border")], None).unwrap();
}

// ------------------------------------------------------------------ over HTTP

fn http(port: u16, method: &str, path: &str, body: Option<&Value>) -> (u16, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).unwrap();
    let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&buf[..split]).to_string();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, buf[split + 4..].to_vec())
}

fn api(port: u16, method: &str, path: &str, body: Option<&Value>) -> Value {
    let (st, b) = http(port, method, path, body);
    let v: Value = serde_json::from_slice(&b).unwrap();
    assert!(st == 200 || st == 422, "{path}: {st} {v}");
    v
}

#[test]
fn hot_seat_over_http() {
    let runs = tmp_dir("http");
    let app = Arc::new(App::new(root(), runs.clone()));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || play::http::serve(app, listener));

    let opts = api(port, "GET", "/api/options", None);
    let maps = opts["maps"].as_array().unwrap();
    assert!(maps.iter().any(|m| m["file"] == "maps/gen-1-42.json" && m["naval"] == false));
    assert!(maps.iter().any(|m| m["naval"] == true));
    assert!(!maps.iter().any(|m| m["file"].as_str().unwrap().ends_with(".shapes.json")));
    assert_eq!(opts["agent_kinds"].as_array().unwrap().len(), ai::AGENT_KINDS.len());

    let v = api(port, "POST", "/api/validate", Some(&json!({"spec": "greedy:attack_threshold=x"})));
    assert_eq!(v["ok"], false);
    let v = api(port, "POST", "/api/validate", Some(&json!({"spec": "wolf"})));
    assert_eq!(v["ok"], true);

    let bad = api(port, "POST", "/api/new", Some(&json!({"map": "maps/gen-1-42.json", "seats": [{"type": "human"}, {"type": "ai", "spec": "greedy:nope=1"}]})));
    assert_eq!(bad["field"], "seat 2");

    let mut v = api(port, "POST", "/api/new", Some(&json!({"map": "maps/gen-1-42.json", "seed": 3,
        "seats": [{"type": "human", "name": "Ann"}, {"type": "human", "name": "Bob"}, {"type": "ai", "spec": "aggressive"}],
        "rules": {"max_rounds": 30}})));
    let sid = v["session"].as_str().unwrap().to_string();
    let log_file = v["log_file"].as_str().unwrap().to_string();
    assert_eq!(v["seats"][1]["human"], true);
    let mut since = v["total"].as_u64().unwrap();
    let mut rng = Rng::new(3);
    let mut moves = 0;
    while v["finished"] != true {
        let p = &v["prompt"];
        assert!(p.is_object(), "{v}");
        // Hand only for the prompted seat; redacted draws in the lines.
        let prompt_seat = p["seat"].as_u64().unwrap();
        assert!(prompt_seat == 0 || prompt_seat == 1);
        // Pick a legal action by rebuilding the prompt type from JSON-only info: use the
        // ranges directly.
        let action = if let Some(o) = p.get("occupy") {
            json!({"kind": "occupy", "count": o["max"]})
        } else if p["trade"]["forced"] == true {
            json!({"kind": "trade_cards", "cards": p["trade"]["sets"][0]["cards"]})
        } else if let Some(pl) = p.get("place") {
            let ts = pl["territories"].as_array().unwrap();
            json!({"kind": "place", "territory": ts[rng.below(ts.len() as u32) as usize], "count": pl["max"]})
        } else if p["phase"] == "attack" {
            match p.get("attack").and_then(|a| a.as_array()).filter(|a| !a.is_empty() && rng.below(4) > 0) {
                Some(a) => {
                    let f = &a[rng.below(a.len() as u32) as usize];
                    json!({"kind": "blitz", "from": f["from"], "to": f["to"][0]})
                }
                None => json!({"kind": "end_attack"}),
            }
        } else {
            json!({"kind": "end_turn"})
        };
        // First an out-of-turn submission for the other seat: refused.
        let other = 1 - prompt_seat;
        let r = api(port, "POST", "/api/action", Some(&json!({"session": sid, "action": action, "seat": other, "since": since})));
        assert_eq!(r["accepted"], false);
        v = api(port, "POST", "/api/action", Some(&json!({"session": sid, "action": action, "seat": prompt_seat,
            "prompt_id": v["prompt_id"], "since": since})));
        assert_eq!(v["accepted"], true, "{action} rejected: {}", v["rejected"]);
        since = v["total"].as_u64().unwrap();
        moves += 1;
        assert!(moves < 20000);
    }
    assert_eq!(v["error"], Value::Null);
    let st = api(port, "GET", &format!("/api/state?session={sid}&since=0"), None);
    assert_eq!(st["total"].as_u64().unwrap(), since);
    assert_eq!(st["lines"].as_array().unwrap().last().unwrap()["type"], "result");
    // The log is under the runs dir.
    let name = std::path::Path::new(&log_file).file_name().unwrap();
    check_log(&runs.join(name), &[0, 1]);

    // Static files, and no escaping the root.
    let (st, body) = http(port, "GET", "/viewer/index.html", None);
    assert_eq!(st, 200);
    assert!(String::from_utf8_lossy(&body).contains("<html"));
    assert_eq!(http(port, "GET", "/../Cargo.toml", None).0, 403);
    assert_eq!(http(port, "GET", "/%2e%2e/Cargo.toml", None).0, 403);
    assert_eq!(http(port, "GET", "/.git/config", None).0, 403);
    assert_eq!(http(port, "GET", "/api/state?session=nope", None).0, 404);
    let _ = std::fs::remove_dir_all(runs);
}

#[test]
fn scenario_rules_on_top_of_a_preset() {
    use engine::rules::GameLength;
    let r = play::session::parse_rules(Some(&json!({"preset": "napoleonic-europe-short"}))).unwrap();
    assert_eq!(r.scenario_rules.length, Some(GameLength::Short));
    let r = play::session::parse_rules(Some(&json!({"preset": "napoleonic-europe", "scenario_rules": {"length": "total", "unrest": true}}))).unwrap();
    assert_eq!(r.scenario_rules.length, Some(GameLength::Total));
    assert!(r.scenario_rules.unrest);
    assert!(play::session::parse_rules(Some(&json!({"preset": "napoleonic-europe", "scenario_rules": {"lenght": "total"}}))).is_err());
    // A log header's rules (Retry, Load, Surrender): fields serialised only when not default,
    // like `region_bonuses: false` in the Europe preset, are known fields.
    let full = serde_json::to_value(engine::RulesConfig::preset("napoleonic-europe").unwrap()).unwrap();
    assert!(full.get("region_bonuses").is_some());
    let back = play::session::parse_rules(Some(&full)).unwrap();
    assert!(!back.region_bonuses);
    assert!(play::session::parse_rules(Some(&json!({"region_bonuses": false, "bogus": 1}))).is_err());
}

/// Difficulty labels (preset round 4): the start screen's scenario info lists each major with
/// its difficulty and blurb, and a scenario session's seats carry their nation's.
#[test]
fn scenario_nations_carry_difficulty_labels() {
    let app = App::new(root(), tmp_dir("difficulty"));
    let maps = app.list_maps();
    let eu = maps.iter().find(|m| m["file"] == "maps/europe-naval.json").unwrap();
    let nations = eu["scenarios"][0]["nations"].as_array().unwrap();
    assert_eq!(nations.len(), 7);
    let labels = ["easy", "normal", "hard", "very_hard"];
    for n in nations {
        assert!(labels.contains(&n["difficulty"].as_str().unwrap()), "{n}");
        assert!(!n["blurb"].as_str().unwrap().is_empty());
    }
    let britain = nations.iter().find(|n| n["nation"] == "Britain").unwrap();
    assert_eq!(britain["difficulty_label"], "Very hard");
    let req: NewGame = serde_json::from_value(json!({"map": "maps/europe-naval.json", "seed": 1,
        "seats": (0..7).map(|i| if i == 1 { json!({"type": "human"}) } else { json!({"type": "ai", "spec": "greedy"}) }).collect::<Vec<_>>(),
        "rules": {"preset": "napoleonic-europe"}})).unwrap();
    let s = Session::start("d".into(), &root(), &req, None).unwrap();
    assert_eq!(s.nations[1]["nation"], "Britain");
    assert_eq!(s.nations[1]["difficulty"], "very_hard");
    assert_eq!(s.nations[7]["minor"], true);
    assert!(s.nations[7].get("difficulty").is_none());
    s.abandon();
}

/// Abandoning stops the game thread: at a human prompt at once, and in an AI-only stretch at
/// the next log line. The session then reports "abandoned" and takes no actions.
#[test]
fn abandon_stops_the_game() {
    let root = root();
    // Waiting on a human prompt.
    let req = NewGame { map: "maps/gen-1-42.json".into(), seats: vec![human("Ann"), ai("greedy")], seed: Some(5), rules: None, attitudes: Default::default(), fork: None };
    let s = Session::start("ab1".into(), &root, &req, None).unwrap();
    let snap = s.snapshot(0, Some(Duration::from_secs(20)));
    assert!(snap.prompt.is_some());
    s.abandon();
    let t0 = std::time::Instant::now();
    while !s.is_finished() && t0.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let snap = s.snapshot(0, None);
    assert!(snap.finished && snap.error.as_deref() == Some("abandoned"), "{:?}", snap.error);
    assert!(s.submit(Action::EndTurn, None, None).is_err());
    // AIs only: the thread stops at its next line instead of playing on.
    let req = NewGame { map: "maps/gen-1-42.json".into(), seats: vec![ai("greedy"), ai("greedy"), ai("greedy")], seed: Some(6), rules: Some(json!({"max_rounds": 400})), attitudes: Default::default(), fork: None };
    let s = Session::start("ab2".into(), &root, &req, None).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    s.abandon();
    let t0 = std::time::Instant::now();
    while !s.is_finished() && t0.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let snap = s.snapshot(0, None);
    assert!(snap.finished, "the AI game stopped");
    let n = snap.total;
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(s.snapshot(0, None).total, n, "no lines after abandoning");
}

/// Retry from a replay position: a fork replays the log's first k actions with the same dice
/// (identical events), records `forked_from`, then asks the new human seat to move.
#[test]
fn fork_replays_the_prefix() {
    let root = root();
    let dir = tmp_dir("fork");
    let orig = dir.join("orig.jsonl");
    let req = NewGame { map: "maps/twin-seas.json".into(), seats: vec![ai("greedy"), ai("wolf"), ai("random")], seed: Some(17),
        rules: Some(json!({"max_rounds": 30})), attitudes: Default::default(), fork: None };
    let s = Session::start("orig".into(), &root, &req, Some(orig.clone())).unwrap();
    let t0 = std::time::Instant::now();
    while !s.is_finished() && t0.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let lines: Vec<Value> = std::fs::read_to_string(&orig).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let actions: Vec<&Value> = lines.iter().filter(|l| l["type"] == "action").collect();
    // Fork just before seat 1 (wolf) moves, some way in.
    let k = (40..actions.len()).find(|&i| actions[i]["player"] == 1).unwrap();
    let freq = play::session::fork_request(&root, &orig, k, 1, "Ann").unwrap();
    assert_eq!(freq.seed, Some(17));
    assert!(matches!(&freq.seats[1], SeatSpec::Human { .. }) && freq.seats[0] == ai("greedy") && freq.seats[2] == ai("random"));
    let flog = dir.join("fork.jsonl");
    let f = Session::start("fork".into(), &root, &freq, Some(flog.clone())).unwrap();
    let snap = f.snapshot(0, Some(Duration::from_secs(20)));
    let p = snap.prompt.expect("the human is prompted after the prefix");
    assert_eq!(p.seat, 1);
    let flines: Vec<Value> = std::fs::read_to_string(&flog).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(flines[0]["forked_from"]["action_index"], json!(k));
    let factions: Vec<&Value> = flines.iter().filter(|l| l["type"] == "action").collect();
    assert_eq!(factions.len(), k);
    for i in 0..k {
        assert_eq!(factions[i]["action"], actions[i]["action"], "action {i}");
        assert_eq!(factions[i]["events"], actions[i]["events"], "events of action {i}");
    }
    // Out-of-range requests are errors.
    assert!(play::session::fork_request(&root, &orig, actions.len() + 1, 0, "x").is_err());
    assert!(play::session::fork_request(&root, &orig, 3, 9, "x").is_err());
    f.abandon();
    let _ = std::fs::remove_dir_all(dir);
}
