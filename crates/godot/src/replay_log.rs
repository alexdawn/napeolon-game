//! `ReplayLog`: a game log for the replay viewer (`docs/godot-plan.md`, M2).
//!
//! Shaped like the future `GameSession` interface so the UI code can be shared: a header
//! (players, nations, rules; never the seed), a list of lines (one per action, with the action
//! and its events as log JSON and a one-line text), and a drawable state view per position.
//! The board is rebuilt from the logged events in Rust (`replay.rs`); GDScript only draws.

use crate::replay::{Board, Replay};
use godot::prelude::*;
use serde_json::Value;
use std::path::Path;

/// A replay. Build with `ReplayLog.open(log_path, repo_root)`; check `is_ok()` / `get_error()`.
/// Positions run `0..=step_count()`: 0 is the setup, `k` the state after the k-th action.
/// Out-of-range positions are clamped; out-of-range lines return empty values.
#[derive(GodotClass)]
#[class(base = RefCounted, init)]
pub struct ReplayLog {
    replay: Option<Replay>,
    error: String,
}

/// Log JSON to a Godot value: objects become Dictionaries, arrays Arrays, integers int.
pub fn json_to_variant(v: &Value) -> Variant {
    match v {
        Value::Null => Variant::nil(),
        Value::Bool(b) => b.to_variant(),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_variant(),
            None => n.as_f64().unwrap_or(0.0).to_variant(),
        },
        Value::String(s) => GString::from(s.as_str()).to_variant(),
        Value::Array(a) => {
            let mut out = VarArray::new();
            for x in a {
                out.push(&json_to_variant(x));
            }
            out.to_variant()
        }
        Value::Object(m) => {
            let mut d = VarDictionary::new();
            for (k, x) in m {
                d.set(&GString::from(k.as_str()).to_variant(), &json_to_variant(x));
            }
            d.to_variant()
        }
    }
}

pub fn put(d: &mut VarDictionary, k: &str, v: Variant) {
    d.set(&GString::from(k).to_variant(), &v);
}

pub fn ints<T: Copy + Into<i64>>(v: &[T]) -> PackedInt32Array {
    v.iter().map(|&x| x.into() as i32).collect()
}

pub fn gs(s: &str) -> Variant {
    GString::from(s).to_variant()
}

pub fn board_view(r: &Replay, pos: usize, b: &Board) -> VarDictionary {
    let mut d = VarDictionary::new();
    let t = b.totals();
    put(&mut d, "position", (pos as i64).to_variant());
    put(&mut d, "owner", ints(&b.owner).to_variant());
    put(&mut d, "armies", ints(&b.armies).to_variant());
    put(&mut d, "cavalry", ints(&b.cavalry).to_variant());
    put(&mut d, "artillery", ints(&b.artillery).to_variant());
    let mut ships = VarArray::new();
    for sh in &b.ships {
        let mut s = VarDictionary::new();
        put(&mut s, "id", (sh.id as i64).to_variant());
        put(&mut s, "owner", (sh.owner as i64).to_variant());
        put(&mut s, "kind", gs(&sh.kind));
        put(&mut s, "zone", (sh.zone as i64).to_variant());
        put(&mut s, "cargo", (sh.cargo as i64).to_variant());
        put(&mut s, "group", (sh.group as i64).to_variant());
        put(&mut s, "marshal", sh.marshal.map_or(-1, |m| m as i64).to_variant());
        ships.push(&s.to_variant());
    }
    put(&mut d, "ships", ships.to_variant());
    let mut marshals = VarArray::new();
    for m in &b.marshals {
        marshals.push(&json_to_variant(m));
    }
    put(&mut d, "marshals", marshals.to_variant());
    put(&mut d, "current", (b.current as i64).to_variant());
    put(&mut d, "turn", (b.turn as i64).to_variant());
    put(&mut d, "round", (b.round as i64).to_variant());
    let mut alive = VarArray::new();
    for &a in &b.alive {
        alive.push(&a.to_variant());
    }
    put(&mut d, "alive", alive.to_variant());
    put(&mut d, "territories", ints(&t.territories).to_variant());
    put(&mut d, "army_totals", ints(&t.armies).to_variant());
    put(&mut d, "cards", ints(&t.cards).to_variant());
    put(&mut d, "vp", ints(&b.vp(&r.victory_cities)).to_variant());
    put(&mut d, "income", ints(&b.income).to_variant());
    put(&mut d, "trade", ints(&b.trade).to_variant());
    put(&mut d, "income_carry", ints(&b.income_carry).to_variant());
    put(&mut d, "points", ints(&r.seat_points(b)).to_variant());
    let mut reformed = VarArray::new();
    for &x in &b.reformed {
        reformed.push(&x.to_variant());
    }
    put(&mut d, "reformed", reformed.to_variant());
    // Treaties made so far (starting ones, accepted offers; broken ones gone).
    let mut treaties = VarArray::new();
    for t in &b.treaties {
        let mut x = VarDictionary::new();
        put(&mut x, "players", ints(&t.players).to_variant());
        put(&mut x, "rounds", (t.rounds as i64).to_variant());
        put(&mut x, "name", gs(&t.name));
        put(&mut x, "kind", gs(&t.kind));
        treaties.push(&x.to_variant());
    }
    put(&mut d, "treaties", treaties.to_variant());
    put(&mut d, "game_over", (b.game_over || (pos == r.len() && r.result.is_some())).to_variant());
    d
}

