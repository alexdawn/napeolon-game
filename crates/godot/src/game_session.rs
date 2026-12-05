//! `GameSession`: live play (M4) over `play::session::Session`, the same session the web play
//! server runs. The game thread (`arena::play_match` with a `HumanAgent` per human seat) never
//! touches a Godot object; GDScript polls.
//!
//! The UI only ever sees the session interface (`docs/godot-plan.md`, "Keeping network
//! multiplayer possible"): the prompt for the seat to move, actions in, and the session's
//! **redacted** log lines out (drawn cards hidden, decision traces cut to the summary), with the
//! header's seed removed. Those lines are fed through the same event replay as the viewer
//! (`Replay::begin` / `push_line`), so the play screen draws the board, the text, the trail and
//! the pacing exactly as the replay viewer does, and the full log on disk (under `runs/human/`)
//! opens in the viewer afterwards.

use crate::replay::Replay;
use crate::replay_log::{board_view, changed_at, gs, header_dict, json_to_variant, line_dict, marks_to_array, put, turn_at};
use engine::{Action, Map};
use godot::prelude::*;
use play::session::{NewGame, Session};
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Godot value to JSON (the inverse of `json_to_variant`): whole floats become integers, so
/// counts typed as floats in GDScript still deserialise as integers.
pub fn variant_to_json(v: &Variant) -> Value {
    match v.get_type() {
        VariantType::NIL => Value::Null,
        VariantType::BOOL => Value::Bool(v.to::<bool>()),
        VariantType::INT => json!(v.to::<i64>()),
        VariantType::FLOAT => {
            let f = v.to::<f64>();
            if f.fract() == 0.0 && f.abs() < 9.0e15 {
                json!(f as i64)
            } else {
                json!(f)
            }
        }
        VariantType::STRING | VariantType::STRING_NAME => Value::String(v.to_string()),
        VariantType::DICTIONARY => {
            let d = v.to::<VarDictionary>();
            let mut m = serde_json::Map::new();
            for (k, x) in d.iter_shared() {
                m.insert(k.to_string(), variant_to_json(&x));
            }
            Value::Object(m)
        }
        VariantType::ARRAY => Value::Array(v.to::<VarArray>().iter_shared().map(|x| variant_to_json(&x)).collect()),
        VariantType::PACKED_INT32_ARRAY => json!(v.to::<PackedInt32Array>().to_vec()),
        VariantType::PACKED_INT64_ARRAY => json!(v.to::<PackedInt64Array>().to_vec()),
        VariantType::PACKED_STRING_ARRAY => {
            Value::Array(v.to::<PackedStringArray>().to_vec().iter().map(|s| Value::String(s.to_string())).collect())
        }
        _ => Value::String(v.to_string()),
    }
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into())
}

/// Lines from the session, with the header's seed removed (the client never gets it).
pub fn client_line(mut v: Value) -> Value {
    if v.get("type").and_then(Value::as_str) == Some("header") {
        if let Some(o) = v.as_object_mut() {
            o.remove("seed");
        }
    }
    v
}

/// The client side of a session, independent of Godot: consumes the session's redacted lines
/// into a `Replay`. Tested without Godot.
pub struct Client {
    pub session: Session,
    pub map: Arc<Map>,
    pub map_path: PathBuf,
    pub replay: Option<Replay>,
    header: Option<Value>,
    pub since: usize,
    pub error: Option<String>,
    /// Actions replayed from the forked log (0 for a new game).
    pub prefix: usize,
    /// The full log on disk (with the seed), for `state_now`.
    pub log: PathBuf,
    /// `diplomacy_for`'s last answer: (action lines, seat, value).
    dip_cache: Option<(usize, i64, Value)>,
    /// The engine's state, kept in step with the lines received (the seed stays here, never
    /// in what GDScript gets): views of seats whose prompt isn't live (diplomacy after a
    /// surrender, supply during other turns). None until the setup line, or if it fell out of
    /// step (then `state_now` reads the log on disk).
    shadow: Option<(engine::GameState, engine::RngDice)>,
    seed: Option<u64>,
}

