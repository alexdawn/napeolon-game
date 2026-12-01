//! Viewer extras over a [`Replay`], independent of Godot (M3): the turn trail (arrows and
//! placements of the turn being shown, as the web viewer's `trail.js`), chart series from the
//! `turn_end` lines (`chart.js`), the attitudes panel (`attitudes.js`) and the decision panel
//! (`panels.js`).

use crate::replay::{Board, Replay};
use serde_json::{json, Value};

/// One trail mark. Endpoints are territories unless the matching `*_sea` flag is set; a
/// single-point mark (placement, build, sea battle) has `from == to`.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// `place`, `attack`, `move`, `fortify`, `march`, `join` (an army marching to the guns),
    /// `sail`, `load`, `unload`, `landing`, `build` or `sea_battle`.
    pub kind: &'static str,
    pub player: u8,
    pub from: u16,
    pub to: u16,
    pub from_sea: bool,
    pub to_sea: bool,
    /// The short label drawn by the mark ("+3", "✓ →4", "×2 ✗", "→5", "⚓2").
    pub label: String,
    /// `conquered`, `repelled` or `partial` for attacks, marches with a battle and landings;
    /// empty otherwise.
    pub outcome: &'static str,
    /// The mark includes the action being shown.
    pub current: bool,
    /// 0..1: 1 for the current action, older marks fade.
    pub emphasis: f32,
    /// Index among earlier marks between the same two points (to offset parallel arrows).
    pub slot: u32,
    /// Line numbers (1-based positions) that contributed, ascending.
    pub lines: Vec<usize>,
    count: u32,
    total: u32,
    attacker_losses: u32,
    defender_losses: u32,
    moved: u32,
    conquered: bool,
    blitz: bool,
    battle: bool,
}

impl Mark {
    fn new(kind: &'static str, player: u8, from: u16, to: u16, from_sea: bool, to_sea: bool) -> Mark {
        Mark {
            kind,
            player,
            from,
            to,
            from_sea,
            to_sea,
            label: String::new(),
            outcome: "",
            current: false,
            emphasis: 0.0,
            slot: 0,
            lines: Vec::new(),
            count: 0,
            total: 0,
            attacker_losses: 0,
            defender_losses: 0,
            moved: 0,
            conquered: false,
            blitz: false,
            battle: false,
        }
    }
}

fn u(v: &Value, k: &str) -> Option<u64> {
    v.get(k).and_then(Value::as_u64)
}

fn kind_of(v: &Value) -> &str {
    v.get("kind").and_then(Value::as_str).unwrap_or("")
}

/// Index of the first action (0-based) of the turn that action `i` belongs to: a run with the
/// same `turn` and, outside setup, the same player.
pub fn turn_group_start(r: &Replay, i: usize) -> usize {
    let st = &r.steps[i];
    let mut j = i;
    while j > 0 {
        let p = &r.steps[j - 1];
        if p.turn != st.turn || (st.turn != 0 && p.player != st.player) {
            break;
        }
        j -= 1;
    }
    j
}