impl ReplayLog {
    fn r(&self) -> Option<&Replay> {
        self.replay.as_ref()
    }

    fn pos(&self, pos: i64) -> usize {
        pos.clamp(0, self.r().map_or(0, |r| r.len()) as i64) as usize
    }
}

#[godot_api]
impl ReplayLog {
    /// Read a `.jsonl` or `.jsonl.gz` log. Its map (`header.map_file`, relative to the
    /// repository root) is looked up under `repo_root`, then next to the log and its parent
    /// directories. Filesystem paths (globalize `res://` ones first).
    #[func]
    fn open(log_path: GString, repo_root: GString) -> Gd<ReplayLog> {
        let (lp, root) = (log_path.to_string(), repo_root.to_string());
        let res = std::panic::catch_unwind(|| {
            let root = (!root.is_empty()).then(|| Path::new(&root).to_path_buf());
            Replay::open(Path::new(&lp), None, root.as_deref())
        });
        let mut out = ReplayLog { replay: None, error: String::new() };
        match res {
            Ok(Ok(r)) => out.replay = Some(r),
            Ok(Err(e)) => out.error = e,
            Err(_) => out.error = format!("{lp}: panic while reading the log"),
        }
        Gd::from_object(out)
    }

    #[func]
    fn is_ok(&self) -> bool {
        self.replay.is_some()
    }
    #[func]
    fn get_error(&self) -> GString {
        GString::from(self.error.as_str())
    }
    /// Problems found while replaying: unknown event kinds, turn_end disagreements, an
    /// unfinished log. Empty for a clean log from this engine version.
    #[func]
    fn get_warnings(&self) -> PackedStringArray {
        self.r().iter().flat_map(|r| r.warnings.iter()).map(|s| GString::from(s.as_str())).collect()
    }
    /// The map file the log was resolved to (for `MapData.load`).
    #[func]
    fn map_path(&self) -> GString {
        self.r().map(|r| GString::from(r.map_path.to_string_lossy().as_ref())).unwrap_or_default()
    }
    /// `turn_end` lines checked against the rebuilt board, and how many disagreed.
    #[func]
    fn turn_ends_checked(&self) -> i32 {
        self.r().map_or(0, |r| r.turn_ends_checked as i32)
    }
    #[func]
    fn turn_ends_mismatched(&self) -> i32 {
        self.r().map_or(0, |r| r.turn_ends_mismatched as i32)
    }

    /// `{version, ruleset, map_id, map_file, players: [{seat, name, agent, label, short, spec,
    /// personality, difficulty, minor}], nations: [{name, colour, minor}] (empty without a
    /// scenario), marshal_names, scenario (name or ""), victory_cities: [{territory, city}],
    /// victory_vp (0: none), trade_zones: [{zone, amount}], fortresses: [{territory, name,
    /// walls, home_only, home}], treaties: [{players, rounds, name}], income_scale (0: off),
    /// home_points, province_points (per territory; empty: off), home_of (per territory, the
    /// seat it starts with), rules, result (null while
    /// unfinished)}`. `label` is the players-table name ("France (vengeful)", "Player 2 — greedy"),
    /// `short` the action-text name, `spec` the full agent spec for a tooltip. The seed is
    /// deliberately left out.
    #[func]
    fn header(&self) -> VarDictionary {
        self.r().map(header_dict).unwrap_or_default()
    }

    #[func]
    fn player_count(&self) -> i32 {
        self.r().map_or(0, |r| r.num_players() as i32)
    }