impl Client {
    pub fn start(root: &Path, runs_dir: &Path, req: &NewGame) -> Result<Client, String> {
        let map_path = root.join(req.map.trim().trim_start_matches("./"));
        let map = Arc::new(Map::load(&map_path).map_err(|e| format!("map: {e}"))?);
        let log = new_log_path(runs_dir);
        let id = log.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let session = Session::start(id, root, req, Some(log.clone())).map_err(|e| e.to_string())?;
        let prefix = req.fork.as_ref().map_or(0, |f| f.actions);
        Ok(Client { session, map, map_path, replay: None, header: None, since: 0, error: None, prefix, log, dip_cache: None, shadow: None, seed: None })
    }

    /// Take the lines the session has published since the last call. Returns how many action
    /// lines were added.
    pub fn pull(&mut self) -> usize {
        let snap = self.session.snapshot(self.since, None);
        self.since = snap.total;
        let before = self.replay.as_ref().map_or(0, |r| r.len());
        for (i, l) in snap.lines.into_iter().enumerate() {
            if l.get("type").and_then(Value::as_str) == Some("header") {
                self.seed = l.get("seed").and_then(Value::as_u64);
            }
            let l = client_line(l);
            self.shadow_line(&l);
            match l.get("type").and_then(Value::as_str) {
                Some("header") => self.header = Some(l),
                Some("setup") => match &self.header {
                    Some(h) => match Replay::begin(h, &l, self.map.clone(), &self.map_path) {
                        Ok(r) => self.replay = Some(r),
                        Err(e) => self.error = Some(e),
                    },
                    None => self.error = Some("setup line before the header".into()),
                },
                _ => {
                    if let Some(r) = &mut self.replay {
                        r.push_line(&l, i + 1);
                    }
                }
            }
        }
        self.replay.as_ref().map_or(0, |r| r.len()) - before
    }
}

impl Client {
    /// Keep the shadow state in step: the setup line creates it, action lines apply.
    fn shadow_line(&mut self, l: &Value) {
        match l.get("type").and_then(Value::as_str) {
            Some("setup") => {
                self.shadow = (|| {
                    let h = self.header.as_ref()?;
                    let seed = self.seed?;
                    let rules: engine::RulesConfig = serde_json::from_value(h.get("rules")?.clone()).ok()?;
                    let np = h.get("players")?.as_array()?.len() as u8;
                    Some((engine::GameState::new(self.map.clone(), Arc::new(rules), np, seed), engine::RngDice::for_game(seed)))
                })();
            }
            Some("action") => {
                let ok = self.shadow.as_mut().is_some_and(|(st, dice)| {
                    serde_json::from_value::<Action>(l["action"].clone()).ok().is_some_and(|a| st.apply(a, dice, &mut ()).is_ok())
                });
                if !ok {
                    self.shadow = None;
                }
            }
            _ => {}
        }
    }

    /// The game state now: the shadow state, or rebuilt from the full log on disk (its seed
    /// and actions; a line still being written is skipped).
    pub fn state_now(&self) -> Result<engine::GameState, String> {
        if let Some((st, _)) = &self.shadow {
            return Ok(st.clone());
        }
        let text = std::fs::read_to_string(&self.log).map_err(|e| format!("{}: {e}", self.log.display()))?;
        state_from_log(&text, self.map.clone())
    }

    /// Forage limits per territory now (the units each feeds, armies' trains included), as the
    /// prompt's `forage`; empty without the forage rules.
    pub fn forage_now(&self) -> Vec<u32> {
        let Some((st, _)) = &self.shadow else { return Vec::new() };
        if !st.rules.forage.enabled {
            return Vec::new();
        }
        (0..st.map.num_territories() as engine::TerritoryId).map(|t| st.forage_limit(t).min(999)).collect()
    }

