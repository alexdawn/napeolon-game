//! A game in progress: `arena::play_match` on its own thread, with a `HumanAgent` in each human
//! seat. Log lines are teed to a JSONL file (full data) and kept in memory twice: as written,
//! and redacted for the UI (card draws hidden, decision traces dropped).

use crate::prompt::Prompt;
use ai::{ActContext, Agent, AgentSpec, Decision};
use arena::{play_match, MatchSpec};
use engine::{Action, GameState, Map, Observation, PlayerId, RulesConfig};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// One seat of a new game: a human (with a display name) or an AI agent spec
/// (`kind[:key=value,...]`, as in the arena).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SeatSpec {
    Human { name: Option<String> },
    Ai { spec: String },
}

#[derive(Clone, Debug, Deserialize)]
pub struct NewGame {
    /// Map file, relative to the repository root (e.g. `maps/gen-1-42.json`).
    pub map: String,
    pub seats: Vec<SeatSpec>,
    pub seed: Option<u64>,
    /// Rules config object; missing fields take their defaults.
    pub rules: Option<Value>,
    /// Difficulty and AI personalities (`attitudes.rs`).
    #[serde(flatten)]
    pub attitudes: crate::attitudes::AttitudeOptions,
    /// Retry from a replay position: the first `actions` actions of `log` are replayed (same
    /// seed, so the same dice) before anyone is asked to move. Built by [`fork_request`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<Fork>,
}

/// Where a forked game comes from (`NewGame::fork`, header field `forked_from`).
#[derive(Clone, Debug, Deserialize, serde::Serialize, PartialEq)]
pub struct Fork {
    /// The log file (absolute, or relative to the repository root).
    pub log: String,
    /// Actions replayed from it.
    pub actions: usize,
}