    /// Number of action lines; positions are `0..=step_count()`.
    #[func]
    fn step_count(&self) -> i32 {
        self.r().map_or(0, |r| r.len() as i32)
    }

    /// Line `k` (1..=step_count()), the action that leads to position k: `{seq, turn, round,
    /// player, phase, text, summary, action, events}`. `action` and `events` are the log's JSON;
    /// `summary` is the agent's one-line explanation (the full decision trace is not passed).
    #[func]
    fn line(&self, k: i32) -> VarDictionary {
        self.r().map(|r| line_dict(r, k)).unwrap_or_default()
    }

    /// Every line's text, `texts()[k - 1]` for line k (for the log panel).
    #[func]
    fn texts(&self) -> PackedStringArray {
        self.r().iter().flat_map(|r| r.steps.iter()).map(|s| GString::from(s.text.as_str())).collect()
    }

    /// Every line's playback pacing class, `line_paces()[k - 1]` for line k: `marshal_battle`,
    /// `conquest`, `battle` (nothing taken), `move` or `other`.
    #[func]
    fn line_paces(&self) -> PackedStringArray {
        self.r().iter().flat_map(|r| r.steps.iter()).map(|s| GString::from(s.pace.name())).collect()
    }

    /// Every line's acting seat, `line_players()[k - 1]` for line k.
    #[func]
    fn line_players(&self) -> PackedInt32Array {
        self.r().iter().flat_map(|r| r.steps.iter()).map(|s| s.player as i32).collect()
    }

    /// The drawable state at a position: `{position, owner, armies, cavalry, artillery (empty
    /// without unit types), ships: [{id, owner, kind, zone, cargo}], marshals (the log's objects),
    /// current, turn, round, alive, territories, army_totals, cards (per seat: counts only),
    /// vp (victory cities owned; zeros without them), income (per seat from the latest
    /// turn_end, empty before it), trade (trade income at the seat's latest turn start),
    /// reformed (per seat), income_carry and points (scaled province income: points carried
    /// from the latest turn_end, and province points held now; empty when off), game_over}`.
    #[func]
    fn state(&self, pos: i64) -> VarDictionary {
        let Some(r) = self.r() else { return VarDictionary::new() };
        let p = self.pos(pos);
        board_view(r, p, &r.board_at(p))
    }

    #[func]
    fn owners_at(&self, pos: i64) -> PackedInt32Array {
        self.r().map(|r| ints(&r.board_at(self.pos(pos)).owner)).unwrap_or_default()
    }

    #[func]
    fn armies_at(&self, pos: i64) -> PackedInt32Array {
        self.r().map(|r| ints(&r.board_at(self.pos(pos)).armies)).unwrap_or_default()
    }

    /// Territories whose owner or army count changed from position `pos - 1` to `pos`.
    #[func]
    fn changed(&self, pos: i64) -> PackedInt32Array {
        let Some(r) = self.r() else { return PackedInt32Array::new() };
        if pos < 1 || pos as usize > r.len() {
            return PackedInt32Array::new();
        }
        ints(&r.steps[pos as usize - 1].changed)
    }

    /// Positions where a turn starts (the next line is the turn's first), ascending.
    #[func]
    fn turn_starts(&self) -> PackedInt32Array {
        self.r().map(|r| r.turn_starts().into_iter().map(|p| p as i32).collect()).unwrap_or_default()
    }

    /// The turn being played at a position: that of the next line (the last line's at the end).
    #[func]
    fn turn_at(&self, pos: i64) -> i32 {
        let Some(r) = self.r() else { return 0 };
        let p = self.pos(pos);
        r.steps.get(p).or(r.steps.last()).map_or(0, |s| s.turn as i32)
    }

    /// The turn trail at a position (M3): the marks of the turn being shown up to this action,
    /// `[{kind, player, from, to, from_sea, to_sea, label, outcome, current, emphasis, slot,
    /// lines}]`. `kind` is place, attack, move, fortify, march, sail, load, unload, landing,
    /// build or sea_battle; endpoints are sea zones where `from_sea`/`to_sea` say so.
    #[func]
    fn marks(&self, pos: i64) -> VarArray {
        let Some(r) = self.r() else { return VarArray::new() };
        marks_to_array(&crate::viewer::marks(r, self.pos(pos)))
    }

