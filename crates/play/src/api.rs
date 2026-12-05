//! JSON API, independent of the transport: `App::handle_api` takes a method, path, query and
//! body and returns a status and a JSON value. `http.rs` puts it on a socket.

use crate::session::{build_ai, parse_rules, NewGame, Session};
use engine::{Action, Map, PlayerId, RulesConfig};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Sessions kept at once; starting more drops the oldest (its game thread stops).
const MAX_SESSIONS: usize = 16;

pub struct App {
    pub root: PathBuf,
    /// Where human games are logged (`runs/human` under the root by default).
    pub runs_dir: PathBuf,
    sessions: Mutex<Vec<Arc<Session>>>,
    counter: AtomicU64,
    /// Longest a request waits for the next prompt before returning what it has.
    pub wait: Duration,
}

pub struct Reply {
    pub status: u16,
    pub body: Value,
}

fn ok(body: Value) -> Reply {
    Reply { status: 200, body }
}
fn bad(status: u16, msg: impl Into<String>) -> Reply {
    Reply { status, body: json!({"error": msg.into()}) }
}

/// A scenario nation for a start screen: `{nation, colour, minor, difficulty, difficulty_label,
/// blurb}` (`difficulty` is `easy` / `normal` / `hard` / `very_hard`, absent when the scenario
/// gives none; preset round 4, `docs/europe.md`, "Difficulty labels").
pub fn nation_info(n: &engine::scenario::NationDef) -> Value {
    let mut v = json!({"nation": n.name, "colour": n.colour, "minor": n.minor});
    if let Some(d) = n.difficulty {
        v["difficulty"] = json!(d);
        v["difficulty_label"] = json!(d.label());
    }
    if let Some(b) = &n.blurb {
        v["blurb"] = json!(b);
    }
    v
}

/// The map's scenarios: `[{id, name, majors, seats, nations: [nation_info of each major]}]`.
pub fn scenarios_info(map: &Map) -> Vec<Value> {
    map.def
        .scenarios
        .keys()
        .filter_map(|k| map.scenario(Some(k)))
        .map(|s| {
            let nations: Vec<Value> = s.def.nations.iter().filter(|n| !n.minor).map(nation_info).collect();
            json!({"id": s.key, "name": s.def.name, "majors": s.majors(), "seats": s.seats(), "nations": nations})
        })
        .collect()
}

/// UTC timestamp `YYYYMMDD-HHMMSS` (no date crate needed).
pub fn timestamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

impl App {
    pub fn new(root: PathBuf, runs_dir: PathBuf) -> App {
        App { root, runs_dir, sessions: Mutex::new(Vec::new()), counter: AtomicU64::new(0), wait: Duration::from_secs(20) }
    }

    pub fn session(&self, id: &str) -> Option<Arc<Session>> {
        self.sessions.lock().unwrap().iter().find(|s| s.id == id).cloned()
    }