    /// The `diplomacy` block of the prompt `seat` would get now (null without the diplomacy
    /// rules), cached per number of lines received.
    pub fn diplomacy_for(&mut self, seat: i64) -> Result<Value, String> {
        let n = self.replay.as_ref().map_or(0, |r| r.len());
        if let Some((k, s, v)) = &self.dip_cache {
            if *k == n && *s == seat {
                return Ok(v.clone());
            }
        }
        let owned;
        let st = match &self.shadow {
            Some((st, _)) => st,
            None => {
                owned = self.state_now()?;
                &owned
            }
        };
        if seat < 0 || seat as usize >= st.num_players as usize {
            return Err(format!("no seat {seat}"));
        }
        let p = play::prompt::Prompt::new(st, seat as engine::PlayerId);
        let v = p.diplomacy.as_ref().map(|d| serde_json::to_value(d).unwrap_or(Value::Null)).unwrap_or(Value::Null);
        self.dip_cache = Some((n, seat, v.clone()));
        Ok(v)
    }
}

/// Re-simulate a log's text (header with seed and rules, setup, action lines) into the game
/// state after its last complete action line.
pub fn state_from_log(text: &str, map: Arc<Map>) -> Result<engine::GameState, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Value = serde_json::from_str(lines.next().ok_or("empty log")?).map_err(|e| e.to_string())?;
    let seed = header["seed"].as_u64().ok_or("no seed")?;
    let rules: engine::RulesConfig = serde_json::from_value(header.get("rules").cloned().ok_or("no rules")?).map_err(|e| format!("rules: {e}"))?;
    let np = header["players"].as_array().ok_or("no players")?.len() as u8;
    let mut state = engine::GameState::new(map, Arc::new(rules), np, seed);
    let mut dice = engine::RngDice::for_game(seed);
    for l in lines {
        let Ok(v) = serde_json::from_str::<Value>(l) else { break };
        if v.get("type").and_then(Value::as_str) != Some("action") {
            continue;
        }
        let a: Action = serde_json::from_value(v["action"].clone()).map_err(|e| format!("action: {e}"))?;
        state.apply(a, &mut dice, &mut ()).map_err(|e| format!("seq {}: {e:?}", v["seq"]))?;
    }
    Ok(state)
}

fn new_log_path(runs_dir: &Path) -> PathBuf {
    let ts = play::api::timestamp();
    let mut p = runs_dir.join(format!("{ts}.jsonl"));
    let mut k = 2;
    while p.exists() {
        p = runs_dir.join(format!("{ts}-{k}.jsonl"));
        k += 1;
    }
    p
}

fn battle_odds() -> &'static engine::BattleOdds {
    static ODDS: OnceLock<engine::BattleOdds> = OnceLock::new();
    ODDS.get_or_init(|| engine::BattleOdds::new(200))
}

/// A live game. `GameSession.start(new_game, repo_root, runs_dir)`; check `is_ok()`. Call
/// `poll()` every frame; it never blocks.
#[derive(GodotClass)]
#[class(base = RefCounted, init)]
pub struct GameSession {
    client: Option<Client>,
    error: String,
}

impl GameSession {
    fn replay(&self) -> Option<&Replay> {
        self.client.as_ref().and_then(|c| c.replay.as_ref())
    }
    fn pos(&self, pos: i64) -> usize {
        pos.clamp(0, self.replay().map_or(0, |r| r.len()) as i64) as usize
    }
}

#[godot_api]
impl GameSession {
    /// Start a game. `new_game` takes the fields of the play server's `POST /api/new`: `map`
    /// (relative to `repo_root`), `seats: [{type: "human", name} | {type: "ai", spec}]`, `seed`
    /// (optional; never sent back), `rules` (object, optional; `{"preset": ...}` allowed),
    /// `difficulty`, `personalities`. The log goes to `runs_dir` (default
    /// `<repo_root>/runs/human`).
    #[func]
    fn start(new_game: VarDictionary, repo_root: GString, runs_dir: GString) -> Gd<GameSession> {
        let req = variant_to_json(&new_game.to_variant());
        let root = PathBuf::from(repo_root.to_string());
        let runs = if runs_dir.is_empty() { root.join("runs/human") } else { PathBuf::from(runs_dir.to_string()) };
        let res = catch_unwind(AssertUnwindSafe(|| -> Result<Client, String> {
            let req: NewGame = serde_json::from_value(req).map_err(|e| format!("bad new-game request: {e}"))?;
            Client::start(&root, &runs, &req)
        }));
        let mut out = GameSession { client: None, error: String::new() };
        match res {
            Ok(Ok(c)) => out.client = Some(c),
            Ok(Err(e)) => out.error = e,
            Err(p) => out.error = format!("panic while starting: {}", panic_text(p)),
        }
        Gd::from_object(out)
    }