    /// Chart series from the `turn_end` lines: `{turns: PackedInt32Array, positions:
    /// PackedInt32Array, metrics: PackedStringArray, series: {metric: [PackedInt32Array per
    /// seat]}}`.
    #[func]
    fn chart(&self) -> VarDictionary {
        let mut d = VarDictionary::new();
        let Some(r) = self.r() else { return d };
        let c = crate::viewer::chart(r);
        put(&mut d, "turns", ints(&c.turns).to_variant());
        put(&mut d, "positions", c.positions.iter().map(|&p| p as i32).collect::<PackedInt32Array>().to_variant());
        put(&mut d, "metrics", c.metrics.iter().map(|m| GString::from(*m)).collect::<PackedStringArray>().to_variant());
        let mut series = VarDictionary::new();
        for (m, s) in c.metrics.iter().zip(&c.series) {
            let mut seats = VarArray::new();
            for v in s {
                seats.push(&ints(v).to_variant());
            }
            put(&mut series, m, seats.to_variant());
        }
        put(&mut d, "series", series.to_variant());
        d
    }

    /// Whether "retry from here" can fork this log: it has a seed and replayed cleanly. The
    /// fork itself re-simulates in Rust (`GameSession.start_fork`) and fails with an error if
    /// the current engine can't replay the log's actions.
    #[func]
    fn can_retry(&self) -> bool {
        self.r().is_some_and(|r| r.has_seed && r.turn_ends_mismatched == 0 && !r.is_empty())
    }

    /// Whether any `turn_end` carries attitudes.
    #[func]
    fn has_attitudes(&self) -> bool {
        self.r().is_some_and(crate::viewer::has_attitudes)
    }

    /// The attitudes panel at a position: `{turn, rows: [{from, to, beta, label, reason}],
    /// p_win}` from the latest snapshot at or before it; empty before the first.
    #[func]
    fn attitudes(&self, pos: i64) -> VarDictionary {
        let Some(r) = self.r() else { return VarDictionary::new() };
        match crate::viewer::attitudes_at(r, self.pos(pos)) {
            Some(v) => json_to_variant(&v).to::<VarDictionary>(),
            None => VarDictionary::new(),
        }
    }

    /// The decision panel for line k (1..=step_count()): `{headline, meta, events,
    /// has_decision, agent, summary, candidates: [{rank, text, score, note, chosen}], plan,
    /// stats, extra}`. A replay viewer feature: live play never passes decision traces.
    #[func]
    fn decision(&self, k: i32) -> VarDictionary {
        let Some(r) = self.r() else { return VarDictionary::new() };
        match crate::viewer::decision_view(r, k.max(0) as usize) {
            Some(v) => json_to_variant(&v).to::<VarDictionary>(),
            None => VarDictionary::new(),
        }
    }
}