/// The trail at position `pos`: marks for the actions of the turn being shown, from its first
/// action up to action `pos` (none at position 0).
pub fn marks(r: &Replay, pos: usize) -> Vec<Mark> {
    let pos = pos.min(r.len());
    if pos == 0 {
        return Vec::new();
    }
    let cur = pos - 1;
    let start = turn_group_start(r, cur);
    let mut board: Board = r.board_at(start);
    let mut out: Vec<Mark> = Vec::new();
    fn find(out: &[Mark], kind: &str, from: u16, to: u16) -> Option<usize> {
        out.iter().position(|m| m.kind == kind && m.from == from && m.to == to)
    }
    fn get(out: &mut Vec<Mark>, m: Mark) -> usize {
        match out.iter().position(|x| x.kind == m.kind && x.from == m.from && x.to == m.to && x.from_sea == m.from_sea && x.to_sea == m.to_sea) {
            Some(i) => i,
            None => {
                out.push(m);
                out.len() - 1
            }
        }
    }
    fn touch(m: &mut Mark, line: usize) {
        if m.lines.last() != Some(&line) {
            m.lines.push(line);
        }
    }
    for i in start..=cur {
        let st = &r.steps[i];
        let line = i + 1;
        let a = &st.action;
        let ak = kind_of(a);
        let p = st.player;
        let mut atk: Option<usize> = None;
        let mut landing: Option<usize> = None;
        if matches!(ak, "attack" | "blitz") {
            if let (Some(f), Some(t)) = (u(a, "from"), u(a, "to")) {
                let k = get(&mut out, Mark::new("attack", p, f as u16, t as u16, false, false));
                touch(&mut out[k], line);
                out[k].count += 1;
                out[k].blitz |= ak == "blitz";
                atk = Some(k);
            }
        }
        let march = if ak == "march_army" {
            match (u(a, "to"), board.marshals.iter().find(|m| u(m, "id") == u(a, "marshal")).and_then(|m| u(m, "territory"))) {
                (Some(t), Some(f)) => Some((f as u16, t as u16)),
                _ => None,
            }
        } else {
            None
        };
        // Ship zones before the action (loads and landings are drawn from the ship's sea).
        let ship_zone = |board: &Board, ship: Option<u64>| board.ships.iter().find(|s| Some(s.id as u64) == ship).map(|s| s.zone);
        for e in &st.events {
            let pl = u(e, "player").map_or(p, |x| x as u8);
            match kind_of(e) {
                "placed" => {
                    if let Some(t) = u(e, "territory") {
                        let k = get(&mut out, Mark::new("place", pl, t as u16, t as u16, false, false));
                        touch(&mut out[k], line);
                        out[k].total += u(e, "count").unwrap_or(0) as u32;
                    }
                }
                "battle" if e.get("landing").and_then(Value::as_bool) == Some(true) => {
                    if let Some(k) = landing {
                        out[k].attacker_losses += u(e, "attacker_losses").unwrap_or(0) as u32;
                        out[k].defender_losses += u(e, "defender_losses").unwrap_or(0) as u32;
                    }
                }
                "battle" => {
                    if let Some(k) = atk.filter(|&k| Some(out[k].from as u64) == u(e, "from") && Some(out[k].to as u64) == u(e, "to")) {
                        out[k].attacker_losses += u(e, "attacker_losses").unwrap_or(0) as u32;
                        out[k].defender_losses += u(e, "defender_losses").unwrap_or(0) as u32;
                    }
                }
                "conquered" => {
                    if let (Some(f), Some(t)) = (u(e, "from"), u(e, "to")) {
                        for kind in ["attack", "march"] {
                            if let Some(k) = find(&out, kind, f as u16, t as u16) {
                                out[k].conquered = true;
                            }
                        }
                    }
                }
                "moved" => {
                    let (Some(f), Some(t)) = (u(e, "from"), u(e, "to")) else { continue };
                    let (f, t) = (f as u16, t as u16);
                    let c = u(e, "count").unwrap_or(0) as u32;
                    let fortify = matches!(ak, "fortify" | "fortify_units");
                    match find(&out, "attack", f, t).filter(|_| !fortify) {
                        Some(k) => {
                            touch(&mut out[k], line);
                            out[k].moved += c;
                        }
                        None => {
                            let k = get(&mut out, Mark::new(if fortify { "fortify" } else { "move" }, pl, f, t, false, false));
                            touch(&mut out[k], line);
                            out[k].total += c;
                        }
                    }
                }
                "army_moved" => {
                    let (Some(f), Some(t)) = (u(e, "from"), u(e, "to")) else { continue };
                    let k = get(&mut out, Mark::new("march", pl, f as u16, t as u16, false, false));
                    touch(&mut out[k], line);
                    out[k].total = out[k].total.max(u(e, "count").unwrap_or(0) as u32);
                }
                "army_joined" => {
                    // Marching to the guns: the joining army's units fight from where it
                    // stands; a dashed arrow from it to the battle, "+N".
                    let (Some(f), Some(t)) = (u(e, "from"), u(e, "to")) else { continue };
                    let k = get(&mut out, Mark::new("join", pl, f as u16, t as u16, false, false));
                    touch(&mut out[k], line);
                    out[k].total += u(e, "count").unwrap_or(0) as u32;
                }
                "army_battle" => {
                    if let Some((f, t)) = march {
                        let k = get(&mut out, Mark::new("march", p, f, t, false, false));
                        touch(&mut out[k], line);
                        out[k].battle = true;
                    }
                }
                "army_losses" | "pursuit" => {
                    if let Some((f, t)) = march {
                        if let Some(k) = find(&out, "march", f, t) {
                            let n = u(e, "count").unwrap_or(0) as u32;
                            if u(e, "player") == Some(p as u64) {
                                out[k].attacker_losses += n;
                            } else {
                                out[k].defender_losses += n;
                            }
                        }
                    }
                }
                "ship_moved" => {
                    let (Some(f), Some(t)) = (u(e, "from"), u(e, "to")) else { continue };
                    let k = get(&mut out, Mark::new("sail", pl, f as u16, t as u16, true, true));
                    touch(&mut out[k], line);
                    out[k].count += 1;
                }
                "loaded" => {
                    let (Some(f), Some(z)) = (u(e, "from"), ship_zone(&board, u(e, "ship"))) else { continue };
                    let k = get(&mut out, Mark::new("load", pl, f as u16, z, false, true));
                    touch(&mut out[k], line);
                    out[k].total += u(e, "count").unwrap_or(0) as u32;
                }
                "unloaded" => {
                    let (Some(t), Some(z)) = (u(e, "to"), ship_zone(&board, u(e, "ship"))) else { continue };
                    let k = get(&mut out, Mark::new("unload", pl, z, t as u16, true, false));
                    touch(&mut out[k], line);
                    out[k].total += u(e, "count").unwrap_or(0) as u32;
                }
                "landed" => {
                    let (Some(t), Some(z)) = (u(e, "to"), ship_zone(&board, u(e, "ship"))) else { continue };
                    let k = get(&mut out, Mark::new("landing", pl, z, t as u16, true, false));
                    touch(&mut out[k], line);
                    out[k].count += 1;
                    out[k].attacker_losses += u(e, "attacker_losses").unwrap_or(0) as u32;
                    out[k].defender_losses += u(e, "defender_losses").unwrap_or(0) as u32;
                    out[k].conquered |= e.get("conquered").and_then(Value::as_bool) == Some(true);
                    out[k].moved += (u(e, "count").unwrap_or(0) as u32).saturating_sub(u(e, "attacker_losses").unwrap_or(0) as u32);
                }
                // Phase 4: a landing fought as an army battle (rounds follow as `battle` with
                // `landing: true`), and marshals embarking with their armies.
                "landing_started" => {
                    let (Some(t), Some(z)) = (u(e, "to"), u(e, "zone")) else { continue };
                    let k = get(&mut out, Mark::new("landing", pl, z as u16, t as u16, true, false));
                    touch(&mut out[k], line);
                    out[k].count += 1;
                    out[k].total += u(e, "count").unwrap_or(0) as u32;
                    landing = Some(k);
                }
                "landing_ended" => {
                    if let Some(k) = landing {
                        out[k].conquered |= e.get("conquered").and_then(Value::as_bool) == Some(true);
                        out[k].moved += u(e, "landed").unwrap_or(0) as u32;
                    }
                }
                "embarked" => {
                    let Some(f) = u(e, "from") else { continue };
                    let first = e.get("ships").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_u64);
                    let Some(z) = ship_zone(&board, first) else { continue };
                    let k = get(&mut out, Mark::new("load", pl, f as u16, z, false, true));
                    touch(&mut out[k], line);
                    out[k].total += u(e, "count").unwrap_or(0) as u32;
                }
                "ship_built" => {
                    let Some(z) = u(e, "zone") else { continue };
                    let k = get(&mut out, Mark::new("build", pl, z as u16, z as u16, true, true));
                    touch(&mut out[k], line);
                    out[k].count += 1;
                }
                "naval_battle" => {
                    let Some(z) = u(e, "zone") else { continue };
                    let pl = u(e, "attacker").map_or(p, |x| x as u8);
                    let k = get(&mut out, Mark::new("sea_battle", pl, z as u16, z as u16, true, true));
                    touch(&mut out[k], line);
                    out[k].attacker_losses += u(e, "attacker_losses").unwrap_or(0) as u32;
                    out[k].defender_losses += u(e, "defender_losses").unwrap_or(0) as u32;
                }
                _ => {}
            }
        }
        board.apply_step_pub(st);
    }
    // Outcomes, labels, emphasis and slots.
    for m in &mut out {
        if matches!(m.kind, "attack" | "landing") || (m.kind == "march" && m.battle) {
            m.outcome = if m.conquered {
                "conquered"
            } else if m.blitz || m.defender_losses == 0 {
                "repelled"
            } else {
                "partial"
            };
        }
        let mark = match m.outcome {
            "conquered" => "✓",
            "repelled" => "✗",
            "partial" => "~",
            _ => "",
        };
        m.label = match m.kind {
            "place" => format!("+{}", m.total),
            "attack" | "landing" => {
                let mut parts = Vec::new();
                if m.count > 1 {
                    parts.push(format!("×{}", m.count));
                }
                parts.push(mark.to_string());
                if m.moved > 0 {
                    parts.push(format!("→{}", m.moved));
                }
                parts.join(" ")
            }
            "march" => {
                if m.battle {
                    format!("⚔{} {mark}", m.total)
                } else {
                    format!("⚔{}", m.total)
                }
            }
            "move" | "fortify" | "load" | "unload" => format!("→{}", m.total),
            "join" => format!("+{}", m.total),
            "sail" => {
                if m.count > 1 {
                    format!("⚓{}", m.count)
                } else {
                    String::new()
                }
            }
            "build" => format!("+{}⚓", m.count),
            "sea_battle" => format!("✕{}/{}", m.attacker_losses, m.defender_losses),
            _ => String::new(),
        };
        m.current = m.lines.contains(&pos);
    }
    // Older marks fade: rank the past ones by their latest line.
    let mut past: Vec<usize> = (0..out.len()).filter(|&k| !out[k].current).collect();
    past.sort_by_key(|&k| out[k].lines.last().copied().unwrap_or(0));
    let np = past.len().max(1) as f32;
    for (rank, &k) in past.iter().enumerate() {
        out[k].emphasis = 0.3 + 0.55 * (rank as f32 + 1.0) / np;
        // Ship moves fade faster (playtest 2: naval trails cluttered the map).
        if matches!(out[k].kind, "sail" | "load" | "build") {
            out[k].emphasis *= 0.5;
        }
    }
    for m in &mut out {
        if m.current {
            m.emphasis = 1.0;
        }
    }
    let mut seen: Vec<(u16, bool, u16, bool)> = Vec::new();
    for m in &mut out {
        if m.from == m.to && m.from_sea == m.to_sea {
            continue;
        }
        let key = (m.from, m.from_sea, m.to, m.to_sea);
        m.slot = seen.iter().filter(|&&k| k == key).count() as u32;
        seen.push(key);
    }
    out
}