    /// Retry from a replay position: replay `log_path` (filesystem path) up to `action_index`
    /// actions with its own seed, then hand `seat` to a human called `name`. The other seats
    /// keep their agents (other human seats become greedy). The new log records
    /// `forked_from`; the first `fork_prefix()` lines are the replayed ones.
    #[func]
    fn start_fork(log_path: GString, action_index: i64, seat: i64, name: GString, repo_root: GString, runs_dir: GString) -> Gd<GameSession> {
        let root = PathBuf::from(repo_root.to_string());
        let runs = if runs_dir.is_empty() { root.join("runs/human") } else { PathBuf::from(runs_dir.to_string()) };
        let (lp, nm) = (PathBuf::from(log_path.to_string()), name.to_string());
        let res = catch_unwind(AssertUnwindSafe(|| -> Result<Client, String> {
            let req = play::session::fork_request(&root, &lp, action_index.max(0) as usize, seat.max(0) as usize, if nm.is_empty() { "You" } else { &nm })?;
            Client::start(&root, &runs, &req)
        }));
        let mut out = GameSession { client: None, error: String::new() };
        match res {
            Ok(Ok(c)) => out.client = Some(c),
            Ok(Err(e)) => out.error = e,
            Err(p) => out.error = format!("panic while starting: {}", panic_text(p)),
        }
        Gd::from_object(out)
    }

    /// Surrender (or watch): like `start_fork`, but `seat` goes to an AI (`greedy`) too, so the
    /// replayed prefix shows at once and the rest of the game plays itself for watching.
    #[func]
    fn start_watch(log_path: GString, action_index: i64, seat: i64, repo_root: GString, runs_dir: GString) -> Gd<GameSession> {
        let root = PathBuf::from(repo_root.to_string());
        let runs = if runs_dir.is_empty() { root.join("runs/human") } else { PathBuf::from(runs_dir.to_string()) };
        let lp = PathBuf::from(log_path.to_string());
        let res = catch_unwind(AssertUnwindSafe(|| -> Result<Client, String> {
            let seat = seat.max(0) as usize;
            let mut req = play::session::fork_request(&root, &lp, action_index.max(0) as usize, seat, "AI")?;
            req.seats[seat] = play::session::SeatSpec::Ai { spec: "greedy".into() };
            Client::start(&root, &runs, &req)
        }));
        let mut out = GameSession { client: None, error: String::new() };
        match res {
            Ok(Ok(c)) => out.client = Some(c),
            Ok(Err(e)) => out.error = e,
            Err(p) => out.error = format!("panic while starting: {}", panic_text(p)),
        }
        Gd::from_object(out)
    }

    /// For a fork: the number of replayed actions (0 for a new game).
    #[func]
    fn fork_prefix(&self) -> i32 {
        self.client.as_ref().map_or(0, |c| c.prefix as i32)
    }

    #[func]
    fn is_ok(&self) -> bool {
        self.client.is_some()
    }
    #[func]
    fn get_error(&self) -> GString {
        GString::from(self.error.as_str())
    }

