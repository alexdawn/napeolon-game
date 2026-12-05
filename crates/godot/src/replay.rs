//! Game log replay (`docs/log-format.md`), independent of Godot: the model behind `ReplayLog`.
//!
//! The board is rebuilt by applying each action's logged **events** in order, starting from the
//! `setup` line, and is checked against every `turn_end` line (the per-seat territory, army and
//! card counts). Events, not re-simulation: a replay needs neither the rules nor the RNG seed,
//! which is the shape live play needs too (a client applies the redacted events it is sent and
//! never sees the seed; `docs/godot-plan.md`, "Keeping network multiplayer possible").
//! [`resimulate`] re-runs a log through the engine with the seed instead; it exists for tests
//! and the reference tool (`replay_ref`), never for the client.
//!
//! Positions: `0` is the state at `setup`; position `k` (1..=steps) is the state after the
//! `k`-th action line. A checkpoint is kept every [`CHECKPOINT`] positions, so any position is
//! at most `CHECKPOINT - 1` actions away.
//!
//! Event kinds this engine version doesn't know (logs from other branches) are skipped for the
//! board, with a warning, and still shown in the log text.

use engine::{Event, GameState, Map, RngDice, RulesConfig};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const CHECKPOINT: usize = 32;
const MAX_WARNINGS: usize = 20;

#[derive(Clone, Debug)]
pub struct PlayerInfo {
    pub seat: u8,
    /// The log's seat name, e.g. `greedy:personality=vengeful#1`.
    pub name: String,
    pub agent: String,
    /// The agent's config as logged (`{}` when absent).
    pub config: Value,
    pub minor: bool,
    /// The attitude personality's name (`config.attitude.personality.name`), if any.
    pub personality: String,
    /// The attitude difficulty toward humans (`config.attitude.difficulty`), if any.
    pub difficulty: String,
    /// Friendly label for the players table: "France (vengeful)", "Player 2 — greedy (vengeful)".
    pub label: String,
    /// Short name for the action text: "France", "Player 2 (greedy)", or a human's name.
    pub short: String,
}

impl PlayerInfo {
    /// The full agent spec for a tooltip: the seat name, agent and config JSON.
    pub fn spec(&self) -> String {
        let cfg = if self.config.as_object().is_some_and(|o| !o.is_empty()) {
            format!("\n{}", serde_json::to_string_pretty(&self.config).unwrap_or_default())
        } else {
            String::new()
        };
        format!("{} (agent {}){cfg}", self.name, if self.agent.is_empty() { "?" } else { &self.agent })
    }

    /// Fill `label` and `short` from the agent, its attitude and the scenario nation (if any).
    fn name_it(&mut self, nation: Option<&Nation>) {
        let att = self.config.get("attitude");
        self.personality = att
            .and_then(|a| a.get("personality"))
            .and_then(|p| p.get("name").and_then(Value::as_str).or(p.as_str()))
            .unwrap_or("")
            .to_string();
        self.difficulty = att.and_then(|a| a.get("difficulty")).and_then(Value::as_str).unwrap_or("").to_string();
        let human = self.agent == "human";
        let human_name = self.config.get("name").and_then(Value::as_str).filter(|n| !n.is_empty());
        let trait_ = if !self.personality.is_empty() {
            self.personality.clone()
        } else if !self.difficulty.is_empty() {
            self.difficulty.clone()
        } else {
            String::new()
        };
        let agent = if self.agent.is_empty() { "?".to_string() } else { self.agent.clone() };
        match nation.filter(|n| !n.name.is_empty()) {
            Some(n) => {
                self.short = n.name.clone();
                self.label = if human {
                    format!("{} ({})", n.name, human_name.unwrap_or("human"))
                } else if n.minor || self.minor {
                    format!("{} (minor)", n.name)
                } else if !trait_.is_empty() {
                    format!("{} ({trait_})", n.name)
                } else {
                    n.name.clone()
                };
            }
            None => {
                let p = format!("Player {}", self.seat as u32 + 1);
                if human {
                    let h = human_name.unwrap_or("human").to_string();
                    self.short = h.clone();
                    self.label = format!("{p} — {h}");
                } else {
                    self.short = format!("{p} ({agent})");
                    self.label =
                        if trait_.is_empty() { format!("{p} — {agent}") } else { format!("{p} — {agent} ({trait_})") };
                }
            }
        }
    }
}

/// A scenario nation (Europe logs' `setup.nations`): name and CSS colour per seat.
#[derive(Clone, Debug)]
pub struct Nation {
    pub name: String,
    pub colour: String,
    pub minor: bool,
}

#[derive(Clone, Debug)]
pub struct ShipState {
    pub id: u32,
    pub owner: u8,
    pub kind: String,
    pub zone: u16,
    pub cargo: u32,
    /// Phase 4: the ship's group, and the marshal whose army it carries.
    pub group: u32,
    pub marshal: Option<u32>,
}

/// The board at one position. Unit types (`cavalry`, `artillery`) are empty without them;
/// infantry is `armies - cavalry - artillery`. Marshals are the log's snapshot objects (setup
/// and `turn_end`), with `territory` and `units` followed through the events in between.
#[derive(Clone, Debug)]
pub struct Board {
    pub owner: Vec<u8>,
    pub armies: Vec<u32>,
    pub cavalry: Vec<u32>,
    pub artillery: Vec<u32>,
    pub ships: Vec<ShipState>,
    pub marshals: Vec<Value>,
    pub cards: Vec<u32>,
    pub alive: Vec<bool>,
    /// Scenario: seats whose reform took (`reformed` without `failed`).
    pub reformed: Vec<bool>,
    /// Scenario: trade income per seat at the start of its latest turn (`trade_income`).
    pub trade: Vec<u32>,
    /// Income per seat from the latest `turn_end` (empty before the first, or in old logs).
    pub income: Vec<u32>,
    /// Scaled province income: points carried per seat, from the latest `turn_end`.
    pub income_carry: Vec<u32>,
    pub current: u8,
    pub turn: u32,
    pub round: u32,
    pub game_over: bool,
    /// Treaties made so far (the starting ones, then accepted offers; broken ones removed;
    /// those past their last round stay, as in the header).
    pub treaties: Vec<Treaty>,
}

/// Per-seat totals, as `turn_end` writes them (armies include cargo aboard own ships).
#[derive(Clone, Debug, PartialEq)]
pub struct Totals {
    pub territories: Vec<u32>,
    pub armies: Vec<u32>,
    pub cards: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct TurnEnd {
    pub turn: u32,
    pub territories: Option<Vec<u32>>,
    pub armies: Option<Vec<u32>>,
    pub cards: Option<Vec<u32>>,
    pub marshals: Option<Vec<Value>>,
    pub income: Option<Vec<u32>>,
    pub income_carry: Option<Vec<u32>>,
    /// The optional `attitudes` block (`beta`, `p_win`, `incidents`), as logged.
    pub attitudes: Option<Value>,
}

/// One action line.
#[derive(Clone, Debug)]
pub struct Step {
    pub seq: u64,
    pub turn: u32,
    pub round: u32,
    pub player: u8,
    pub phase: String,
    pub action: Value,
    pub events: Vec<Value>,
    parsed: Vec<Option<Event>>,
    /// The decision's one-line summary, if the agent gave one.
    pub summary: String,
    /// The full decision trace as logged (`Value::Null` without one). For the viewer's
    /// decision panel only: a live client gets redacted lines, which carry just the summary.
    pub decision: Value,
    pub text: String,
    pub turn_end: Option<TurnEnd>,
    /// Territories whose owner or army count this action changed, sorted.
    pub changed: Vec<u16>,
    /// Playback pacing class, see [`pace_of`].
    pub pace: Pace,
}

/// How long playback holds an action (the durations are UI constants in `replay.gd`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// A marshal army fought (`army_battle`, or a battle from a marshal action).
    MarshalBattle,
    /// A territory changed owner (a conquering attack, march or landing).
    Conquest,
    /// A battle that took nothing (repelled attack, sea battle, failed landing).
    Battle,
    /// Any other movement: occupy, fortify, marches, ship moves, loading.
    Move,
    /// Everything else: placements, card trades, builds, ends of turn.
    Other,
}

impl Pace {
    pub fn name(self) -> &'static str {
        match self {
            Pace::MarshalBattle => "marshal_battle",
            Pace::Conquest => "conquest",
            Pace::Battle => "battle",
            Pace::Move => "move",
            Pace::Other => "other",
        }
    }
}