/// Per-seat series from the `turn_end` lines for the chart: `turns[i]` is the turn number,
/// `positions[i]` the position it was written at, `series[metric][seat][i]` the value.
#[derive(Clone, Debug, Default)]
pub struct Chart {
    pub turns: Vec<u32>,
    pub positions: Vec<usize>,
    /// Metric names in display order (only those the log has).
    pub metrics: Vec<&'static str>,
    pub series: Vec<Vec<Vec<u32>>>,
}

pub fn chart(r: &Replay) -> Chart {
    let np = r.num_players();
    let names: [&'static str; 4] = ["territories", "armies", "cards", "income"];
    let mut c = Chart { series: vec![vec![Vec::new(); np]; names.len()], ..Default::default() };
    let mut has = [false; 4];
    for (i, st) in r.steps.iter().enumerate() {
        let Some(te) = &st.turn_end else { continue };
        c.turns.push(te.turn);
        c.positions.push(i + 1);
        for (m, v) in [&te.territories, &te.armies, &te.cards, &te.income].into_iter().enumerate() {
            has[m] |= v.is_some();
            for seat in 0..np {
                c.series[m][seat].push(v.as_ref().and_then(|v| v.get(seat).copied()).unwrap_or(0));
            }
        }
    }
    let mut series = Vec::new();
    for (m, s) in c.series.into_iter().enumerate() {
        if has[m] {
            c.metrics.push(names[m]);
            series.push(s);
        }
    }
    c.series = series;
    c
}

/// Label for an attitude value (the thresholds of `ai::attitudes::label` and `attitudes.js`).
pub fn attitude_label(beta: f64) -> &'static str {
    if beta >= 0.4 {
        "friendly"
    } else if beta >= 0.15 {
        "warm"
    } else if beta > -0.1 {
        "neutral"
    } else if beta > -0.25 {
        "wary"
    } else {
        "hostile"
    }
}