    /// New lines and the prompt: `{added (action lines added by this call), steps
    /// (step_count), prompt (Dictionary or null: the play crate's Prompt for the seat to move,
    /// with only that seat's hand), prompt_id, finished, error ("" or the reason, e.g.
    /// "abandoned")}`. Never blocks.
    #[func]
    fn poll(&mut self) -> VarDictionary {
        let mut d = VarDictionary::new();
        let Some(c) = &mut self.client else { return d };
        let res = catch_unwind(AssertUnwindSafe(|| {
            let added = c.pull();
            // The prompt as of the lines pulled: a prompt published after the snapshot waits
            // for the next poll (its lines come with it).
            let snap = c.session.snapshot(c.since, None);
            let prompt = if snap.total == c.since { snap.prompt.as_ref().map(|p| serde_json::to_value(p).unwrap_or(Value::Null)) } else { None };
            (added, prompt, snap.prompt_id, snap.finished && snap.total == c.since, snap.error)
        }));
        match res {
            Ok((added, prompt, pid, finished, error)) => {
                put(&mut d, "added", (added as i64).to_variant());
                put(&mut d, "steps", (c.replay.as_ref().map_or(0, |r| r.len()) as i64).to_variant());
                put(&mut d, "prompt", prompt.as_ref().map(json_to_variant).unwrap_or_default());
                put(&mut d, "prompt_id", (pid as i64).to_variant());
                put(&mut d, "finished", finished.to_variant());
                let err = error.or_else(|| c.error.clone()).unwrap_or_default();
                put(&mut d, "error", gs(&err));
            }
            Err(p) => {
                put(&mut d, "finished", true.to_variant());
                put(&mut d, "error", gs(&format!("panic: {}", panic_text(p))));
            }
        }
        d
    }

    /// Submit an action for the prompted seat, in the log's action JSON (`{"kind": "attack",
    /// "from": 4, "to": 7, "dice": 3}`). `prompt_id` must be the current prompt's (stale
    /// clicks are rejected). Returns "" when accepted, else the reason.
    #[func]
    fn submit(&mut self, action: VarDictionary, prompt_id: i64) -> GString {
        let Some(c) = &self.client else { return GString::from("no game") };
        let v = variant_to_json(&action.to_variant());
        let res = catch_unwind(AssertUnwindSafe(|| -> Result<(), String> {
            let a: Action = serde_json::from_value(v.clone()).map_err(|e| format!("bad action {v}: {e}"))?;
            c.session.submit(a, None, (prompt_id >= 0).then_some(prompt_id as u64))
        }));
        match res {
            Ok(Ok(())) => GString::new(),
            Ok(Err(e)) => GString::from(e.as_str()),
            Err(p) => GString::from(format!("panic: {}", panic_text(p)).as_str()),
        }
    }

    /// The `diplomacy` block of the prompt `seat` would get now (Dictionary), rebuilt from the
    /// game so far: for the diplomacy screen outside that seat's turn, and when watching after
    /// a surrender (current friendliness, only living powers). Null without the diplomacy
    /// rules or on an error.
    #[func]
    fn diplomacy_for(&mut self, seat: i64) -> Variant {
        let Some(c) = &mut self.client else { return Variant::nil() };
        match catch_unwind(AssertUnwindSafe(|| c.diplomacy_for(seat))) {
            Ok(Ok(v)) => json_to_variant(&v),
            Ok(Err(e)) => {
                godot_warn!("diplomacy_for({seat}): {e}");
                Variant::nil()
            }
            Err(_) => Variant::nil(),
        }
    }

    /// Forage limits per territory as of the lines received (what the prompt's `forage` says
    /// on the human's turn), for the supply layer and attrition marks at any time; empty
    /// without the forage rules.
    #[func]
    fn forage_now(&self) -> PackedInt32Array {
        self.client.as_ref().map(|c| c.forage_now().into_iter().map(|x| x as i32).collect()).unwrap_or_default()
    }

    /// Stop the game (the thread ends at its next line or human prompt). The log so far stays
    /// on disk. Dropping the session does the same.
    #[func]
    fn abandon(&mut self) {
        if let Some(c) = &self.client {
            c.session.abandon();
        }
    }