/// The pacing class of an action from its kind, its events and whether an owner changed.
pub fn pace_of(action: &Value, events: &[Value], owner_changed: bool) -> Pace {
    let kind = s(action, "kind");
    let has = |k: &str| events.iter().any(|e| s(e, "kind") == k);
    let marshal_action = matches!(kind, "march_army" | "join_battle" | "continue_battle" | "retreat_battle");
    if has("army_battle") || (marshal_action && (has("battle") || has("army_losses"))) {
        Pace::MarshalBattle
    } else if owner_changed {
        Pace::Conquest
    } else if has("battle") || has("naval_battle") || has("landed") {
        Pace::Battle
    } else if ["moved", "army_moved", "ship_moved", "loaded", "unloaded", "army_joined"].iter().any(|k| has(k)) {
        Pace::Move
    } else {
        Pace::Other
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fortress {
    pub territory: u16,
    pub name: String,
    pub walls: u32,
    /// The walls count only while the territory's home nation holds it.
    pub home_only: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Treaty {
    pub players: [u8; 2],
    /// The last round the treaty holds.
    pub rounds: u32,
    pub name: String,
    /// "peace" (the starting treaties), "access" or "trade" (diplomacy round).
    pub kind: String,
}

pub struct Replay {
    pub version: u32,
    pub ruleset: String,
    pub map_id: String,
    pub map_file: String,
    /// The map the log was resolved against (filesystem path).
    pub map_path: PathBuf,
    pub map: Arc<Map>,
    pub players: Vec<PlayerInfo>,
    pub nations: Vec<Nation>,
    /// `header.rules` as written (rules carry no seed; the seed is not kept at all).
    pub rules: Value,
    pub marshal_names: Vec<String>,
    /// Scenario setups: `setup.scenario.name`, the victory cities `(territory, city)` (1 VP
    /// each), the sudden-death threshold (0: none) and the trade zones `(zone, amount)`.
    pub scenario_name: String,
    pub victory_cities: Vec<(u16, String)>,
    pub victory_vp: u32,
    pub trade_zones: Vec<(u16, u32)>,
    /// Balance-round rules (`docs/europe.md`, "Balance round"), from the setup line: fortress
    /// walls (`scenario_rules.fortresses`), treaties (`nations.treaties`, named from the map's
    /// scenario), scaled province income (`income_scale` above 1: points per territory and
    /// per home province held). Empty / 0 when off.
    pub fortresses: Vec<Fortress>,
    pub treaties: Vec<Treaty>,
    pub income_scale: u32,
    pub home_points: u32,
    pub province_points: Vec<u32>,
    /// Per territory: the seat it belongs to at the start (its home nation in a scenario).
    pub home_of: Vec<u8>,
    pub steps: Vec<Step>,
    pub result: Option<Value>,
    pub warnings: Vec<String>,
    /// `turn_end` lines checked against the rebuilt board, and how many disagreed.
    pub turn_ends_checked: usize,
    pub turn_ends_mismatched: usize,
    /// The header has a seed (the seed itself is not kept): a retry can re-simulate the log.
    pub has_seed: bool,
    checkpoints: Vec<Board>,
    /// Event kinds this engine doesn't know (reported by `finish`).
    unknown: BTreeSet<String>,
    /// The board after the last line pushed.
    cur: Board,
    finished: bool,
}

fn u(v: &Value, k: &str) -> Option<u64> {
    v.get(k).and_then(Value::as_u64)
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn vec_u32(v: &Value, k: &str) -> Option<Vec<u32>> {
    v.get(k)?.as_array()?.iter().map(|x| x.as_u64().map(|n| n as u32)).collect()
}

/// Find the map a log names: `map_file` as given (absolute or relative to the current
/// directory), under `root`, or under any ancestor of the log's directory (logs live in the
/// repository, whose root `map_file` is relative to).
pub fn resolve_map(map_file: &str, log_path: &Path, root: Option<&Path>) -> Option<PathBuf> {
    let rel = Path::new(map_file);
    if rel.is_absolute() {
        return rel.is_file().then(|| rel.to_path_buf());
    }
    let mut tries: Vec<PathBuf> = Vec::new();
    if let Some(r) = root {
        tries.push(r.join(rel));
    }
    let log_dir = std::fs::canonicalize(log_path).ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let mut d = log_dir.as_deref();
    while let Some(dir) = d {
        tries.push(dir.join(rel));
        d = dir.parent();
    }
    tries.push(rel.to_path_buf());
    tries.into_iter().find(|p| p.is_file())
}

impl Board {
    fn from_setup(setup: &Value, n: usize, np: usize, warn: &mut Vec<String>) -> Result<Board, String> {
        let owner: Vec<u8> = vec_u32(setup, "owner").ok_or("setup without owner")?.into_iter().map(|x| x as u8).collect();
        let armies = vec_u32(setup, "armies").ok_or("setup without armies")?;
        if owner.len() != n || armies.len() != n {
            return Err(format!("setup has {} territories, the map {n}", owner.len()));
        }
        if let Some(&o) = owner.iter().find(|&&o| o as usize >= np) {
            return Err(format!("setup owner {o} is not a seat (players: {np})"));
        }
        let typed = setup.get("cavalry").is_some();
        let cavalry = if typed { vec_u32(setup, "cavalry").unwrap_or_else(|| vec![0; n]) } else { Vec::new() };
        let artillery = if typed { vec_u32(setup, "artillery").unwrap_or_else(|| vec![0; n]) } else { Vec::new() };
        let mut ships = Vec::new();
        for sh in setup.get("ships").and_then(Value::as_array).into_iter().flatten() {
            ships.push(ShipState {
                id: u(sh, "id").unwrap_or(0) as u32,
                owner: u(sh, "owner").unwrap_or(0) as u8,
                kind: if s(sh, "kind") == "fleet" { "fleet".into() } else { "transport".into() },
                zone: u(sh, "zone").unwrap_or(0) as u16,
                cargo: u(sh, "cargo").unwrap_or(0) as u32,
                group: u(sh, "group").or(u(sh, "id")).unwrap_or(0) as u32,
                marshal: u(sh, "marshal").map(|m| m as u32),
            });
        }
        let marshals = setup.get("marshals").and_then(Value::as_array).cloned().unwrap_or_default();
        if typed && (vec_u32(setup, "cavalry").map_or(0, |v| v.len()) != n) {
            warn.push("setup cavalry/artillery arrays have the wrong length".into());
        }
        Ok(Board {
            owner,
            armies,
            cavalry,
            artillery,
            ships,
            marshals,
            cards: vec![0; np],
            alive: vec![true; np],
            reformed: vec![false; np],
            trade: vec![0; np],
            income: Vec::new(),
            income_carry: Vec::new(),
            current: u(setup, "current").unwrap_or(0) as u8,
            turn: 1,
            round: 1,
            game_over: false,
            treaties: Vec::new(),
        })
    }

    pub fn totals(&self) -> Totals {
        let np = self.alive.len();
        let mut territories = vec![0; np];
        let mut armies = vec![0; np];
        for (t, &o) in self.owner.iter().enumerate() {
            if (o as usize) < np {
                territories[o as usize] += 1;
                armies[o as usize] += self.armies[t];
            }
        }
        for sh in &self.ships {
            if (sh.owner as usize) < np {
                armies[sh.owner as usize] += sh.cargo;
            }
        }
        Totals { territories, armies, cards: self.cards.clone() }
    }

    fn marshal_mut(&mut self, id: u8) -> Option<&mut Value> {
        self.marshals.iter_mut().find(|m| u(m, "id") == Some(id as u64))
    }

    /// Apply one event (`docs/log-format.md`, "To rebuild the board"). Out-of-range ids and
    /// counts that would go negative are clamped rather than panicking (a divergent log is
    /// then reported by the next `turn_end` check).
    fn apply(&mut self, e: &Event) {
        let n = self.owner.len();
        let np = self.alive.len();
        let ok = |t: u16| (t as usize) < n;
        let sub = |a: &mut u32, b: u32| *a = a.saturating_sub(b);
        // Unit types first (the typed part of an event; infantry is the rest of the totals).
        if !self.cavalry.is_empty() {
            let mut change = |t: u16, k: &engine::Kinds, sign: i64| {
                if (t as usize) < self.cavalry.len() {
                    let t = t as usize;
                    self.cavalry[t] = (self.cavalry[t] as i64 + sign * k[1] as i64).max(0) as u32;
                    self.artillery[t] = (self.artillery[t] as i64 + sign * k[2] as i64).max(0) as u32;
                }
            };
            match e {
                Event::Placed { territory, count, unit: Some(un), .. } => {
                    let mut k = [0; 3];
                    k[un.index()] = *count;
                    change(*territory, &k, 1);
                }
                Event::Battle { from, to, by_unit: Some(b), landing, .. } => {
                    if !landing {
                        change(*from, &b.attacker, -1);
                    }
                    change(*to, &b.defender, -1);
                }
                Event::Unloaded { to, units: Some(k), .. } => change(*to, k, 1),
                Event::Moved { from, to, units: Some(k), .. } | Event::ArmyMoved { from, to, units: Some(k), .. } => {
                    change(*from, k, -1);
                    change(*to, k, 1);
                }
                Event::ArmyLosses { territory, by_unit: Some(k), .. }
                | Event::Pursuit { territory, by_unit: Some(k), .. }
                | Event::Attrition { territory, by_unit: Some(k), .. }
                | Event::Uprising { territory, by_unit: Some(k), .. } => change(*territory, k, -1),
                // Logs from 2026-11-28 on say which types boarded.
                Event::Loaded { from, units: Some(k), .. } => change(*from, k, -1),
                Event::ArmyExpelled { from, to, units: Some(k), .. } => {
                    change(*from, k, -1);
                    if let Some(t) = to {
                        change(*t, k, 1);
                    }
                }
                Event::StayedRegardless { territory, attacker_losses, defender_losses, .. } => {
                    change(*territory, attacker_losses, -1);
                    change(*territory, defender_losses, -1);
                }
                _ => {}
            }
        }
        match e {
            Event::Placed { territory, count, .. } if ok(*territory) => self.armies[*territory as usize] += count,
            Event::Battle { from, to, attacker_losses, defender_losses, landing, .. } if ok(*from) && ok(*to) => {
                if !landing {
                    sub(&mut self.armies[*from as usize], *attacker_losses);
                }
                sub(&mut self.armies[*to as usize], *defender_losses);
            }
            Event::Conquered { player, to, .. } if ok(*to) => self.owner[*to as usize] = *player,
            Event::Moved { from, to, count, .. } if ok(*from) && ok(*to) => {
                sub(&mut self.armies[*from as usize], *count);
                self.armies[*to as usize] += count;
            }
            Event::ArmyMoved { marshal, from, to, count, .. } if ok(*from) && ok(*to) => {
                sub(&mut self.armies[*from as usize], *count);
                self.armies[*to as usize] += count;
                if let Some(m) = self.marshal_mut(*marshal) {
                    m["territory"] = Value::from(*to);
                }
            }
            Event::ArmyLosses { territory, count, .. }
            | Event::Pursuit { territory, count, .. }
            | Event::Attrition { territory, count, .. }
                if ok(*territory) =>
            {
                sub(&mut self.armies[*territory as usize], *count)
            }
            Event::MarshalLost { marshal, .. } => {
                if let Some(m) = self.marshal_mut(*marshal) {
                    m["territory"] = Value::Null;
                    m["units"] = Value::from(0);
                }
            }
            Event::ArmySize { marshal, units, kinds, .. } => {
                if let Some(m) = self.marshal_mut(*marshal) {
                    m["units"] = Value::from(*units);
                    if let Some(k) = kinds {
                        if m.get("cavalry").is_some() {
                            m["cavalry"] = Value::from(k[1]);
                            m["artillery"] = Value::from(k[2]);
                        }
                    }
                }
            }
            Event::MarshalPlaced { marshal, territory, units, .. } => {
                if let Some(m) = self.marshal_mut(*marshal) {
                    m["territory"] = Value::from(*territory);
                    m["units"] = Value::from(*units);
                }
            }
            Event::CardsTraded { player, cards, .. } if (*player as usize) < np => {
                sub(&mut self.cards[*player as usize], cards.len() as u32)
            }
            Event::CardDrawn { player, .. } if (*player as usize) < np => self.cards[*player as usize] += 1,
            Event::Eliminated { player, by, .. } if (*player as usize) < np && (*by as usize) < np => {
                self.alive[*player as usize] = false;
                let c = std::mem::take(&mut self.cards[*player as usize]);
                self.cards[*by as usize] += c;
            }
            Event::Reformed { player, failed: false, reform: None | Some(engine::politics::ReformKind::Standard), .. } if (*player as usize) < np => {
                self.reformed[*player as usize] = true
            }
            // Domestic unrest and uprisings: a territory changes hands to a rebel seat (all
            // infantry), or the garrison is worn down; liberation hands it to the sympathy nation.
            Event::Revolt { rebels, territory, armies, .. } | Event::Uprising { rebels, territory, armies, taken: true, .. }
                if ok(*territory) =>
            {
                self.owner[*territory as usize] = *rebels;
                self.armies[*territory as usize] = *armies;
                if (*rebels as usize) < np {
                    self.alive[*rebels as usize] = true;
                }
                if !self.cavalry.is_empty() {
                    self.cavalry[*territory as usize] = 0;
                    self.artillery[*territory as usize] = 0;
                }
            }
            Event::Uprising { territory, losses, taken: false, .. } if ok(*territory) => sub(&mut self.armies[*territory as usize], *losses),
            Event::Liberated { player, territory, joined, .. } if ok(*territory) => {
                self.owner[*territory as usize] = *player;
                self.armies[*territory as usize] = *joined;
                if !self.cavalry.is_empty() {
                    self.cavalry[*territory as usize] = 0;
                    self.artillery[*territory as usize] = 0;
                }
            }
            Event::TradeIncome { player, amount, .. } if (*player as usize) < np => self.trade[*player as usize] += amount,
            Event::TurnStarted { player, turn, round, .. } => {
                if (*player as usize) < np {
                    self.trade[*player as usize] = 0;
                }
                self.current = *player;
                self.turn = *turn;
                self.round = *round;
            }
            Event::GameOver { .. } => self.game_over = true,
            Event::OfferAnswered { player, from, deal, accepted: true, until, .. } => self.treaties.push(Treaty {
                players: [*from, *player],
                rounds: *until,
                name: String::new(),
                kind: serde_json::to_value(deal).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default(),
            }),
            Event::TreatyBroken { player, with, .. } => {
                let r = self.round.max(1);
                self.treaties.retain(|t| !(t.rounds >= r && t.players.contains(player) && t.players.contains(with)));
            }
            Event::ShipBuilt { player, ship, ship_kind, zone } => self.ships.push(ShipState {
                id: *ship,
                owner: *player,
                kind: if matches!(ship_kind, engine::ShipKind::Fleet) { "fleet".into() } else { "transport".into() },
                zone: *zone,
                cargo: 0,
                group: *ship,
                marshal: None,
            }),
            Event::Loaded { ship, from, count, units, .. } if ok(*from) => {
                sub(&mut self.armies[*from as usize], *count);
                if units.is_none() {
                    self.fix_kinds(*from);
                }
                if let Some(sh) = self.ships.iter_mut().find(|x| x.id == *ship) {
                    sh.cargo += count;
                }
            }
            Event::ShipMoved { ship, to, .. } => {
                if let Some(sh) = self.ships.iter_mut().find(|x| x.id == *ship) {
                    sh.zone = *to;
                }
            }
            Event::ShipSunk { ship, .. } => self.ships.retain(|x| x.id != *ship),
            Event::Unloaded { ship, to, count, .. } if ok(*to) => {
                if let Some(sh) = self.ships.iter_mut().find(|x| x.id == *ship) {
                    sh.cargo = sh.cargo.saturating_sub(*count);
                }
                self.armies[*to as usize] += count;
            }
            // Naval play under the Napoleonic rules (phase 4).
            Event::CargoChanged { ship, count, .. } => {
                if let Some(sh) = self.ships.iter_mut().find(|x| x.id == *ship) {
                    sh.cargo = *count;
                }
            }
            Event::LandingStarted { ships, .. } => {
                for sh in self.ships.iter_mut().filter(|x| ships.contains(&x.id)) {
                    sh.cargo = 0;
                    sh.marshal = None;
                }
            }
            Event::ShipGrouped { ship, group, .. } => {
                if let Some(sh) = self.ships.iter_mut().find(|x| x.id == *ship) {
                    sh.group = *group;
                }
            }
            Event::LandingEnded { to, conquered: true, landed, units, .. } if ok(*to) => {
                self.armies[*to as usize] = *landed;
                if let (Some(k), false) = (units, self.cavalry.is_empty()) {
                    self.cavalry[*to as usize] = k[1];
                    self.artillery[*to as usize] = k[2];
                }
            }
            Event::Embarked { marshal, count, ships, .. } => {
                for sh in self.ships.iter_mut().filter(|x| ships.contains(&x.id)) {
                    sh.marshal = Some(*marshal as u32);
                }
                if let Some(m) = self.marshal_mut(*marshal) {
                    m["territory"] = Value::Null;
                    m["aboard"] = Value::from(true);
                    m["units"] = Value::from(*count);
                }
            }
            Event::ArmyLanded { marshal, to, count, units, .. } => {
                for sh in self.ships.iter_mut().filter(|x| x.marshal == Some(*marshal as u32)) {
                    sh.marshal = None;
                }
                if let Some(m) = self.marshal_mut(*marshal) {
                    m["territory"] = Value::from(*to);
                    m["aboard"] = Value::from(false);
                    m["units"] = Value::from(*count);
                    if let Some(k) = units {
                        if m.get("cavalry").is_some() {
                            m["cavalry"] = Value::from(k[1]);
                            m["artillery"] = Value::from(k[2]);
                        }
                    }
                }
            }
            // Rules round 3: a guest staying regardless fights for its territory to the end.
            Event::StayedRegardless { player, marshal, territory, attacker_losses, defender_losses, won, .. } if ok(*territory) => {
                let (al, dl) = (engine::units::total(attacker_losses), engine::units::total(defender_losses));
                sub(&mut self.armies[*territory as usize], al + dl);
                if *won {
                    self.owner[*territory as usize] = *player;
                }
                if let Some(m) = self.marshal_mut(*marshal) {
                    let left = m.get("units").and_then(Value::as_u64).unwrap_or(0).saturating_sub(al as u64);
                    m["units"] = Value::from(left);
                }
            }
            // Standing access: a guest army sent home (or disbanded).
            Event::ArmyExpelled { marshal, from, to, count, .. } if ok(*from) => {
                sub(&mut self.armies[*from as usize], *count);
                match to {
                    Some(t) if ok(*t) => {
                        self.armies[*t as usize] += count;
                        if let Some(m) = self.marshal_mut(*marshal) {
                            m["territory"] = Value::from(*t);
                        }
                    }
                    _ => {
                        if let Some(m) = self.marshal_mut(*marshal) {
                            m["territory"] = Value::Null;
                            m["units"] = Value::from(0);
                        }
                    }
                }
            }
            Event::MarshalLostAtSea { marshal, .. } => {
                for sh in self.ships.iter_mut().filter(|x| x.marshal == Some(*marshal as u32)) {
                    sh.marshal = None;
                }
                if let Some(m) = self.marshal_mut(*marshal) {
                    m["territory"] = Value::Null;
                    m["aboard"] = Value::from(false);
                    m["units"] = Value::from(0);
                }
            }
            Event::Landed { player, ship, to, count, attacker_losses, defender_losses, conquered, .. } if ok(*to) => {
                if let Some(sh) = self.ships.iter_mut().find(|x| x.id == *ship) {
                    sh.cargo = 0;
                }
                sub(&mut self.armies[*to as usize], *defender_losses);
                if *conquered {
                    self.owner[*to as usize] = *player;
                    self.armies[*to as usize] = count.saturating_sub(*attacker_losses);
                }
            }
            _ => {}
        }
    }

    /// Apply one action's events and its `turn_end` snapshot.
    pub fn apply_step_pub(&mut self, st: &Step) {
        self.apply_step(st)
    }

    fn apply_step(&mut self, st: &Step) {
        for e in st.parsed.iter().flatten() {
            self.apply(e);
        }
        if let Some(te) = &st.turn_end {
            self.apply_turn_end(te);
        }
    }

    /// After an untyped removal (`loaded`: naval cargo is untyped), trim the garrison's
    /// cavalry and artillery to what is left, artillery first, as the engine's `fix_kinds`
    /// does. Armies' types come from the marshal snapshot objects.
    fn fix_kinds(&mut self, t: u16) {
        let ti = t as usize;
        if ti >= self.cavalry.len() {
            return;
        }
        let here = self.marshals.iter().filter(|m| m.get("territory").and_then(Value::as_u64) == Some(t as u64));
        let (units, ac, aa) = here.fold((0, 0, 0), |(n, c, a), m| {
            (n + u(m, "units").unwrap_or(0) as u32, c + u(m, "cavalry").unwrap_or(0) as u32, a + u(m, "artillery").unwrap_or(0) as u32)
        });
        let garrison = self.armies[ti].saturating_sub(units);
        while self.cavalry[ti].saturating_sub(ac) + self.artillery[ti].saturating_sub(aa) > garrison {
            if self.artillery[ti] > aa {
                self.artillery[ti] -= 1;
            } else if self.cavalry[ti] > ac {
                self.cavalry[ti] -= 1;
            } else {
                break;
            }
        }
    }

    /// The snapshot parts of a `turn_end` line: marshals and income.
    fn apply_turn_end(&mut self, te: &TurnEnd) {
        if let Some(m) = &te.marshals {
            self.marshals = m.clone();
        }
        if let Some(i) = &te.income {
            self.income = i.clone();
        }
        if let Some(c) = &te.income_carry {
            self.income_carry = c.clone();
        }
    }

    /// Each marshal's territory, by marshal id (-1 while lost), as [`Snapshot::marshals`].
    pub fn marshal_territories(&self) -> Vec<i32> {
        let mut m: Vec<(u64, i32)> = self
            .marshals
            .iter()
            .map(|m| (u(m, "id").unwrap_or(0), m.get("territory").and_then(Value::as_i64).map_or(-1, |t| t as i32)))
            .collect();
        m.sort();
        m.into_iter().map(|x| x.1).collect()
    }

    /// Victory points per seat: victory cities owned (1 VP each).
    pub fn vp(&self, cities: &[(u16, String)]) -> Vec<u32> {
        let mut out = vec![0; self.alive.len()];
        for (t, _) in cities {
            if let Some(&o) = self.owner.get(*t as usize) {
                if let Some(x) = out.get_mut(o as usize) {
                    *x += 1;
                }
            }
        }
        out
    }
}

impl Replay {
    /// Read a log file (`.jsonl` or gzipped) and resolve its map (see [`resolve_map`]; an
    /// explicit `map_path` wins).
    pub fn open(log_path: &Path, map_path: Option<&Path>, root: Option<&Path>) -> Result<Replay, String> {
        let text = arena::read_log(log_path).map_err(|e| format!("{}: {e}", log_path.display()))?;
        let header = first_line(&text)?;
        let map_file = s(&header, "map_file").to_string();
        let map_path = match map_path {
            Some(p) => p.to_path_buf(),
            None => resolve_map(&map_file, log_path, root)
                .ok_or_else(|| format!("map {map_file:?} not found (looked near the log and under the root)"))?,
        };
        Replay::parse(&text, &map_path)
    }

    pub fn parse(text: &str, map_path: &Path) -> Result<Replay, String> {
        let map = Arc::new(Map::load(map_path).map_err(|e| format!("{}: {e}", map_path.display()))?);
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let parse = |l: &str| serde_json::from_str::<Value>(l).map_err(|e| format!("bad JSON line: {e}"));
        let header = parse(lines.next().ok_or("empty log")?)?;
        let setup = parse(lines.next().ok_or("no setup line")?)?;
        let mut r = Replay::begin(&header, &setup, map, map_path)?;
        for (lineno, l) in lines.enumerate() {
            match parse(l) {
                Ok(v) => r.push_line(&v, lineno + 3),
                Err(e) => r.warn(format!("line {}: {e}", lineno + 3)),
            }
        }
        r.finish();
        Ok(r)
    }

    /// Start a replay from a log's header and setup lines (no seed is needed or kept). Feed the
    /// following lines with [`Replay::push_line`]; live play does this as lines arrive.
    pub fn begin(header: &Value, setup: &Value, map: Arc<Map>, map_path: &Path) -> Result<Replay, String> {
        if s(header, "type") != "header" {
            return Err("the first line is not a header".into());
        }
        let mut players: Vec<PlayerInfo> = header
            .get("players")
            .and_then(Value::as_array)
            .ok_or("header without players")?
            .iter()
            .enumerate()
            .map(|(i, p)| PlayerInfo {
                seat: u(p, "seat").unwrap_or(i as u64) as u8,
                name: p.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("Seat {i}")),
                agent: s(p, "agent").to_string(),
                config: p.get("config").cloned().unwrap_or_else(|| Value::Object(Default::default())),
                minor: p.get("minor").and_then(Value::as_bool).unwrap_or(false),
                personality: String::new(),
                difficulty: String::new(),
                label: String::new(),
                short: String::new(),
            })
            .collect();
        let np = players.len();
        if np == 0 {
            return Err("header has no players".into());
        }
        let n = map.num_territories();
        let mut warnings = Vec::new();
        if s(header, "map_id") != map.def.id && !s(header, "map_id").is_empty() {
            warnings.push(format!("log map_id {:?} but the map is {:?}", s(header, "map_id"), map.def.id));
        }

        if s(setup, "type") != "setup" {
            return Err("the second line is not a setup".into());
        }
        let mut board = Board::from_setup(setup, n, np, &mut warnings)?;
        let nations: Vec<Nation> = setup
            .get("nations")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|x| Nation {
                        name: s(x, "name").to_string(),
                        colour: s(x, "colour").to_string(),
                        minor: x.get("minor").and_then(Value::as_bool).unwrap_or(false),
                    })
                    .collect()
            })
            .unwrap_or_default();
        for p in &mut players {
            p.name_it(nations.get(p.seat as usize));
        }
        let pairs = |k: &str, a: &str, b: &str| -> Vec<(u64, Value)> {
            setup
                .get(k)
                .and_then(Value::as_array)
                .map(|xs| xs.iter().filter_map(|x| Some((u(x, a)?, x.get(b)?.clone()))).collect())
                .unwrap_or_default()
        };
        let victory_cities: Vec<(u16, String)> = pairs("victory_cities", "territory", "city")
            .into_iter()
            .filter(|(t, _)| (*t as usize) < n)
            .map(|(t, c)| (t as u16, c.as_str().unwrap_or("").to_string()))
            .collect();
        let trade_zones: Vec<(u16, u32)> =
            pairs("trade_zones", "zone", "amount").into_iter().map(|(z, a)| (z as u16, a.as_u64().unwrap_or(0) as u32)).collect();
        let scenario_name = setup.get("scenario").map(|x| s(x, "name").to_string()).unwrap_or_default();
        let fortresses: Vec<Fortress> = setup
            .get("fortresses")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|f| {
                Some(Fortress {
                    territory: u(f, "territory").filter(|&t| (t as usize) < n)? as u16,
                    name: s(f, "name").to_string(),
                    walls: u(f, "walls").unwrap_or(0) as u32,
                    home_only: f.get("home_only").and_then(Value::as_bool).unwrap_or(false),
                })
            })
            .collect();
        let nation_name = |p: u8| nations.get(p as usize).map(|x| x.name.as_str()).unwrap_or("");
        let treaties: Vec<Treaty> = setup
            .get("politics")
            .and_then(|x| x.get("treaties"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let ps = vec_u32(t, "players")?;
                let (a, b) = (*ps.first()? as u8, *ps.get(1)? as u8);
                let pair = [nation_name(a), nation_name(b)];
                // Logs carry no treaty names; the map's scenario has them.
                let name = map
                    .def
                    .scenarios
                    .values()
                    .filter_map(|sc| sc.politics.as_ref())
                    .flat_map(|pol| pol.treaties.iter())
                    .find(|d| {
                        (d.nations[0] == pair[0] && d.nations[1] == pair[1]) || (d.nations[0] == pair[1] && d.nations[1] == pair[0])
                    })
                    .map(|d| d.name.clone())
                    .unwrap_or_default();
                Some(Treaty { players: [a, b], rounds: u(t, "rounds").unwrap_or(0) as u32, name, kind: "peace".into() })
            })
            .collect();
        board.treaties = treaties.clone();
        let income_scale = u(setup, "income_scale").unwrap_or(0) as u32;
        let mut province_points = Vec::new();
        if income_scale > 1 {
            province_points = vec![setup.get("province_points_default").and_then(Value::as_u64).unwrap_or(1) as u32; n];
            for (t, pts) in pairs("province_points", "territory", "points") {
                if (t as usize) < n {
                    province_points[t as usize] = pts.as_u64().unwrap_or(0) as u32;
                }
            }
        }
        let home_of = board.owner.clone();
        let marshal_names = setup
            .get("marshal_names")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
            .unwrap_or_default();

        let r = Replay {
            version: u(header, "version").unwrap_or(1) as u32,
            ruleset: s(header, "ruleset").to_string(),
            map_id: s(header, "map_id").to_string(),
            map_file: s(header, "map_file").to_string(),
            map_path: map_path.to_path_buf(),
            map: map.clone(),
            players,
            nations,
            rules: header.get("rules").cloned().unwrap_or(Value::Null),
            marshal_names,
            scenario_name,
            victory_cities,
            victory_vp: u(setup, "victory_vp").unwrap_or(0) as u32,
            trade_zones,
            fortresses,
            treaties,
            income_scale,
            home_points: if income_scale > 1 { u(setup, "home_points").unwrap_or(0) as u32 } else { 0 },
            province_points,
            home_of,
            steps: Vec::new(),
            result: None,
            warnings,
            turn_ends_checked: 0,
            turn_ends_mismatched: 0,
            checkpoints: vec![board.clone()],
            has_seed: header.get("seed").is_some_and(|x| !x.is_null()),
            unknown: BTreeSet::new(),
            cur: board,
            finished: false,
        };
        Ok(r)
    }

    /// Apply one more log line (`action`, `turn_end` or `result`; others are ignored).
    /// `lineno` is only used in warnings.
    pub fn push_line(&mut self, v: &Value, lineno: usize) {
        let r = self;
        let n = r.map.num_territories();
        {
            match s(v, "type") {
                "action" => {
                    let events: Vec<Value> = v.get("events").and_then(Value::as_array).cloned().unwrap_or_default();
                    let mut unknown = BTreeSet::new();
                    let parsed: Vec<Option<Event>> = events
                        .iter()
                        .map(|e| {
                            // A redacted draw (live play: `card` is null) still counts a card.
                            if s(e, "kind") == "card_drawn" && e.get("card").is_none_or(Value::is_null) {
                                let card = engine::cards::Card { territory: None, kind: engine::cards::CardKind::Wild };
                                return u(e, "player").map(|p| Event::CardDrawn { player: p as u8, card });
                            }
                            serde_json::from_value::<Event>(e.clone())
                                .map_err(|_| unknown.insert(s(e, "kind").to_string()))
                                .ok()
                        })
                        .collect();
                    r.unknown.extend(unknown);
                    let summary = v
                        .get("decision")
                        .and_then(|d| d.get("summary"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let mut st = Step {
                        seq: u(&v, "seq").unwrap_or(r.steps.len() as u64),
                        turn: u(&v, "turn").unwrap_or(0) as u32,
                        round: u(&v, "round").unwrap_or(0) as u32,
                        player: u(&v, "player").unwrap_or(0) as u8,
                        phase: s(&v, "phase").to_string(),
                        action: v.get("action").cloned().unwrap_or(Value::Null),
                        events,
                        parsed,
                        summary,
                        decision: v.get("decision").cloned().unwrap_or(Value::Null),
                        text: String::new(),
                        turn_end: None,
                        changed: Vec::new(),
                        pace: Pace::Other,
                    };
                    st.text = crate::describe::describe(&st, r);
                    // Rookie marshals: later steps name the new commander.
                    for e in st.parsed.iter().flatten() {
                        if let Event::MarshalRookie { marshal, name, .. } = e {
                            let m = *marshal as usize;
                            if r.marshal_names.len() <= m {
                                r.marshal_names.resize(m + 1, String::new());
                            }
                            r.marshal_names[m] = name.clone();
                        }
                    }
                    let prev_round = r.steps.last().map_or(0, |x| x.round);
                    if st.round > prev_round && prev_round > 0 {
                        let ended: Vec<String> =
                            r.treaties_ended(prev_round, st.round).into_iter().map(|t| crate::describe::treaty_text(t, r)).collect();
                        if !ended.is_empty() {
                            let (head, rest) = st.text.split_once(" · ").unwrap_or(("", st.text.as_str()));
                            st.text = format!("{head} · ⚖ {} ended: {} · {rest}", if ended.len() == 1 { "Treaty" } else { "Treaties" }, ended.join(", "));
                        }
                    }
                    let before = (r.cur.owner.clone(), r.cur.armies.clone());
                    r.cur.apply_step(&st);
                    st.changed = (0..n)
                        .filter(|&t| before.0[t] != r.cur.owner[t] || before.1[t] != r.cur.armies[t])
                        .map(|t| t as u16)
                        .collect();
                    let owner_changed = st.changed.iter().any(|&t| before.0[t as usize] != r.cur.owner[t as usize]);
                    st.pace = pace_of(&st.action, &st.events, owner_changed);
                    r.steps.push(st);
                    if r.steps.len() % CHECKPOINT == 0 {
                        r.checkpoints.push(r.cur.clone());
                    }
                }
                "turn_end" => {
                    let te = TurnEnd {
                        turn: u(&v, "turn").unwrap_or(0) as u32,
                        territories: vec_u32(&v, "territories"),
                        armies: vec_u32(&v, "armies"),
                        cards: vec_u32(&v, "cards"),
                        marshals: v.get("marshals").and_then(Value::as_array).cloned(),
                        income: vec_u32(&v, "income"),
                        income_carry: vec_u32(&v, "income_carry"),
                        attitudes: v.get("attitudes").cloned(),
                    };
                    let Some(last) = r.steps.len().checked_sub(1) else {
                        r.warn("turn_end before any action".into());
                        return;
                    };
                    // The snapshot belongs to the action just applied (position `steps`).
                    r.cur.apply_turn_end(&te);
                    if r.steps.len() % CHECKPOINT == 0 {
                        *r.checkpoints.last_mut().unwrap() = r.cur.clone();
                    }
                    let tot = r.cur.totals();
                    r.turn_ends_checked += 1;
                    let bad = |want: &Option<Vec<u32>>, have: &Vec<u32>| want.as_ref().is_some_and(|w| w != have);
                    if bad(&te.territories, &tot.territories) || bad(&te.armies, &tot.armies) || bad(&te.cards, &tot.cards) {
                        r.turn_ends_mismatched += 1;
                        let msg = format!(
                            "turn {} (position {}): rebuilt board disagrees with turn_end (territories {:?} vs {:?}, armies {:?} vs {:?})",
                            te.turn,
                            r.steps.len(),
                            tot.territories,
                            te.territories.as_deref().unwrap_or(&[]),
                            tot.armies,
                            te.armies.as_deref().unwrap_or(&[])
                        );
                        r.warn(msg);
                    }
                    r.steps[last].turn_end = Some(te);
                }
                "result" => r.result = Some(v.clone()),
                "header" | "setup" => r.warn(format!("line {}: a second {} line", lineno, s(v, "type"))),
                _ => {}
            }
        }
    }

    /// End of the log: report unknown event kinds and a missing result line.
    pub fn finish(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        for k in std::mem::take(&mut self.unknown).into_iter().rev() {
            self.warnings.insert(0, format!("event kind {k:?} is not known to this engine version; ignored for the board"));
        }
        if self.result.is_none() {
            self.warn("no result line (unfinished game?)".into());
        }
    }

    fn warn(&mut self, m: String) {
        if self.warnings.len() < MAX_WARNINGS {
            self.warnings.push(m);
        } else if self.warnings.len() == MAX_WARNINGS {
            self.warnings.push("further warnings omitted".into());
        }
    }

    /// Number of positions minus one: positions are `0..=len()`.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn num_players(&self) -> usize {
        self.players.len()
    }

    /// The board at `pos` (clamped to `0..=len()`): the nearest checkpoint plus at most
    /// `CHECKPOINT - 1` actions.
    pub fn board_at(&self, pos: usize) -> Board {
        let pos = pos.min(self.steps.len());
        let k = pos / CHECKPOINT;
        let mut b = self.checkpoints[k].clone();
        for st in &self.steps[k * CHECKPOINT..pos] {
            b.apply_step(st);
        }
        b
    }

    /// Positions where a turn starts: `p` such that action `p + 1` is the first of its turn
    /// (setup placements, turn 0, count as one turn).
    pub fn turn_starts(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut last: Option<u32> = None;
        for (i, st) in self.steps.iter().enumerate() {
            if last != Some(st.turn) {
                out.push(i);
                last = Some(st.turn);
            }
        }
        out
    }

    /// The short name used in the action text ("France", "Player 2 (greedy)").
    /// Scaled province income: each seat's province points on board `b` (the points of the
    /// territories it holds plus `home_points` per home province held), before the carry.
    /// Empty without scaled income.
    pub fn seat_points(&self, b: &Board) -> Vec<u32> {
        if self.province_points.is_empty() {
            return Vec::new();
        }
        let mut out = vec![0; self.players.len()];
        for (t, &o) in b.owner.iter().enumerate() {
            if let Some(x) = out.get_mut(o as usize) {
                *x += self.province_points.get(t).copied().unwrap_or(0);
                if self.home_of.get(t) == Some(&o) {
                    *x += self.home_points;
                }
            }
        }
        out
    }

    /// Treaties that ended between rounds `prev` and `round` (held through a round in
    /// `prev..round`): the round after their last one has begun.
    pub fn treaties_ended(&self, prev: u32, round: u32) -> Vec<&Treaty> {
        self.treaties.iter().filter(|t| t.rounds >= prev && t.rounds < round).collect()
    }

    pub fn player_name(&self, p: u64) -> String {
        self.players.get(p as usize).map(|x| x.short.clone()).unwrap_or_else(|| format!("Seat {p}"))
    }
}