    /// Map files under `maps/` (shapes files excluded), sorted by name.
    pub fn list_maps(&self) -> Vec<Value> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(self.root.join("maps")) else { return out };
        let mut files: Vec<String> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".json") && !n.ends_with(".shapes.json"))
            .collect();
        files.sort();
        for f in files {
            let rel = format!("maps/{f}");
            match Map::load(&self.root.join(&rel)) {
                Ok(m) => {
                    let shapes = self.root.join(format!("maps/{}.shapes.json", m.def.id)).exists();
                    out.push(json!({"file": rel, "id": m.def.id, "name": m.def.name, "territories": m.num_territories(),
                        "regions": m.num_regions(), "naval": m.has_seas(), "shapes": shapes, "scenarios": scenarios_info(&m)}));
                }
                Err(e) => eprintln!("[play] skipping {rel}: {e}"),
            }
        }
        out
    }

    fn new_log_path(&self) -> PathBuf {
        let ts = timestamp();
        let mut p = self.runs_dir.join(format!("{ts}.jsonl"));
        let mut k = 2;
        while p.exists() {
            p = self.runs_dir.join(format!("{ts}-{k}.jsonl"));
            k += 1;
        }
        p
    }

    fn session_info(s: &Session) -> Value {
        let seats: Vec<Value> = s
            .names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let mut v = json!({"seat": i, "name": n, "human": s.human_seats.contains(&(i as PlayerId))});
                // Scenario seats: the nation, with its difficulty label and blurb.
                if let (Some(o), Some(Value::Object(nat))) = (v.as_object_mut(), s.nations.get(i)) {
                    o.extend(nat.clone());
                }
                v
            })
            .collect();
        json!({"session": s.id, "seats": seats, "map_file": s.map_file, "log_file": s.log_file})
    }

    fn merge(mut a: Value, b: Value) -> Value {
        if let (Some(ao), Value::Object(bo)) = (a.as_object_mut(), b) {
            ao.extend(bo);
        }
        a
    }

    pub fn handle_api(&self, method: &str, path: &str, query: &HashMap<String, String>, body: &[u8]) -> Reply {
        let json_body = || -> Result<Value, Reply> {
            serde_json::from_slice::<Value>(body).map_err(|e| bad(400, format!("invalid JSON body: {e}")))
        };
        let session_of = |v: &Value| -> Result<Arc<Session>, Reply> {
            let id = v["session"].as_str().map(str::to_string).or_else(|| query.get("session").cloned()).unwrap_or_default();
            self.session(&id).ok_or_else(|| bad(404, format!("no session '{id}' (the server may have restarted)")))
        };
        let result: Result<Reply, Reply> = (|| match (method, path) {
            ("GET", "/api/options") => Ok(ok(json!({
                "maps": self.list_maps(),
                "agent_kinds": ai::AGENT_KINDS,
                "default_rules": RulesConfig::standard(),
                "personalities": ai::attitudes::PERSONALITIES,
                "difficulties": ["off", "easy", "normal", "hard", "expert"],
            }))),
            ("POST", "/api/validate") => {
                let v = json_body()?;
                let spec = v["spec"].as_str().unwrap_or("");
                Ok(match build_ai(spec) {
                    Ok((a, label)) => ok(json!({"ok": true, "label": label, "kind": a.kind(), "config": a.config()})),
                    Err(e) => ok(json!({"ok": false, "error": e})),
                })
            }
            ("POST", "/api/validate_rules") => {
                let v = json_body()?;
                Ok(match parse_rules(v.get("rules")) {
                    Ok(r) => ok(json!({"ok": true, "rules": r})),
                    Err(e) => ok(json!({"ok": false, "error": e})),
                })
            }
            ("POST", "/api/new") => {
                let v = json_body()?;
                let req: NewGame = serde_json::from_value(v).map_err(|e| bad(400, format!("bad request: {e}")))?;
                // The web page is frozen at the classic and naval rules (docs/godot-plan.md,
                // section 6): the Napoleonic rules are played in the Godot client.
                if parse_rules(req.rules.as_ref()).is_ok_and(|r| r.marshals.enabled) {
                    return Ok(Reply {
                        status: 422,
                        body: json!({"error": "the Napoleonic rules are played in the Godot client (godot/README.md)", "field": "rules"}),
                    });
                }
                let id = format!("{}-{}", timestamp(), self.counter.fetch_add(1, Ordering::Relaxed));
                let log = self.new_log_path();
                let s = match Session::start(id, &self.root, &req, Some(log)) {
                    Ok(s) => Arc::new(s),
                    Err(e) => return Ok(Reply { status: 422, body: json!({"error": e.message, "field": e.field}) }),
                };
                {
                    let mut all = self.sessions.lock().unwrap();
                    all.push(s.clone());
                    while all.len() > MAX_SESSIONS {
                        all.remove(0);
                    }
                }
                let snap = s.snapshot(0, Some(self.wait));
                Ok(ok(Self::merge(Self::session_info(&s), snap.to_json())))
            }
            ("POST", "/api/action") => {
                let v = json_body()?;
                let s = session_of(&v)?;
                let since = v["since"].as_u64().unwrap_or(0) as usize;
                let action: Action = serde_json::from_value(v["action"].clone())
                    .map_err(|e| bad(400, format!("bad action {}: {e}", v["action"])))?;
                let seat = v["seat"].as_u64().map(|x| x as PlayerId);
                let pid = v["prompt_id"].as_u64();
                match s.submit(action, seat, pid) {
                    Ok(()) => Ok(ok(Self::merge(json!({"accepted": true}), s.snapshot(since, Some(self.wait)).to_json()))),
                    Err(e) => Ok(ok(Self::merge(json!({"accepted": false, "rejected": e}), s.snapshot(since, None).to_json()))),
                }
            }
            ("GET", "/api/state") => {
                let s = session_of(&Value::Null)?;
                let since = query.get("since").and_then(|x| x.parse().ok()).unwrap_or(0);
                let wait = query.get("wait").is_some_and(|w| w != "0").then_some(self.wait);
                Ok(ok(Self::merge(Self::session_info(&s), s.snapshot(since, wait).to_json())))
            }
            ("POST", "/api/abandon") => {
                let v = json_body()?;
                let id = v["session"].as_str().unwrap_or("").to_string();
                self.sessions.lock().unwrap().retain(|s| s.id != id);
                Ok(ok(json!({"ok": true})))
            }
            _ => Err(bad(404, format!("no API endpoint {method} {path}"))),
        })();
        result.unwrap_or_else(|e| e)
    }
}

/// Find the repository root: the nearest ancestor of `start` with `maps/` and `viewer/`.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    start.ancestors().find(|d| d.join("maps").is_dir() && d.join("viewer").is_dir()).map(Path::to_path_buf)
}