    /// The log file (relative to the repository root when inside it).
    #[func]
    fn log_file(&self) -> GString {
        self.client.as_ref().and_then(|c| c.session.log_file.clone()).map(|s| GString::from(s.as_str())).unwrap_or_default()
    }
    #[func]
    fn map_path(&self) -> GString {
        self.client.as_ref().map(|c| GString::from(c.map_path.to_string_lossy().as_ref())).unwrap_or_default()
    }
    /// Seats played by humans, ascending.
    #[func]
    fn human_seats(&self) -> PackedInt32Array {
        self.client.as_ref().map(|c| c.session.human_seats.iter().map(|&s| s as i32).collect()).unwrap_or_default()
    }
    /// Display name per seat (a human's name or the AI spec label).
    #[func]
    fn seat_names(&self) -> PackedStringArray {
        self.client.as_ref().map(|c| c.session.names.iter().map(|s| GString::from(s.as_str())).collect()).unwrap_or_default()
    }
    /// Whether the header and setup have arrived (the board can be drawn).
    #[func]
    fn has_board(&self) -> bool {
        self.replay().is_some()
    }

    // The replay view of the lines received so far: the same shapes as ReplayLog's.

    #[func]
    fn header(&self) -> VarDictionary {
        self.replay().map(header_dict).unwrap_or_default()
    }
    #[func]
    fn player_count(&self) -> i32 {
        self.replay().map_or(0, |r| r.num_players() as i32)
    }
    #[func]
    fn step_count(&self) -> i32 {
        self.replay().map_or(0, |r| r.len() as i32)
    }
    #[func]
    fn line(&self, k: i32) -> VarDictionary {
        self.replay().map(|r| line_dict(r, k)).unwrap_or_default()
    }
    #[func]
    fn state(&self, pos: i64) -> VarDictionary {
        let Some(r) = self.replay() else { return VarDictionary::new() };
        let p = self.pos(pos);
        board_view(r, p, &r.board_at(p))
    }
    #[func]
    fn changed(&self, pos: i64) -> PackedInt32Array {
        self.replay().map(|r| changed_at(r, pos)).unwrap_or_default()
    }
    #[func]
    fn marks(&self, pos: i64) -> VarArray {
        let Some(r) = self.replay() else { return VarArray::new() };
        marks_to_array(&crate::viewer::marks(r, self.pos(pos)))
    }
    #[func]
    fn turn_at(&self, pos: i64) -> i32 {
        self.replay().map_or(0, |r| turn_at(r, self.pos(pos)))
    }

    /// Classic battle odds for `att` attacking armies (not counting the one left behind)
    /// against `def`, fought to the end: `{p_win, att_left, def_left}` (expected survivors).
    #[func]
    fn attack_odds(att: i32, def: i32) -> VarDictionary {
        let mut d = VarDictionary::new();
        let (a, b) = (att.max(0) as u32, def.max(0) as u32);
        let o = battle_odds();
        let (ea, ed) = if a > 0 && b > 0 { o.expected_survivors(a, b) } else { (a as f64, b as f64) };
        let p = if b == 0 { 1.0 } else if a == 0 { 0.0 } else { o.p_win(a, b) };
        put(&mut d, "p_win", p.to_variant());
        put(&mut d, "att_left", ea.to_variant());
        put(&mut d, "def_left", ed.to_variant());
        d
    }