fn first_line(text: &str) -> Result<Value, String> {
    let l = text.lines().find(|l| !l.trim().is_empty()).ok_or("empty log")?;
    serde_json::from_str(l).map_err(|e| format!("bad header: {e}"))
}

/// Owners and armies per territory after each position, re-simulated by the engine from the
/// header's seed and rules (`GameState::apply` with `RngDice::for_game(seed)`), as
/// `arena::play_match` played it. For tests and the reference tool only: it needs the seed,
/// which a client must never see. Fails if an action is illegal or its events differ from the
/// logged ones.
pub fn resimulate(text: &str, map_path: &Path) -> Result<Vec<Snapshot>, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Value = serde_json::from_str(lines.next().ok_or("empty log")?).map_err(|e| e.to_string())?;
    let seed = u(&header, "seed").ok_or("no seed")?;
    let rules: RulesConfig = serde_json::from_value(header.get("rules").cloned().ok_or("no rules")?).map_err(|e| format!("rules: {e}"))?;
    let np = header.get("players").and_then(Value::as_array).ok_or("no players")?.len() as u8;
    let map = Arc::new(Map::load(map_path).map_err(|e| e.to_string())?);
    // A scenario log from before the scenario gained seats (e.g. the phase 5b rebel seats)
    // can't be re-simulated: say so instead of tripping the engine's seat check.
    if rules.setup == engine::rules::SetupMode::Scenario {
        let seats = map.scenario(rules.scenario.as_deref()).map(|sc| sc.seats());
        if seats != Some(np as usize) {
            return Err(format!("the scenario now has {seats:?} seats, the log {np}"));
        }
    }
    let mut state = GameState::new(map, Arc::new(rules), np, seed);
    let mut dice = RngDice::for_game(seed);
    let setup: Value = serde_json::from_str(lines.next().ok_or("no setup")?).map_err(|e| e.to_string())?;
    if vec_u32(&setup, "owner").map(|v| v.into_iter().map(|x| x as u8).collect::<Vec<_>>()) != Some(state.owner.clone())
        || vec_u32(&setup, "armies") != Some(state.armies.clone())
    {
        return Err("setup differs from the engine's deal".into());
    }
    let mut out = vec![Snapshot::of(&state)];
    let mut events = Vec::new();
    for l in lines {
        let v: Value = serde_json::from_str(l).map_err(|e| e.to_string())?;
        if s(&v, "type") != "action" {
            continue;
        }
        let a: engine::Action = serde_json::from_value(v["action"].clone()).map_err(|e| format!("action: {e}"))?;
        events.clear();
        state.apply(a, &mut dice, &mut events).map_err(|e| format!("seq {}: {e:?}", u(&v, "seq").unwrap_or(0)))?;
        let logged: Vec<Event> = serde_json::from_value(v["events"].clone()).map_err(|e| format!("events: {e}"))?;
        if logged != events {
            return Err(format!("seq {}: engine events differ from the log", u(&v, "seq").unwrap_or(0)));
        }
        out.push(Snapshot::of(&state));
    }
    Ok(out)
}