/// Does the log carry attitudes at all?
pub fn has_attitudes(r: &Replay) -> bool {
    r.steps.iter().any(|s| s.turn_end.as_ref().is_some_and(|t| t.attitudes.is_some()))
}

/// The attitude panel at `pos`: from the latest `turn_end` with attitudes at or before it, one
/// row per (AI seat with an attitude role, other seat): `{from, to, beta, label, reason}`, where
/// `reason` is the latest incident's text for that pair up to `pos`. Plus `p_win` per seat and
/// the turn of the snapshot. `None` when there is no snapshot yet.
pub fn attitudes_at(r: &Replay, pos: usize) -> Option<Value> {
    let pos = pos.min(r.len());
    let mut best: Option<(u32, &Value)> = None;
    let mut reasons: std::collections::BTreeMap<(u64, u64), String> = Default::default();
    for st in &r.steps[..pos] {
        let Some(te) = &st.turn_end else { continue };
        let Some(a) = &te.attitudes else { continue };
        best = Some((te.turn, a));
        for inc in a.get("incidents").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(to), Some(from)) = (u(inc, "to"), u(inc, "from")) {
                reasons.insert((to, from), incident_text(r, inc));
            }
        }
    }
    let (turn, a) = best?;
    let beta = a.get("beta").and_then(Value::as_array)?;
    let roles: Vec<bool> = r
        .players
        .iter()
        .map(|p| p.config.get("attitude").and_then(|x| x.get("role")).and_then(Value::as_str) == Some("ai"))
        .collect();
    let mut rows = Vec::new();
    for (i, row) in beta.iter().enumerate() {
        if !roles.get(i).copied().unwrap_or(false) {
            continue;
        }
        for (j, b) in row.as_array().into_iter().flatten().enumerate() {
            if i == j {
                continue;
            }
            let b = b.as_f64().unwrap_or(0.0);
            rows.push(json!({"from": i, "to": j, "beta": (b * 1000.0).round() / 1000.0, "label": attitude_label(b),
                "reason": reasons.get(&(i as u64, j as u64)).cloned().unwrap_or_default()}));
        }
    }
    Some(json!({"turn": turn, "rows": rows, "p_win": a.get("p_win").cloned().unwrap_or(Value::Null)}))
}