    /// What the new-game screen offers: `{maps: [{file, id, name, territories, regions, naval,
    /// shapes, scenarios: [{id, name, majors}]}], agent_kinds, personalities, difficulties,
    /// presets: [{id, label, spec}]}` (the first preset is the new-game default: MCTS 0.3 s).
    #[func]
    fn options(repo_root: GString) -> VarDictionary {
        let root = PathBuf::from(repo_root.to_string());
        let res = catch_unwind(AssertUnwindSafe(|| {
            let app = play::api::App::new(root.clone(), root.join("runs/human"));
            let mut maps = app.list_maps();
            for m in &mut maps {
                let file = m["file"].as_str().unwrap_or("").to_string();
                let scen: Vec<Value> = Map::load(&root.join(&file))
                    .map(|map| {
                        map.def
                            .scenarios
                            .keys()
                            .filter_map(|k| map.scenario(Some(k)))
                            .map(|s| {
                                let nations: Vec<Value> = s.def.nations.iter().enumerate()
                                    .filter(|(i, _)| !s.minor.get(*i).copied().unwrap_or(false))
                                    .map(|(_, n)| serde_json::to_value(n).ok().and_then(|v| v.get("name").cloned()).unwrap_or(Value::Null))
                                    .collect();
                                json!({"id": s.key, "name": s.def.name, "majors": s.majors(), "seats": s.seats(), "nations": nations})
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                m["scenarios"] = Value::Array(scen);
            }
            json!({
                "maps": maps,
                "agent_kinds": ai::AGENT_KINDS,
                "personalities": ai::attitudes::PERSONALITIES,
                "difficulties": ["off", "easy", "normal", "hard", "expert"],
                "presets": [
                    {"id": "mcts-fast", "label": "MCTS (0.3 s)", "spec": "mcts:time_ms=300"},
                    {"id": "greedy", "label": "Greedy", "spec": "greedy"},
                    {"id": "wolf", "label": "Wolf", "spec": "wolf"},
                    {"id": "hahn", "label": "Hahn (best settings)", "spec": "hahn:supply=border,attack=high,reinforce=border"},
                    {"id": "mcts", "label": "MCTS strong (1 s)", "spec": "mcts:selection=puct,rollout_policy=greedy,eval=learned,time_ms=1000"},
                    {"id": "aggressive", "label": "Aggressive (baseline)", "spec": "aggressive"},
                    {"id": "passive", "label": "Passive (baseline)", "spec": "passive"},
                    {"id": "random", "label": "Random (baseline)", "spec": "random"}
                ],
            })
        }));
        match res {
            Ok(v) => json_to_variant(&v).to::<VarDictionary>(),
            Err(_) => VarDictionary::new(),
        }
    }

    /// Check an AI spec as the arena parses it: "" if valid, else the error.
    #[func]
    fn validate_spec(spec: GString) -> GString {
        match catch_unwind(|| play::session::build_ai(&spec.to_string()).map(|_| ())) {
            Ok(Ok(())) => GString::new(),
            Ok(Err(e)) => GString::from(e.as_str()),
            Err(_) => GString::from("invalid spec"),
        }
    }

    /// Check a rules object (Dictionary, may hold `preset`): "" if valid, else the error.
    #[func]
    fn validate_rules(rules: VarDictionary) -> GString {
        let v = variant_to_json(&rules.to_variant());
        match catch_unwind(AssertUnwindSafe(|| play::session::parse_rules(Some(&v)).map(|_| ()))) {
            Ok(Ok(())) => GString::new(),
            Ok(Err(e)) => GString::from(e.as_str()),
            Err(_) => GString::from("invalid rules"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::Rng;
    use std::time::{Duration, Instant};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
    }

    /// A human (random legal choices from the prompt) against two AIs through the client: the
    /// client's replay matches the log file at the end, no seed or card identity reaches it,
    /// and the log on disk opens in the viewer.
    #[test]
    fn client_plays_a_game() {
        let root = root();
        let runs = std::env::temp_dir().join(format!("godot-session-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runs);
        let req: NewGame = serde_json::from_value(json!({"map": "maps/gen-1-42.json", "seed": 3,
            "rules": {"max_rounds": 30},
            "seats": [{"type": "human", "name": "Ann"}, {"type": "ai", "spec": "greedy"}, {"type": "ai", "spec": "random"}]}))
        .unwrap();
        let mut c = Client::start(&root, &runs, &req).unwrap();
        let mut rng = Rng::new(9);
        let t0 = Instant::now();
        let mut acted = 0;
        loop {
            c.pull();
            let snap = c.session.snapshot(c.since, None);
            if snap.finished && snap.total == c.since {
                assert!(snap.error.is_none(), "{:?}", snap.error);
                break;
            }
            if let Some(p) = snap.prompt.filter(|_| snap.total == c.since) {
                let all = p.all_actions();
                let a = all[rng.below(all.len() as u32) as usize];
                c.session.submit(a, None, Some(snap.prompt_id)).unwrap();
                acted += 1;
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(t0.elapsed() < Duration::from_secs(120), "game took too long");
        }
        c.pull();
        assert!(acted > 10);
        let r = c.replay.as_ref().unwrap();
        assert_eq!(r.turn_ends_mismatched, 0);
        assert!(r.result.is_some());
        let file = root.join(c.session.log_file.as_ref().map(PathBuf::from).unwrap());
        let file = if file.exists() { file } else { PathBuf::from(c.session.log_file.clone().unwrap()) };
        let full = Replay::open(&file, None, Some(&root)).unwrap();
        assert_eq!(full.len(), r.len());
        for pos in (0..=r.len()).step_by(5) {
            let (a, b) = (r.board_at(pos), full.board_at(pos));
            assert_eq!((a.owner, a.armies, a.cards), (b.owner, b.armies, b.cards));
        }
        // Redaction: the client never saw the seed or a drawn card's identity; the file has both.
        let ui = c.session.snapshot(0, None).lines.into_iter().map(client_line).collect::<Vec<_>>();
        assert!(ui[0].get("seed").is_none());
        let text = serde_json::to_string(&ui).unwrap();
        assert!(!text.contains("\"candidates\""));
        for l in &ui {
            for e in l.get("events").and_then(Value::as_array).into_iter().flatten() {
                if e["kind"] == "card_drawn" {
                    assert!(e["card"].is_null());
                }
            }
        }
        let disk = std::fs::read_to_string(&file).unwrap();
        assert!(disk.contains("\"seed\":3"));
        let _ = std::fs::remove_dir_all(&runs);
    }

    /// Europe with diplomacy: at each human prompt, `diplomacy_for` (the state rebuilt from the
    /// log on disk) gives the prompt's own diplomacy block, and for an AI seat it lists only
    /// living majors.
    #[test]
    fn diplomacy_for_matches_the_prompt() {
        let root = root();
        let runs = std::env::temp_dir().join(format!("godot-dip-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&runs);
        let mut seats = vec![json!({"type": "human", "name": "Ann"})];
        for _ in 0..6 {
            seats.push(json!({"type": "ai", "spec": "greedy"}));
        }
        let req: NewGame = serde_json::from_value(json!({"map": "maps/europe-naval.json", "seed": 5,
            "rules": {"preset": "napoleonic-europe"}, "seats": seats}))
        .unwrap();
        let mut c = Client::start(&root, &runs, &req).unwrap();
        let mut rng = Rng::new(4);
        let t0 = Instant::now();
        let mut checked = 0;
        while checked < 6 {
            c.pull();
            let snap = c.session.snapshot(c.since, None);
            assert!(!snap.finished, "{:?}", snap.error);
            if let Some(p) = snap.prompt.filter(|_| snap.total == c.since) {
                // The log on disk is flushed line by line; wait until it holds every line.
                let want = serde_json::to_value(p.diplomacy.as_ref().unwrap()).unwrap();
                let got = c.diplomacy_for(p.seat as i64).unwrap();
                assert_eq!(got, want, "diplomacy at line {}", c.since);
                assert!(c.shadow.is_some(), "the shadow state keeps up");
                assert_eq!(c.forage_now(), p.nap.forage, "forage now at line {}", c.since);
                let other = c.diplomacy_for(3).unwrap();
                let st = c.state_now().unwrap();
                for w in other["powers"].as_array().unwrap() {
                    assert!(st.alive[w["seat"].as_u64().unwrap() as usize]);
                }
                checked += 1;
                let all: Vec<Action> = p.all_actions().into_iter().filter(|a| !matches!(a, Action::Offer { .. } | Action::BreakTreaty { .. })).collect();
                let a = all[rng.below(all.len() as u32) as usize];
                c.session.submit(a, None, Some(snap.prompt_id)).unwrap();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(t0.elapsed() < Duration::from_secs(120), "game took too long");
        }
        c.session.abandon();
        let _ = std::fs::remove_dir_all(&runs);
    }
}