/// What the engine's state looks like at one position, for comparing with [`Board`]: owners,
/// armies, unit types (empty without them) and each marshal's territory by id (-1 while lost).
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub owner: Vec<u8>,
    pub armies: Vec<u32>,
    pub cavalry: Vec<u32>,
    pub artillery: Vec<u32>,
    pub marshals: Vec<i32>,
}

impl Snapshot {
    fn of(g: &GameState) -> Snapshot {
        let mut m: Vec<(u8, i32)> = g.marshals.iter().map(|m| (m.id, m.territory.map_or(-1, |t| t as i32))).collect();
        m.sort();
        Snapshot {
            owner: g.owner.clone(),
            armies: g.armies.clone(),
            cavalry: g.cavalry.clone(),
            artillery: g.artillery.clone(),
            marshals: m.into_iter().map(|x| x.1).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
    }

    fn samples() -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(root().join("viewer/samples"))
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| arena::is_log_file(p))
            .collect();
        v.sort();
        v
    }

    /// The event replay against the engine re-simulating the game from its seed, at every
    /// position (and the checkpointed `board_at` at many).
    fn assert_matches_engine(r: &Replay, sim: &[Snapshot], what: &str) {
        assert_eq!(sim.len(), r.len() + 1, "{what}");
        // Naval cargo is untyped (log-format.md), and which units the engine puts in an army
        // on `raise` is not logged, so unit types after a `loaded` event can drift.
        let loads = r.steps.iter().any(|st| st.events.iter().any(|e| s(e, "kind") == "loaded"));
        let mut b = r.board_at(0);
        for (pos, e) in sim.iter().enumerate() {
            if pos > 0 {
                b.apply_step(&r.steps[pos - 1]);
            }
            assert_eq!(b.owner, e.owner, "{what} owner at {pos}");
            assert_eq!(b.armies, e.armies, "{what} armies at {pos}");
            if !loads {
                assert_eq!(b.cavalry, e.cavalry, "{what} cavalry at {pos}");
                assert_eq!(b.artillery, e.artillery, "{what} artillery at {pos}");
            }
            assert_eq!(b.marshal_territories(), e.marshals, "{what} marshals at {pos}");
            if pos % 7 == 0 || pos == sim.len() - 1 {
                let c = r.board_at(pos);
                assert_eq!((&c.owner, &c.armies), (&e.owner, &e.armies), "{what} board_at({pos})");
                assert_eq!(c.marshal_territories(), e.marshals, "{what} board_at({pos}) marshals");
            }
        }
    }

    /// Every sample log replays from its events and agrees with every turn_end line. Samples
    /// from older engine versions may no longer re-simulate (rules changed since); those that
    /// do must match the engine at every position.
    #[test]
    fn samples_replay() {
        let samples = samples();
        assert!(samples.len() >= 5);
        let mut simulated = 0;
        for p in samples {
            let r = Replay::open(&p, None, Some(&root())).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert!(r.turn_ends_checked > 0, "{}", p.display());
            assert_eq!(r.turn_ends_mismatched, 0, "{}: {:?}", p.display(), r.warnings);
            if let Ok(sim) = resimulate(&arena::read_log(&p).unwrap(), &r.map_path) {
                assert_matches_engine(&r, &sim, &p.display().to_string());
                simulated += 1;
            }
        }
        assert!(simulated >= 1);
    }

    /// A fresh Europe log with the diplomacy round's options on (offers and answers in the
    /// `respond` phase, treaties broken, general subsidies, unrest for passivity): every event
    /// kind is known, the turn ends match, the board follows the engine, and every line has a
    /// description.
    #[test]
    fn diplomacy_log_replays() {
        use arena::{job_paths, run_tournament, schedule, NamedMap, TournamentSpec};
        let path = root().join("maps/europe-naval.json");
        let map = Arc::new(Map::load(&path).unwrap());
        let dir = std::env::temp_dir().join(format!("godot-diplomacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rules = r#"{"preset": "napoleonic-europe", "max_rounds": 14, "nations": {"subsidies_general": true,
            "passive_unrest": true, "breakable": true, "diplomacy": true}}"#;
        let spec = TournamentSpec {
            maps: vec![NamedMap { file: path.to_string_lossy().into(), map }],
            agents: vec![ai::AgentSpec::parse("greedy").unwrap()],
            players: 7,
            deals: 1,
            seed: 5,
            rules: Arc::new(RulesConfig::parse_arg(rules).unwrap()),
            log_dir: Some(dir.clone()),
            trace: false,
            resume: false,
        };
        let jobs = schedule(&spec);
        run_tournament(&spec, &jobs[..1]).unwrap();
        let (log, _) = job_paths(&spec, &dir, &jobs[0]);
        let text = arena::read_log(&log).unwrap();
        assert!(text.contains(r#""kind":"offer_made""#) && text.contains(r#""phase":"respond""#));
        let r = Replay::open(&log, None, Some(&root())).unwrap();
        assert!(r.warnings.iter().all(|w| !w.contains("not known")), "{:?}", r.warnings);
        assert!(r.turn_ends_checked > 0);
        assert_eq!(r.turn_ends_mismatched, 0, "{:?}", r.warnings);
        let sim = resimulate(&text, &r.map_path).unwrap();
        assert_matches_engine(&r, &sim, "diplomacy log");
        let offers: Vec<String> = r
            .steps
            .iter()
            .filter(|st| matches!(st.action.get("kind").and_then(serde_json::Value::as_str), Some("offer" | "respond")))
            .map(|st| crate::describe::describe(st, &r))
            .collect();
        assert!(!offers.is_empty() && offers.iter().all(|t| t.contains("offer")), "{offers:?}");
        // The board's treaties follow the engine's: accepted offers added, broken ones gone.
        let header: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        let seed = header["seed"].as_u64().unwrap();
        let rules: RulesConfig = serde_json::from_value(header["rules"].clone()).unwrap();
        let np = header["players"].as_array().unwrap().len() as u8;
        let mut s = GameState::new(r.map.clone(), Arc::new(rules), np, seed);
        let mut dice = RngDice::for_game(seed);
        let in_force = |round: u32, v: Vec<([u8; 2], String, u32)>| {
            let mut v: Vec<_> = v.into_iter().filter(|t| t.2 >= round.max(1)).map(|(mut p, k, u)| {
                p.sort();
                (p, k, u)
            }).collect();
            v.sort();
            v
        };
        let (mut made, mut checked) = (0, 0);
        for (k, l) in text.lines().filter(|l| l.contains(r#""type":"action""#)).enumerate() {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            s.apply(serde_json::from_value(v["action"].clone()).unwrap(), &mut dice, &mut ()).unwrap();
            let b = r.board_at(k + 1);
            let engine: Vec<_> = s.nations.treaties.iter().map(|t| ([t.a, t.b], serde_json::to_value(t.kind).unwrap().as_str().unwrap().to_string(), t.until)).collect();
            let board: Vec<_> = b.treaties.iter().map(|t| (t.players, t.kind.clone(), t.rounds)).collect();
            assert_eq!(in_force(s.round, board), in_force(s.round, engine), "treaties after action {}", k + 1);
            made += l.contains(r#""accepted":true"#) as usize;
            checked += 1;
        }
        eprintln!("treaties checked at {checked} positions, {made} accepted offers");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A fresh Europe log with every phase 5b nation option on: the replay knows every event
    /// kind (uprisings, liberations, subsidies, reforms after defeat), its turn ends match, and
    /// the board follows the engine re-simulating the game.
    /// Standing access (second diplomacy round, in the preset): guests marching into partner
    /// land, overstays and expulsions replay like the engine, with descriptions.
    #[test]
    fn standing_access_log_replays() {
        use arena::{job_paths, run_tournament, schedule, NamedMap, TournamentSpec};
        let path = root().join("maps/europe-naval.json");
        let map = Arc::new(Map::load(&path).unwrap());
        let dir = std::env::temp_dir().join(format!("godot-stay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let spec = TournamentSpec {
            maps: vec![NamedMap { file: path.to_string_lossy().into(), map }],
            agents: vec![ai::AgentSpec::parse("greedy").unwrap()],
            players: 7,
            deals: 16,
            seed: 11,
            rules: Arc::new(RulesConfig::parse_arg(r#"{"preset": "napoleonic-europe", "max_rounds": 24}"#).unwrap()),
            log_dir: Some(dir.clone()),
            trace: false,
            resume: false,
        };
        let jobs = schedule(&spec);
        let mut expelled = 0;
        // Games until one has an expulsion (at most 16: with the preset round 4 battle values
        // the first six seeds have none).
        for job in jobs.iter().take(16) {
            if expelled > 0 {
                break;
            }
            run_tournament(&spec, std::slice::from_ref(job)).unwrap();
            let (log, _) = job_paths(&spec, &dir, job);
            let text = arena::read_log(&log).unwrap();
            let r = Replay::open(&log, None, Some(&root())).unwrap();
            assert!(r.warnings.iter().all(|w| !w.contains("not known")), "{:?}", r.warnings);
            assert_eq!(r.turn_ends_mismatched, 0, "{:?}", r.warnings);
            let sim = resimulate(&text, &r.map_path).unwrap();
            assert_matches_engine(&r, &sim, "standing access log");
            for st in r.steps.iter().filter(|st| st.parsed.iter().flatten().any(|e| matches!(e, engine::Event::ArmyExpelled { .. }))) {
                expelled += 1;
                assert!(crate::describe::describe(st, &r).contains("access over"));
            }
        }
        assert!(expelled > 0, "no guest was expelled in 16 games");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nation_mechanics_log_replays() {
        use arena::{job_paths, run_tournament, schedule, NamedMap, TournamentSpec};
        let path = root().join("maps/europe-naval.json");
        let map = Arc::new(Map::load(&path).unwrap());
        let dir = std::env::temp_dir().join(format!("godot-nations-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let rules = r#"{"preset": "napoleonic-europe", "max_rounds": 12, "nations": {"uprisings": true, "decay": true,
            "defeat_reform": true, "relations": "historical", "subsidies": true}}"#;
        let spec = TournamentSpec {
            maps: vec![NamedMap { file: path.to_string_lossy().into(), map }],
            agents: vec![ai::AgentSpec::parse("greedy").unwrap()],
            players: 7,
            deals: 1,
            seed: 3,
            rules: Arc::new(RulesConfig::parse_arg(rules).unwrap()),
            log_dir: Some(dir.clone()),
            trace: false,
            resume: false,
        };
        let jobs = schedule(&spec);
        run_tournament(&spec, &jobs[..1]).unwrap();
        let (log, _) = job_paths(&spec, &dir, &jobs[0]);
        let text = arena::read_log(&log).unwrap();
        assert!(text.contains(r#""kind":"subsidy""#));
        let r = Replay::open(&log, None, Some(&root())).unwrap();
        assert!(r.warnings.iter().all(|w| !w.contains("not known")), "{:?}", r.warnings);
        assert!(r.turn_ends_checked > 0);
        assert_eq!(r.turn_ends_mismatched, 0, "{:?}", r.warnings);
        let sim = resimulate(&text, &r.map_path).unwrap();
        assert_matches_engine(&r, &sim, "nations log");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The Europe sample (victory cities, trade zones, nations): every event kind is known,
    /// VP follow the city owners, trade income and income come through, seats are named by
    /// nation.
    #[test]
    fn europe_sample_scenario_fields() {
        let r = Replay::open(&root().join("viewer/samples/europe-1805-s5.jsonl"), None, Some(&root())).unwrap();
        assert!(r.warnings.iter().all(|w| !w.contains("not known")), "{:?}", r.warnings);
        assert_eq!(r.turn_ends_mismatched, 0);
        assert_eq!(r.scenario_name, "Europe 1805");
        assert!(r.victory_cities.len() >= 10 && r.victory_vp > 0);
        assert!(!r.trade_zones.is_empty());
        assert_eq!(r.players[0].label, "France");
        assert_eq!(r.players[0].short, "France");
        assert!(r.players[7].label.ends_with("(minor)"), "{}", r.players[7].label);
        assert!(r.players[0].spec().contains("attack_threshold"));
        assert!(r.steps.iter().any(|s| s.text.contains("trade from")), "no trade text");
        assert!(r.steps.iter().all(|s| !s.text.contains("greedy#")));
        let b0 = r.board_at(0);
        let vp0 = b0.vp(&r.victory_cities);
        assert_eq!(vp0.iter().sum::<u32>() as usize, r.victory_cities.len());
        assert!(vp0[0] >= 1, "France holds Paris at the start: {vp0:?}");
        let end = r.board_at(r.len());
        assert_eq!(end.income.len(), r.num_players());
        assert!(end.trade.iter().any(|&x| x > 0), "{:?}", end.trade);
        // VP at every turn start agree with the owners of the cities.
        for p in r.turn_starts() {
            let b = r.board_at(p);
            let want: u32 = r.victory_cities.iter().filter(|(t, _)| b.owner[*t as usize] == 1).count() as u32;
            assert_eq!(b.vp(&r.victory_cities)[1], want);
        }
        // Pacing: conquests and battles are classified.
        assert!(r.steps.iter().any(|s| s.pace == Pace::Conquest));
        assert!(r.steps.iter().any(|s| s.pace == Pace::Other));
    }

    #[test]
    fn labels_without_nations() {
        let r = Replay::open(&root().join("viewer/samples/attitudes-twin-seas-s4.jsonl"), None, Some(&root())).unwrap();
        let l: Vec<&str> = r.players.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(l, ["Player 1 — greedy (normal)", "Player 2 — greedy (vengeful)", "Player 3 — wolf (trusting)", "Player 4 — hahn (neutral)"]);
        assert_eq!(r.players[1].short, "Player 2 (greedy)");
        assert_eq!(r.players[1].personality, "vengeful");
        assert!(r.players[1].spec().starts_with("greedy:personality=vengeful#1 (agent greedy)"));
        let mut h = r.players[0].clone();
        h.agent = "human".into();
        h.config = serde_json::json!({"name": "Alex"});
        h.name_it(None);
        assert_eq!((h.label.as_str(), h.short.as_str()), ("Player 1 — Alex", "Alex"));
        h.name_it(Some(&Nation { name: "France".into(), colour: String::new(), minor: false }));
        assert_eq!(h.label, "France (Alex)");
    }

    #[test]
    fn pacing_classes() {
        use serde_json::json;
        let ev = |k: &str| json!({"kind": k});
        assert_eq!(pace_of(&json!({"kind": "march_army"}), &[ev("army_moved"), ev("army_battle")], true), Pace::MarshalBattle);
        assert_eq!(pace_of(&json!({"kind": "march_army"}), &[ev("army_moved")], false), Pace::Move);
        assert_eq!(pace_of(&json!({"kind": "attack"}), &[ev("battle"), ev("conquered")], true), Pace::Conquest);
        assert_eq!(pace_of(&json!({"kind": "attack"}), &[ev("battle")], false), Pace::Battle);
        assert_eq!(pace_of(&json!({"kind": "unload"}), &[ev("landed")], true), Pace::Conquest);
        assert_eq!(pace_of(&json!({"kind": "occupy"}), &[ev("moved")], false), Pace::Move);
        assert_eq!(pace_of(&json!({"kind": "place"}), &[ev("placed")], false), Pace::Other);
        assert_eq!(pace_of(&json!({"kind": "end_turn"}), &[ev("turn_started"), ev("trade_income")], false), Pace::Other);
        // A marshals sample has marshal battles.
        let r = Replay::open(&root().join("viewer/samples/marshals-twin-seas-s3.jsonl"), None, Some(&root())).unwrap();
        assert!(r.steps.iter().any(|s| s.pace == Pace::MarshalBattle));
    }

    /// Fresh games from the current engine (classic, naval, Napoleonic, Napoleonic on the
    /// Europe map) re-simulate exactly and the event replay matches them everywhere.
    #[test]
    fn fresh_games_match_the_engine() {
        let dir = std::env::temp_dir().join(format!("replay-fixtures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in crate::fixtures::FIXTURES {
            let text = f.play(&root()).unwrap();
            let path = f.write(&text, &dir).unwrap();
            let r = Replay::open(&path, None, Some(&root())).unwrap();
            assert_eq!(r.turn_ends_mismatched, 0, "{}: {:?}", f.name, r.warnings);
            assert!(r.warnings.is_empty(), "{}: {:?}", f.name, r.warnings);
            let sim = resimulate(&text, &r.map_path).unwrap_or_else(|e| panic!("{}: {e}", f.name));
            assert_matches_engine(&r, &sim, f.name);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Playtest 3: with unit types the text names them ("France places 1 infantry in …",
    /// "lost 2 infantry, 1 cavalry; killed …"), and army battle rounds carry their phases.
    #[test]
    fn texts_name_unit_types() {
        let f = crate::fixtures::FIXTURES.iter().find(|f| f.name == "europe-preset").unwrap();
        let text = f.play(&root()).unwrap();
        let dir = std::env::temp_dir().join(format!("replay-units-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = f.write(&text, &dir).unwrap();
        let r = Replay::open(&path, None, Some(&root())).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let texts: Vec<&str> = r.steps.iter().map(|st| st.text.as_str()).collect();
        let places = texts.iter().filter(|t| t.contains(" places ")).count();
        let typed = |t: &&&str| t.contains(" infantry in ") || t.contains(" cavalry in ") || t.contains(" artillery in ");
        let bad: Vec<_> = texts.iter().filter(|t| t.contains(" places ")).filter(|t| !typed(t)).take(3).collect();
        assert!(places > 0 && bad.is_empty(), "{bad:?}");
        assert!(texts.iter().any(|t| t.contains("; killed ") && t.contains("infantry")), "typed battle losses");
        assert!(!texts.iter().any(|t| t.contains("lost ") && t.contains(", killed ")), "untyped battle losses with unit types on");
        let phased = r.steps.iter().flat_map(|st| st.events.iter()).filter(|e| s(e, "kind") == "battle" && e.get("phases").is_some()).count();
        assert!(phased > 0, "battle phases in the log");
    }

    /// The balance-round fields of a Europe preset log: fortresses, named treaties and their
    /// end in the text, and scaled province points and carry against the engine's own state.
    #[test]
    fn balance_round_fields() {
        let f = crate::fixtures::FIXTURES.iter().find(|f| f.name == "europe-preset").unwrap();
        let text = f.play(&root()).unwrap();
        let dir = std::env::temp_dir().join(format!("replay-balance-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = f.write(&text, &dir).unwrap();
        let r = Replay::open(&path, None, Some(&root())).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(r.fortresses.len() >= 5, "{:?}", r.fortresses);
        let alps = r.fortresses.iter().find(|x| x.name == "the Alps").expect("the Alps");
        assert!(!alps.home_only && alps.walls > 0);
        assert!(r.fortresses.iter().filter(|x| x.home_only).count() >= 4);
        assert!(r.treaties.len() >= 4 && r.treaties.iter().all(|t| !t.name.is_empty() && t.rounds > 0), "{:?}", r.treaties);
        assert_eq!(r.income_scale, 5);
        // Each treaty's end is announced once, on the first line of the round after its last.
        for t in &r.treaties {
            let last = r.steps.iter().filter(|st| st.round > 0).map(|st| st.round).max().unwrap();
            let n = r.steps.iter().filter(|st| st.text.contains(&crate::describe::treaty_text(t, &r))).count();
            assert_eq!(n, usize::from(last > t.rounds), "{}", t.name);
        }
        // Points and carry against the engine at each turn end.
        let lines: Vec<Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let rules = Arc::new(engine::RulesConfig::parse_arg(f.rules).unwrap());
        let mut checked = 0;
        let mut actions = 0;
        for (i, l) in lines.iter().enumerate() {
            if l["type"] == "action" {
                actions += 1;
            }
            if l["type"] != "turn_end" || actions % 9 != 0 {
                continue;
            }
            let g = play::session::replay_state(r.map.clone(), rules.clone(), &lines[..=i]).unwrap();
            let b = r.board_at(actions);
            let pts = r.seat_points(&b);
            for p in 0..7u8 {
                assert_eq!(pts[p as usize], g.province_points(p), "points of seat {p} at {actions}");
                assert_eq!(b.income_carry[p as usize], g.income_carry[p as usize], "carry of seat {p} at {actions}");
            }
            checked += 1;
        }
        assert!(checked > 3);
        // The texts of the nation mechanics read as sentences, not raw action names.
        for st in &r.steps {
            for raw in [" subsidy", " join group", " move group", " embark", " bank", " appease", " unload group"] {
                assert!(!st.text.ends_with(raw), "raw text: {}", st.text);
            }
        }
    }

    #[test]
    fn turn_starts_and_changes() {
        let p = root().join("viewer/samples/sample-game.jsonl");
        let r = Replay::open(&p, None, Some(&root())).unwrap();
        let ts = r.turn_starts();
        assert_eq!(ts[0], 0);
        assert!(ts.windows(2).all(|w| w[0] < w[1]));
        for &t in &ts[1..] {
            assert_ne!(r.steps[t].turn, r.steps[t - 1].turn);
        }
        // Changed territories are exactly those that differ between neighbouring positions.
        for pos in [1, 10, 50, r.len()] {
            let (a, b) = (r.board_at(pos - 1), r.board_at(pos));
            let want: Vec<u16> = (0..a.owner.len()).filter(|&t| a.owner[t] != b.owner[t] || a.armies[t] != b.armies[t]).map(|t| t as u16).collect();
            assert_eq!(r.steps[pos - 1].changed, want);
        }
        assert!(r.steps.iter().all(|s| !s.text.is_empty()));
        assert!(r.result.is_some());
    }

    #[test]
    fn gzip_and_unknown_events() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("replay-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = std::fs::read_to_string(root().join("viewer/samples/sample-game.jsonl")).unwrap();
        // An unknown event kind is skipped with a warning; the board is unchanged by it.
        let edited = src.replacen("\"events\":[", "\"events\":[{\"kind\":\"from_the_future\",\"x\":1},", 1);
        let gz = dir.join("g.jsonl.gz");
        let mut enc = flate2::write::GzEncoder::new(std::fs::File::create(&gz).unwrap(), flate2::Compression::fast());
        enc.write_all(edited.as_bytes()).unwrap();
        enc.finish().unwrap();
        let r = Replay::open(&gz, None, Some(&root())).unwrap();
        assert!(r.warnings[0].contains("from_the_future"), "{:?}", r.warnings);
        assert_eq!(r.turn_ends_mismatched, 0);
        let plain = Replay::open(&root().join("viewer/samples/sample-game.jsonl"), None, Some(&root())).unwrap();
        assert_eq!(r.board_at(r.len()).armies, plain.board_at(plain.len()).armies);
        std::fs::remove_dir_all(&dir).ok();
    }
}