/// What `inc.from` did, as `inc.to` would put it ("France broke its Iberia bonus").
fn incident_text(r: &Replay, inc: &Value) -> String {
    let who = u(inc, "from").map(|p| r.player_name(p)).unwrap_or_else(|| "?".into());
    let terr = |k: &str| {
        inc.get(k)
            .and_then(|t| t.as_str().map(str::to_string).or_else(|| t.as_u64().and_then(|t| r.map.def.territories.get(t as usize)).map(|t| t.name.clone())))
            .unwrap_or_else(|| "it".into())
    };
    match inc.get("kind").and_then(Value::as_str).unwrap_or("") {
        "bonus" => format!("{who} broke its {} bonus", inc.get("region").and_then(Value::as_str).unwrap_or("?")),
        "took" => format!("{who} took {}", terr("territory")),
        "attacked" => format!("{who} attacked {}", terr("territory")),
        "help" => {
            let v: Vec<String> = inc.get("victims").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).map(|p| r.player_name(p)).collect();
            format!("{who} hit {}", if v.is_empty() { "its rivals".to_string() } else { v.join(" and ") })
        }
        "retook" => format!("it took {} back from {who}", terr("territory")),
        _ => inc.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
    }
}

/// The decision panel for line `k` (1-based): `{headline, meta, events: [json text], agent,
/// summary, candidates: [{rank, text, score, note, chosen}], plan (JSON or null), stats
/// ({key: text}), extra (pretty JSON of other fields, or "")}`; `has_decision` false without a
/// trace.
pub fn decision_view(r: &Replay, k: usize) -> Option<Value> {
    let st = r.steps.get(k.checked_sub(1)?)?;
    let events: Vec<String> = st.events.iter().map(|e| crate::describe::event_text(e, r)).collect();
    let meta = format!("seq {} · turn {} · round {} · phase {}", st.seq, st.turn, st.round, if st.phase.is_empty() { "?" } else { &st.phase });
    let mut out = json!({"headline": st.text, "meta": meta, "events": events, "has_decision": false});
    let Some(d) = st.decision.as_object() else { return Some(out) };
    out["has_decision"] = json!(true);
    out["agent"] = d.get("agent").cloned().unwrap_or(json!(""));
    out["summary"] = d.get("summary").cloned().unwrap_or(json!(""));
    let mut cands = Vec::new();
    if let Some(cs) = d.get("candidates").and_then(Value::as_array) {
        let same = |c: &Value| c.get("action") == Some(&st.action);
        let mut chosen = d.get("chosen").and_then(Value::as_u64).map(|x| x as usize).unwrap_or(0);
        if d.get("chosen").is_none() && !cs.first().is_some_and(same) {
            if let Some(m) = cs.iter().position(same) {
                chosen = m;
            }
        }
        for (i, c) in cs.iter().enumerate() {
            let text = c.get("action").map(|a| crate::describe::action_text(a, st.player, r)).unwrap_or_default();
            cands.push(json!({"rank": i + 1, "text": text, "score": c.get("score").and_then(Value::as_f64),
                "note": c.get("note").map(|n| n.as_str().map(str::to_string).unwrap_or_else(|| n.to_string())).unwrap_or_default(),
                "chosen": i == chosen}));
        }
    }
    out["candidates"] = Value::Array(cands);
    out["plan"] = d.get("plan").cloned().unwrap_or(Value::Null);
    let mut stats = serde_json::Map::new();
    if let Some(s) = d.get("stats").and_then(Value::as_object) {
        for (key, v) in s {
            let text = match v {
                Value::Number(n) => {
                    let f = n.as_f64().unwrap_or(0.0);
                    if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f:.3}") }
                }
                Value::String(x) => x.clone(),
                other => other.to_string(),
            };
            stats.insert(key.replace('_', " "), json!(text));
        }
    }
    out["stats"] = Value::Object(stats);
    let extra: serde_json::Map<String, Value> =
        d.iter().filter(|(k, _)| !matches!(k.as_str(), "agent" | "summary" | "candidates" | "plan" | "stats" | "chosen")).map(|(k, v)| (k.clone(), v.clone())).collect();
    out["extra"] = json!(if extra.is_empty() { String::new() } else { serde_json::to_string_pretty(&Value::Object(extra)).unwrap_or_default() });
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
    }

    fn open(name: &str) -> Replay {
        Replay::open(&root().join("viewer/samples").join(name), None, Some(&root())).unwrap()
    }

    #[test]
    fn marks_follow_the_turn() {
        for name in ["sample-game.jsonl", "naval-sea-battles-s65.jsonl", "marshals-twin-seas-s3.jsonl", "europe-1805-s5.jsonl", "units-twin-seas-s5.jsonl"] {
            let r = open(name);
            let mut kinds = std::collections::BTreeSet::new();
            for pos in 0..=r.len() {
                let ms = marks(&r, pos);
                if pos == 0 {
                    assert!(ms.is_empty());
                    continue;
                }
                let start = turn_group_start(&r, pos - 1);
                for m in &ms {
                    kinds.insert(m.kind);
                    assert!(m.lines.iter().all(|&l| l > start && l <= pos), "{name} {pos}: {m:?}");
                    assert!(m.emphasis > 0.0 && m.emphasis <= 1.0);
                    assert_eq!(m.current, m.lines.contains(&pos));
                    let n = if m.from_sea { r.map.num_seas() } else { r.map.num_territories() };
                    assert!((m.from as usize) < n);
                }
                // A conquering attack shows as a conquered attack mark.
                let st = &r.steps[pos - 1];
                if matches!(st.action["kind"].as_str(), Some("attack" | "blitz")) && st.events.iter().any(|e| e["kind"] == "conquered") {
                    let (f, t) = (st.action["from"].as_u64().unwrap() as u16, st.action["to"].as_u64().unwrap() as u16);
                    let m = ms.iter().find(|m| m.kind == "attack" && m.from == f && m.to == t).expect("attack mark");
                    assert_eq!(m.outcome, "conquered");
                    assert!(m.current && m.label.contains('✓'));
                }
                // Marching to the guns: a join arrow from the joining army and the text says so.
                if st.action["kind"] == "join_battle" {
                    let e = st.events.iter().find(|e| e["kind"] == "army_joined").expect("army_joined");
                    let (f, t) = (e["from"].as_u64().unwrap() as u16, e["to"].as_u64().unwrap() as u16);
                    let m = ms.iter().find(|m| m.kind == "join" && m.from == f && m.to == t).expect("join mark");
                    assert!(m.current && m.label.starts_with('+'), "{m:?}");
                    assert!(st.text.contains("marches to the guns from"), "{}", st.text);
                }
            }
            eprintln!("{name}: mark kinds {kinds:?}");
            assert!(kinds.contains("attack") || kinds.contains("march"), "{name}");
            if name.starts_with("naval") {
                assert!(kinds.contains("sail") && kinds.contains("build"), "{kinds:?}");
            }
            if name.starts_with("marshals") {
                assert!(kinds.contains("march"));
            }
        }
    }

    #[test]
    fn chart_has_a_point_per_turn_end() {
        let r = open("sample-game.jsonl");
        let c = chart(&r);
        let n = r.steps.iter().filter(|s| s.turn_end.is_some()).count();
        assert_eq!(c.turns.len(), n);
        assert!(c.metrics.contains(&"territories") && c.metrics.contains(&"armies"));
        for s in &c.series {
            assert_eq!(s.len(), r.num_players());
            assert!(s.iter().all(|v| v.len() == n));
        }
        // The last point's territories sum to the map size while every seat is counted.
        let k = c.metrics.iter().position(|m| *m == "territories").unwrap();
        let total: u32 = c.series[k].iter().map(|v| v[n - 1]).sum();
        assert_eq!(total as usize, r.map.num_territories());
    }

    #[test]
    fn attitudes_and_decisions() {
        let r = open("attitudes-twin-seas-s4.jsonl");
        assert!(has_attitudes(&r));
        assert!(attitudes_at(&r, 0).is_none());
        let a = attitudes_at(&r, r.len()).unwrap();
        let rows = a["rows"].as_array().unwrap();
        assert!(!rows.is_empty());
        for row in rows {
            assert_eq!(row["label"].as_str().unwrap(), attitude_label(row["beta"].as_f64().unwrap()));
        }
        assert!(!has_attitudes(&open("units-twin-seas-s5.jsonl")));

        let r = open("sample-game.jsonl");
        let mut with = 0;
        for k in 1..=r.len() {
            let d = decision_view(&r, k).unwrap();
            assert_eq!(d["headline"].as_str().unwrap(), r.steps[k - 1].text);
            if d["has_decision"] == true {
                with += 1;
                let cands = d["candidates"].as_array().unwrap();
                if !cands.is_empty() {
                    assert_eq!(cands.iter().filter(|c| c["chosen"] == true).count(), 1);
                    assert!(cands.iter().all(|c| !c["text"].as_str().unwrap().is_empty()));
                }
            }
        }
        assert!(with > 100, "{with}");
        assert!(decision_view(&r, 0).is_none());
        assert!(decision_view(&r, r.len() + 1).is_none());
    }

    /// Feeding lines one by one (live play) gives the same replay as reading the file.
    #[test]
    fn incremental_matches_batch() {
        let p = root().join("viewer/samples/naval-sea-battles-s65.jsonl");
        let batch = Replay::open(&p, None, Some(&root())).unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        let lines: Vec<Value> = text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap()).collect();
        let mut inc = Replay::begin(&lines[0], &lines[1], batch.map.clone(), &batch.map_path).unwrap();
        for (i, l) in lines[2..].iter().enumerate() {
            inc.push_line(l, i + 3);
        }
        inc.finish();
        assert_eq!(inc.len(), batch.len());
        for pos in (0..=batch.len()).step_by(7) {
            let (a, b) = (inc.board_at(pos), batch.board_at(pos));
            assert_eq!((a.owner, a.armies), (b.owner, b.armies));
        }
        assert_eq!(inc.turn_ends_mismatched, 0);
    }
}