/// The header view (see `ReplayLog.header`); the seed is never included.
pub fn header_dict(r: &Replay) -> VarDictionary {
    let mut d = VarDictionary::new();
    put(&mut d, "version", (r.version as i64).to_variant());
    put(&mut d, "ruleset", gs(&r.ruleset));
    put(&mut d, "map_id", gs(&r.map_id));
    put(&mut d, "map_file", gs(&r.map_file));
    let mut players = VarArray::new();
    for p in &r.players {
        let mut x = VarDictionary::new();
        put(&mut x, "seat", (p.seat as i64).to_variant());
        put(&mut x, "name", gs(&p.name));
        put(&mut x, "agent", gs(&p.agent));
        put(&mut x, "label", gs(&p.label));
        put(&mut x, "short", gs(&p.short));
        put(&mut x, "spec", gs(&p.spec()));
        put(&mut x, "personality", gs(&p.personality));
        put(&mut x, "difficulty", gs(&p.difficulty));
        put(&mut x, "minor", p.minor.to_variant());
        players.push(&x.to_variant());
    }
    put(&mut d, "players", players.to_variant());
    let mut nations = VarArray::new();
    for n in &r.nations {
        let mut x = VarDictionary::new();
        put(&mut x, "name", gs(&n.name));
        put(&mut x, "colour", gs(&n.colour));
        put(&mut x, "minor", n.minor.to_variant());
        nations.push(&x.to_variant());
    }
    put(&mut d, "nations", nations.to_variant());
    let names: PackedStringArray = r.marshal_names.iter().map(|s| GString::from(s.as_str())).collect();
    put(&mut d, "marshal_names", names.to_variant());
    put(&mut d, "scenario", gs(&r.scenario_name));
    let mut cities = VarArray::new();
    for (t, c) in &r.victory_cities {
        let mut x = VarDictionary::new();
        put(&mut x, "territory", (*t as i64).to_variant());
        put(&mut x, "city", gs(c));
        cities.push(&x.to_variant());
    }
    put(&mut d, "victory_cities", cities.to_variant());
    put(&mut d, "victory_vp", (r.victory_vp as i64).to_variant());
    let mut zones = VarArray::new();
    for (z, a) in &r.trade_zones {
        let mut x = VarDictionary::new();
        put(&mut x, "zone", (*z as i64).to_variant());
        put(&mut x, "amount", (*a as i64).to_variant());
        zones.push(&x.to_variant());
    }
    put(&mut d, "trade_zones", zones.to_variant());
    let mut forts = VarArray::new();
    for f in &r.fortresses {
        let mut x = VarDictionary::new();
        put(&mut x, "territory", (f.territory as i64).to_variant());
        put(&mut x, "name", gs(&f.name));
        put(&mut x, "walls", (f.walls as i64).to_variant());
        put(&mut x, "home_only", f.home_only.to_variant());
        put(&mut x, "home", (r.home_of.get(f.territory as usize).copied().unwrap_or(0) as i64).to_variant());
        forts.push(&x.to_variant());
    }
    put(&mut d, "fortresses", forts.to_variant());
    let mut treaties = VarArray::new();
    for t in &r.treaties {
        let mut x = VarDictionary::new();
        put(&mut x, "players", ints(&t.players).to_variant());
        put(&mut x, "rounds", (t.rounds as i64).to_variant());
        put(&mut x, "name", gs(&t.name));
        put(&mut x, "kind", gs(&t.kind));
        treaties.push(&x.to_variant());
    }
    put(&mut d, "treaties", treaties.to_variant());
    put(&mut d, "income_scale", (r.income_scale as i64).to_variant());
    put(&mut d, "home_points", (r.home_points as i64).to_variant());
    put(&mut d, "province_points", ints(&r.province_points).to_variant());
    put(&mut d, "home_of", ints(&r.home_of).to_variant());
    put(&mut d, "rules", json_to_variant(&r.rules));
    put(&mut d, "result", r.result.as_ref().map(json_to_variant).unwrap_or_default());
    d
}

pub fn line_dict(r: &Replay, k: i32) -> VarDictionary {
    let mut d = VarDictionary::new();
    let Some(st) = r.steps.get((k as usize).wrapping_sub(1)) else { return d };
    put(&mut d, "seq", (st.seq as i64).to_variant());
    put(&mut d, "turn", (st.turn as i64).to_variant());
    put(&mut d, "round", (st.round as i64).to_variant());
    put(&mut d, "player", (st.player as i64).to_variant());
    put(&mut d, "phase", gs(&st.phase));
    put(&mut d, "text", gs(&st.text));
    put(&mut d, "summary", gs(&st.summary));
    put(&mut d, "pace", gs(st.pace.name()));
    put(&mut d, "action", json_to_variant(&st.action));
    put(&mut d, "events", json_to_variant(&Value::Array(st.events.clone())));
    d
}

/// Territories whose owner or army count changed from position `pos - 1` to `pos`.
pub fn changed_at(r: &Replay, pos: i64) -> PackedInt32Array {
    if pos < 1 || pos as usize > r.len() {
        return PackedInt32Array::new();
    }
    ints(&r.steps[pos as usize - 1].changed)
}

/// The turn being played at a position: that of the next line (the last line's at the end).
pub fn turn_at(r: &Replay, pos: usize) -> i32 {
    r.steps.get(pos).or(r.steps.last()).map_or(0, |s| s.turn as i32)
}

pub fn marks_to_array(ms: &[crate::viewer::Mark]) -> VarArray {
    let mut out = VarArray::new();
    for m in ms {
        let mut d = VarDictionary::new();
        put(&mut d, "kind", gs(m.kind));
        put(&mut d, "player", (m.player as i64).to_variant());
        put(&mut d, "from", (m.from as i64).to_variant());
        put(&mut d, "to", (m.to as i64).to_variant());
        put(&mut d, "from_sea", m.from_sea.to_variant());
        put(&mut d, "to_sea", m.to_sea.to_variant());
        put(&mut d, "label", gs(&m.label));
        put(&mut d, "outcome", gs(m.outcome));
        put(&mut d, "current", m.current.to_variant());
        put(&mut d, "emphasis", (m.emphasis as f64).to_variant());
        put(&mut d, "slot", (m.slot as i64).to_variant());
        put(&mut d, "lines", m.lines.iter().map(|&l| l as i32).collect::<PackedInt32Array>().to_variant());
        out.push(&d.to_variant());
    }
    out
}