/// A new-game request that replays `log` up to `actions` actions and then hands `seat` to a
/// human called `name`: the log's map, rules, seed and seats (agent specs from the seat names,
/// personalities and difficulty from the configs). Other human seats of the log become
/// `greedy`. Works for logs the current engine can re-simulate; the game thread reports an
/// illegal action otherwise.
pub fn fork_request(root: &Path, log: &Path, actions: usize, seat: usize, name: &str) -> Result<NewGame, String> {
    let text = arena::read_log(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let header: Value = text.lines().next().and_then(|l| serde_json::from_str(l).ok()).ok_or("the log has no header")?;
    let seed = header["seed"].as_u64().ok_or("the log has no seed")?;
    let map = header["map_file"].as_str().ok_or("the log has no map_file")?.to_string();
    let players = header["players"].as_array().ok_or("the log has no players")?;
    if seat >= players.len() {
        return Err(format!("no seat {seat} in the log"));
    }
    let n_actions = text.lines().filter(|l| l.contains("\"type\":\"action\"")).count();
    if actions > n_actions {
        return Err(format!("the log has {n_actions} actions, not {actions}"));
    }
    let mut seats = Vec::new();
    let mut personalities = Vec::new();
    let mut difficulty: Option<String> = None;
    for (i, p) in players.iter().enumerate() {
        let att = &p["config"]["attitude"];
        if let Some(d) = att["difficulty"].as_str() {
            difficulty = Some(d.to_string());
        }
        personalities.push(att["personality"]["name"].as_str().map(str::to_string));
        if i == seat {
            seats.push(SeatSpec::Human { name: Some(name.to_string()) });
        } else if p["agent"] == "human" {
            seats.push(SeatSpec::Ai { spec: "greedy".into() });
        } else {
            let full = p["name"].as_str().unwrap_or("");
            let label = full.rsplit_once('#').map_or(full, |x| x.0);
            seats.push(SeatSpec::Ai { spec: if label.is_empty() { p["agent"].as_str().unwrap_or("greedy").to_string() } else { label.to_string() } });
        }
    }
    let log_str = match log.strip_prefix(root) {
        Ok(r) => r.to_string_lossy().into_owned(),
        Err(_) => log.to_string_lossy().into_owned(),
    };
    Ok(NewGame {
        map,
        seats,
        seed: Some(seed),
        rules: header.get("rules").cloned(),
        attitudes: crate::attitudes::AttitudeOptions { difficulty, personalities },
        fork: Some(Fork { log: log_str, actions }),
    })
}

/// The first `k` logged actions of a log file.
fn log_actions(path: &Path, k: usize) -> Result<Vec<Action>, String> {
    let text = arena::read_log(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    for l in text.lines() {
        if out.len() >= k {
            break;
        }
        let v: Value = serde_json::from_str(l).map_err(|e| format!("bad log line: {e}"))?;
        if v["type"] == "action" {
            out.push(serde_json::from_value(v["action"].clone()).map_err(|e| format!("bad action in the log: {e}"))?);
        }
    }
    if out.len() < k {
        return Err(format!("the log has only {} actions", out.len()));
    }
    Ok(out)
}

/// Plays the shared queue of logged actions (a fork's prefix) before its inner agent decides.
/// Events still reach the inner agent, so attitude trackers and the like resume as if they had
/// played the prefix themselves.
struct Prefix {
    inner: Box<dyn Agent>,
    queue: Arc<Mutex<std::collections::VecDeque<Action>>>,
}

impl Agent for Prefix {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn config(&self) -> Value {
        self.inner.config()
    }
    fn new_game(&mut self, seat: PlayerId, state: &GameState, seed: u64) {
        self.inner.new_game(seat, state, seed)
    }
    fn act(&mut self, obs: Observation, legal: &[Action], ctx: &ActContext) -> Decision {
        if let Some(a) = self.queue.lock().unwrap().pop_front() {
            return Decision::new(a);
        }
        self.inner.act(obs, legal, ctx)
    }
    fn notify(&mut self, events: &[engine::Event]) {
        self.inner.notify(events)
    }
    fn end_game(&mut self, result: &engine::GameResult) {
        self.inner.end_game(result)
    }
    fn attitude_role(&self) -> Option<&ai::attitudes::Role> {
        self.inner.attitude_role()
    }
}

/// A problem with a new-game request, pointing at the offending field where possible.
#[derive(Clone, Debug, PartialEq)]
pub struct SetupError {
    pub field: Option<String>,
    pub message: String,
}

impl SetupError {
    fn new(field: Option<String>, message: impl Into<String>) -> Self {
        SetupError { field, message: message.into() }
    }
}

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.field {
            Some(x) => write!(f, "{x}: {}", self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

/// Parse and build an AI spec, as the arena does. Returns the agent and its label.
pub fn build_ai(spec: &str) -> Result<(Box<dyn Agent>, String), String> {
    let s = AgentSpec::parse(spec)?;
    if s.kind.is_empty() {
        return Err("empty agent spec".into());
    }
    let agent = ai::build_agent(&s)?;
    Ok((agent, s.label))
}

/// Parse a rules object, rejecting keys the engine doesn't know (serde would ignore them).
pub fn parse_rules(v: Option<&Value>) -> Result<RulesConfig, String> {
    // Missing fields come from the standard rules (fixed cards).
    let Some(v) = v else { return Ok(RulesConfig::standard()) };
    if v.is_null() {
        return Ok(RulesConfig::standard());
    }
    let Some(obj) = v.as_object() else { return Err("rules must be a JSON object".into()) };
    // A named preset (`"preset": "napoleonic-europe"`), with any other fields on top;
    // otherwise missing fields come from the standard rules (fixed cards).
    let rules: RulesConfig = if obj.contains_key("preset") {
        RulesConfig::parse_arg(&v.to_string())?
    } else {
        RulesConfig::from_json_standard(v).map_err(|e| e.to_string())?
    };
    let mut known = serde_json::to_value(RulesConfig::default()).unwrap();
    known["naval"] = json!({});
    known["preset"] = json!(null);
    // Scenario options on top of a preset: the game length, unrest and the other options.
    known["scenario_rules"] = json!({});
    known["scenario"] = json!(null);
    // Sections serialised only when not default (the Napoleonic rules, nation mechanics).
    for k in ["marshals", "battles", "units", "forage", "nations"] {
        if known.get(k).is_none() {
            known[k] = json!({});
        }
    }
    // Other fields left out when default (`region_bonuses`, `treasury`, …): a log header
    // written with them set (the Europe preset) must load for Retry, Load and Surrender.
    if let Ok(Value::Object(m)) = serde_json::to_value(&rules) {
        for (k, v) in m {
            if known.get(&k).is_none() {
                known[k] = v;
            }
        }
    }
    for k in obj.keys() {
        if known.get(k).is_none() {
            return Err(format!("unknown rules field '{k}'"));
        }
    }
    if rules.territory_divisor == 0 {
        return Err("territory_divisor must be at least 1".into());
    }
    if rules.forced_trade_hand < 3 || rules.elimination_trade_hand < 3 {
        return Err("forced_trade_hand and elimination_trade_hand must be at least 3".into());
    }
    Ok(rules)
}

#[derive(Default)]
struct Shared {
    /// Log lines as written to disk.
    lines: Vec<Value>,
    /// The same lines as the UI sees them.
    ui_lines: Vec<Value>,
    prompt: Option<Prompt>,
    /// Increases with every new prompt.
    prompt_id: u64,
    finished: bool,
    error: Option<String>,
}

struct Hub {
    shared: Mutex<Shared>,
    cond: Condvar,
    /// Set by `Session::abandon` (or dropping the session): the game thread stops at its next
    /// log line or human prompt.
    abandoned: AtomicBool,
}

impl Hub {
    fn update(&self, f: impl FnOnce(&mut Shared)) {
        let mut g = self.shared.lock().unwrap();
        f(&mut g);
        self.cond.notify_all();
    }
}

/// An action submitted for the prompting seat, with a channel for the verdict.
struct Submit {
    action: Action,
    reply: Sender<Result<(), String>>,
}

/// Panic payload used to stop a game thread whose session went away (not an error).
struct Abandoned;

/// A human seat. `act` publishes a prompt and waits for an action from the UI. Each action is
/// checked against the rules here, so an illegal one never reaches `play_match` (which would end
/// the game); the UI gets the error and the same prompt again.
struct HumanAgent {
    name: String,
    hub: Arc<Hub>,
    rx: Receiver<Submit>,
}

impl Agent for HumanAgent {
    fn kind(&self) -> &'static str {
        "human"
    }
    fn is_human(&self) -> bool {
        true
    }
    fn config(&self) -> Value {
        json!({"name": self.name})
    }
    fn act(&mut self, obs: Observation, _legal: &[Action], _ctx: &ActContext) -> Decision {
        let prompt = Prompt::new(obs.state, obs.seat);
        self.hub.update(|s| {
            s.prompt = Some(prompt);
            s.prompt_id += 1;
        });
        loop {
            let Ok(sub) = self.rx.recv() else {
                // The session was dropped: unwind without running the panic hook.
                std::panic::resume_unwind(Box::new(Abandoned));
            };
            match obs.state.check(&sub.action) {
                Ok(()) => {
                    self.hub.update(|s| s.prompt = None);
                    let _ = sub.reply.send(Ok(()));
                    return Decision::new(sub.action);
                }
                Err(e) => {
                    let _ = sub.reply.send(Err(format!("{}: {}", describe(&sub.action), e.reason)));
                }
            }
        }
    }
}

fn describe(a: &Action) -> String {
    serde_json::to_value(a).ok().and_then(|v| v["kind"].as_str().map(str::to_string)).unwrap_or_else(|| "action".into())
}

/// The UI's copy of a log line: drawn cards are hidden (the hands are in the prompt instead) and
/// of an AI decision trace only the one-line `summary` of the chosen action is kept (candidates
/// and plans may reason about hidden cards).
pub fn redact(line: &Value) -> Value {
    let mut v = line.clone();
    if let Some(o) = v.as_object_mut() {
        if let Some(d) = o.remove("decision") {
            if let Some(sum) = d.get("summary").filter(|s| s.is_string()) {
                o.insert("decision".into(), json!({"summary": sum, "agent": d.get("agent").cloned().unwrap_or(Value::Null)}));
            }
        }
    }
    if let Some(evs) = v.get_mut("events").and_then(|e| e.as_array_mut()) {
        for e in evs {
            if e["kind"] == "card_drawn" {
                e["card"] = Value::Null;
            }
        }
    }
    v
}

/// `Write` adapter for `play_match`: splits the output into lines, writes each to the log file
/// (flushed per line, so an unfinished game is on disk too) and publishes it.
struct Tee {
    hub: Arc<Hub>,
    file: Option<io::BufWriter<std::fs::File>>,
    buf: Vec<u8>,
    /// Fields added to the header line (a fork's `forked_from`).
    header_extra: Option<Value>,
}

impl Write for Tee {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.hub.abandoned.load(Ordering::Relaxed) {
            return Err(io::Error::other("abandoned"));
        }
        self.buf.extend_from_slice(data);
        while let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
            let mut line: Vec<u8> = self.buf.drain(..=i).collect();
            let mut v: Value = serde_json::from_slice(&line).map_err(io::Error::other)?;
            if v["type"] == "header" {
                if let (Some(extra), Some(o)) = (self.header_extra.take(), v.as_object_mut()) {
                    o.insert("forked_from".into(), extra);
                    line = serde_json::to_vec(&v).map_err(io::Error::other)?;
                    line.push(b'\n');
                }
            }
            if let Some(f) = &mut self.file {
                f.write_all(&line)?;
                f.flush()?;
            }
            let ui = redact(&v);
            self.hub.update(|s| {
                s.lines.push(v);
                s.ui_lines.push(ui);
            });
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if let Some(f) = &mut self.file {
            f.flush()?;
        }
        Ok(())
    }
}

/// What the UI gets: new log lines since some index, and the current prompt.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub lines: Vec<Value>,
    /// Total number of lines so far (the next `since`).
    pub total: usize,
    pub prompt: Option<Prompt>,
    pub prompt_id: u64,
    pub finished: bool,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn to_json(&self) -> Value {
        json!({"lines": self.lines, "total": self.total, "prompt": self.prompt, "prompt_id": self.prompt_id,
            "finished": self.finished, "error": self.error})
    }
}

pub struct Session {
    pub id: String,
    hub: Arc<Hub>,
    /// Action channel per human seat (emptied by `abandon`, which unblocks waiting seats).
    humans: Mutex<HashMap<PlayerId, Sender<Submit>>>,
    /// Display name per seat (human name or AI label).
    pub names: Vec<String>,
    pub human_seats: Vec<PlayerId>,
    pub map_file: String,
    /// Log file, relative to the repository root when it lies inside it.
    pub log_file: Option<String>,
    /// Scenario games: per seat, the nation (`api::nation_info`: name, colour, difficulty
    /// label and blurb); empty otherwise.
    pub nations: Vec<serde_json::Value>,
    pub created: Instant,
}

impl Session {
    /// Validate a new-game request and start the game thread. `root` is the repository root
    /// (maps are resolved against it); the log goes to `log_path` if given.
    pub fn start(id: String, root: &Path, req: &NewGame, log_path: Option<PathBuf>) -> Result<Session, SetupError> {
        let map_file = req.map.trim().trim_start_matches("./").to_string();
        if map_file.contains("..") || map_file.starts_with('/') {
            return Err(SetupError::new(Some("map".into()), "map path must be inside the repository"));
        }
        let map = Map::load(&root.join(&map_file))
            .map_err(|e| SetupError::new(Some("map".into()), format!("can't load {map_file}: {e}")))?;
        let rules = parse_rules(req.rules.as_ref()).map_err(|e| SetupError::new(Some("rules".into()), e))?;
        // Scenarios: the seats are the major powers; minor powers are added, played by the
        // `minor` agent.
        let mut req_seats = req.seats.clone();
        if rules.setup == engine::rules::SetupMode::Scenario {
            let Some(sc) = map.scenario(rules.scenario.as_deref()) else {
                return Err(SetupError::new(Some("rules".into()), format!("{map_file} has no scenario {:?}", rules.scenario)));
            };
            if req_seats.len() == sc.majors() {
                req_seats.extend((sc.majors()..sc.seats()).map(|_| SeatSpec::Ai { spec: "minor".into() }));
            }
            if req_seats.len() != sc.seats() {
                return Err(SetupError::new(
                    Some("seats".into()),
                    format!("the scenario has {} major powers: choose {} players", sc.majors(), sc.majors()),
                ));
            }
        }
        let n = req_seats.len();
        // Scenarios bring their own seats (major and minor powers, rebels).
        let max = if rules.setup == engine::rules::SetupMode::Scenario { engine::game::MAX_PLAYERS } else { 16 };
        if !(2..=max).contains(&n) {
            return Err(SetupError::new(Some("seats".into()), "2 to 8 players are supported"));
        }
        if n > map.num_territories() {
            return Err(SetupError::new(Some("seats".into()), "the map has fewer territories than players"));
        }
        let seed = req.seed.unwrap_or_else(|| {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            engine::rng::mix(t.as_nanos() as u64, 0x9E37) % 1_000_000_000
        });
        req.attitudes.difficulty().map_err(|e| SetupError::new(Some("difficulty".into()), e))?;
        let hub = Arc::new(Hub { shared: Mutex::new(Shared::default()), cond: Condvar::new(), abandoned: AtomicBool::new(false) });
        let mut agents: Vec<Box<dyn Agent>> = Vec::new();
        let mut labels = Vec::new();
        let mut humans = HashMap::new();
        for (i, seat) in req_seats.iter().enumerate() {
            match seat {
                SeatSpec::Human { name } => {
                    let name = name.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
                    let name = name.unwrap_or_else(|| format!("Player {}", i + 1));
                    if name.contains('#') {
                        return Err(SetupError::new(Some(format!("seat {}", i + 1)), "names can't contain '#'"));
                    }
                    let (tx, rx) = channel();
                    humans.insert(i as PlayerId, tx);
                    let agent = req.attitudes.wrap_human(Box::new(HumanAgent { name: name.clone(), hub: hub.clone(), rx }));
                    agents.push(agent.map_err(|e| SetupError::new(Some("difficulty".into()), e))?);
                    labels.push(name);
                }
                SeatSpec::Ai { spec } => {
                    let seat_err = |e| SetupError::new(Some(format!("seat {}", i + 1)), e);
                    // The label stays the spec as given; a personality added for the difficulty
                    // shows in the header config.
                    let with_att = req.attitudes.ai_spec(spec, i, seed).map_err(seat_err)?;
                    let (agent, label) = build_ai(spec).map_err(seat_err)?;
                    let agent = if with_att == spec.as_str() { agent } else { build_ai(&with_att).map_err(seat_err)?.0 };
                    agents.push(agent);
                    labels.push(label);
                }
            }
        }
        // A fork replays its log's first actions before anyone decides.
        if let Some(f) = &req.fork {
            let lp = if Path::new(&f.log).is_absolute() { PathBuf::from(&f.log) } else { root.join(&f.log) };
            let prefix = log_actions(&lp, f.actions).map_err(|e| SetupError::new(Some("fork".into()), e))?;
            let queue = Arc::new(Mutex::new(prefix.into_iter().collect::<std::collections::VecDeque<Action>>()));
            agents = agents.into_iter().map(|inner| Box::new(Prefix { inner, queue: queue.clone() }) as Box<dyn Agent>).collect();
        }
        let file = match &log_path {
            Some(p) => {
                if let Some(d) = p.parent() {
                    std::fs::create_dir_all(d).map_err(|e| SetupError::new(None, format!("can't create {}: {e}", d.display())))?;
                }
                Some(io::BufWriter::new(
                    std::fs::File::create(p).map_err(|e| SetupError::new(None, format!("can't create {}: {e}", p.display())))?,
                ))
            }
            None => None,
        };
        let log_file = log_path.as_ref().map(|p| match p.strip_prefix(root) {
            Ok(r) => r.to_string_lossy().replace('\\', "/"),
            Err(_) => p.to_string_lossy().into_owned(),
        });
        let nations = match map.scenario(rules.scenario.as_deref()) {
            Some(sc) if rules.setup == engine::rules::SetupMode::Scenario => sc.def.nations.iter().map(crate::api::nation_info).collect(),
            _ => Vec::new(),
        };
        let spec = MatchSpec { map: Arc::new(map), map_file: Some(map_file.clone()), rules: Arc::new(rules), seed };
        let mut human_seats: Vec<PlayerId> = humans.keys().copied().collect();
        let humans = Mutex::new(humans);
        human_seats.sort_unstable();
        let names = labels.clone();
        let thread_hub = hub.clone();
        let header_extra = req.fork.as_ref().map(|f| json!({"log": f.log, "action_index": f.actions}));
        std::thread::Builder::new()
            .name(format!("game-{id}"))
            .spawn(move || {
                let mut tee = Tee { hub: thread_hub.clone(), file, buf: Vec::new(), header_extra };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    play_match(&spec, &mut agents, &labels, Some(&mut tee), true)
                }));
                let error = match result {
                    Ok(Ok(_)) => None,
                    Ok(Err(_)) if thread_hub.abandoned.load(Ordering::Relaxed) => Some("abandoned".to_string()),
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(p) if p.is::<Abandoned>() => Some("abandoned".to_string()),
                    Err(p) => Some(format!(
                        "game thread panicked: {}",
                        p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
                    )),
                };
                thread_hub.update(|s| {
                    s.finished = true;
                    s.prompt = None;
                    s.error = error;
                });
            })
            .map_err(|e| SetupError::new(None, format!("can't start game thread: {e}")))?;
        Ok(Session { id, hub, humans, names, human_seats, map_file, log_file, nations, created: Instant::now() })
    }

    /// Submit an action for the prompting seat. `seat` and `prompt_id`, if given, must match the
    /// current prompt (protects against stale clicks). Returns the rules' verdict.
    pub fn submit(&self, action: Action, seat: Option<PlayerId>, prompt_id: Option<u64>) -> Result<(), String> {
        let (cur_seat, cur_id) = {
            let s = self.hub.shared.lock().unwrap();
            if s.finished {
                return Err("the game is over".into());
            }
            match &s.prompt {
                Some(p) => (p.seat, s.prompt_id),
                None => return Err("no human is to move right now".into()),
            }
        };
        if seat.is_some_and(|x| x != cur_seat) {
            return Err(format!("it is seat {cur_seat}'s move, not seat {}'s", seat.unwrap()));
        }
        if prompt_id.is_some_and(|x| x != cur_id) {
            return Err("that prompt is out of date".into());
        }
        let tx = self.humans.lock().unwrap().get(&cur_seat).cloned().ok_or("not a human seat")?;
        let (rtx, rrx) = channel();
        tx.send(Submit { action, reply: rtx }).map_err(|_| "the game has stopped".to_string())?;
        rrx.recv().map_err(|_| "the game has stopped".to_string())?
    }

    /// Lines from `since`, the prompt and the status. With `wait`, blocks until a human is
    /// prompted or the game is over (or the timeout passes).
    pub fn snapshot(&self, since: usize, wait: Option<Duration>) -> Snapshot {
        let mut g = self.hub.shared.lock().unwrap();
        if let Some(d) = wait {
            let deadline = Instant::now() + d;
            while g.prompt.is_none() && !g.finished {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                g = self.hub.cond.wait_timeout(g, deadline - now).unwrap().0;
            }
        }
        let since = since.min(g.ui_lines.len());
        Snapshot {
            lines: g.ui_lines[since..].to_vec(),
            total: g.ui_lines.len(),
            prompt: g.prompt.clone(),
            prompt_id: g.prompt_id,
            finished: g.finished,
            error: g.error.clone(),
        }
    }

    /// The full (unredacted) log lines so far.
    pub fn full_lines(&self) -> Vec<Value> {
        self.hub.shared.lock().unwrap().lines.clone()
    }

    pub fn is_finished(&self) -> bool {
        self.hub.shared.lock().unwrap().finished
    }

    /// Stop the game: the game thread ends at its next log line or human prompt (an AI that is
    /// thinking finishes its move first). Idempotent; dropping the session does the same.
    pub fn abandon(&self) {
        self.hub.abandoned.store(true, Ordering::Relaxed);
        self.humans.lock().unwrap().clear();
    }

    pub fn is_abandoned(&self) -> bool {
        self.hub.abandoned.load(Ordering::Relaxed)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.abandon();
    }
}

/// Rebuild the engine state from a session's actions: used by tests to cross-check prompts.
pub fn replay_state(map: Arc<Map>, rules: Arc<RulesConfig>, lines: &[Value]) -> Option<GameState> {
    let header = lines.first()?;
    let seed = header["seed"].as_u64()?;
    let n = header["players"].as_array()?.len() as u8;
    let mut s = GameState::new(map, rules, n, seed);
    let mut dice = engine::RngDice::for_game(seed);
    for l in lines.iter().filter(|l| l["type"] == "action") {
        let a: Action = serde_json::from_value(l["action"].clone()).ok()?;
        s.apply(a, &mut dice, &mut ()).ok()?;
    }
    Some(s)
}
