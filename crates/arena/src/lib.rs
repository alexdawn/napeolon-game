//! Running games: a single match (optionally writing a JSONL log) and parallel tournaments.

pub mod features;

use ai::{ActContext, Agent, AgentSpec};
use engine::rng::{mix, streams};
use engine::{GameResult, GameState, Map, PlayerId, RngDice, RulesConfig};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone)]
pub struct MatchSpec {
    pub map: Arc<Map>,
    /// Path recorded in the log header so a viewer can find the map.
    pub map_file: Option<String>,
    pub rules: Arc<RulesConfig>,
    pub seed: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MatchOutcome {
    pub result: GameResult,
    pub decisions: u64,
    /// Microseconds spent inside each seat's `act`.
    pub agent_time_us: Vec<u64>,
    pub final_territories: Vec<u32>,
    pub final_armies: Vec<u32>,
}

#[derive(Debug)]
pub enum MatchError {
    Io(io::Error),
    Illegal { seat: PlayerId, error: engine::IllegalAction },
}

impl std::fmt::Display for MatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MatchError::Io(e) => write!(f, "io: {e}"),
            MatchError::Illegal { seat, error } => write!(f, "seat {seat}: {error}"),
        }
    }
}
impl std::error::Error for MatchError {}
impl From<io::Error> for MatchError {
    fn from(e: io::Error) -> Self {
        MatchError::Io(e)
    }
}

fn write_line(w: &mut dyn Write, v: &serde_json::Value) -> io::Result<()> {
    serde_json::to_writer(&mut *w, v)?;
    w.write_all(b"\n")
}

/// Play one game to the end. `labels[i]` names seat i in logs. When `log` is given, a JSONL
/// game log (docs/log-format.md) is written, with decision traces if `trace` is set.
pub fn play_match(
    spec: &MatchSpec,
    agents: &mut [Box<dyn Agent>],
    labels: &[String],
    mut log: Option<&mut dyn Write>,
    trace: bool,
) -> Result<MatchOutcome, MatchError> {
    let n = agents.len() as u8;
    let mut state = GameState::new(spec.map.clone(), spec.rules.clone(), n, spec.seed);
    let mut dice = RngDice::for_game(spec.seed);
    for (seat, a) in agents.iter_mut().enumerate() {
        a.new_game(seat as PlayerId, &state, mix(spec.seed, streams::AGENT_BASE + seat as u64));
    }

    if let Some(w) = log.as_deref_mut() {
        let players: Vec<_> = agents
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let mut p = json!({"seat": i, "name": format!("{}#{i}", labels[i]), "agent": a.kind(), "config": a.config()});
                if state.is_minor(i as PlayerId) {
                    p["minor"] = json!(true);
                }
                p
            })
            .collect();
        // Land maps keep log format v1; maps with seas use v2 (naval events, see docs/log-format.md).
        let (version, ruleset) = if spec.map.has_seas() { (2, "naval") } else { (1, "risk") };
        write_line(w, &json!({"type": "header", "version": version, "ruleset": ruleset, "map_id": spec.map.def.id,
            "map_file": spec.map_file, "seed": spec.seed, "rules": *spec.rules, "players": players}))?;
        let mut setup = json!({"type": "setup", "owner": state.owner, "armies": state.armies,
            "current": state.current, "phase": state.phase.name()});
        if !state.marshals.is_empty() {
            setup["marshals"] = json!(state.marshals);
        }
        if state.units_on() {
            setup["cavalry"] = json!(state.cavalry);
            setup["artillery"] = json!(state.artillery);
        }
        if let Some(sc) = &state.scenario {
            scenario_setup(&mut setup, &state, sc);
        }
        write_line(w, &setup)?;
    }

    // Human seats (the play server's, or stand-ins with an attitude role `human=...`): AIs
    // make them only reasonable offers.
    let humans = agents.iter().enumerate().filter(|(_, a)| a.is_human()).fold(0u32, |m, (i, _)| m | (1u32 << i));
    let ctx = ActContext { trace: trace && log.is_some(), humans, ..Default::default() };
    // Attitudes (docs/attitudes.md): a tracker only if some seat has a role, so default play
    // is unchanged.
    let roles: Vec<Option<ai::attitudes::Role>> = agents.iter().map(|a| a.attitude_role().cloned()).collect();
    let mut diplomacy = ai::attitudes::Diplomacy::new(&state, roles.clone());
    if let Some(d) = diplomacy.as_mut() {
        d.record = log.is_some();
    }
    let plays_by_attitudes = |seat: PlayerId| matches!(roles[seat as usize], Some(ai::attitudes::Role::Ai(_)));
    let mut legal = Vec::new();
    let mut events = Vec::new();
    let mut decisions = 0u64;
    let mut agent_time_us = vec![0u64; n as usize];
    while !state.is_over() {
        state.legal_actions_into(&mut legal);
        // The acting seat: the current player, or the responder to an offer (`respond`).
        let seat = state.actor();
        let (turn, round, phase) = (state.turn, state.round, state.phase.name());
        let t0 = Instant::now();
        let decision = match &diplomacy {
            Some(d) if plays_by_attitudes(seat) => {
                let c = ActContext { attitudes: Some(d.view()), ..ctx.clone() };
                agents[seat as usize].act(state.observe(seat), &legal, &c)
            }
            _ => agents[seat as usize].act(state.observe(seat), &legal, &ctx),
        };
        agent_time_us[seat as usize] += t0.elapsed().as_micros() as u64;
        events.clear();
        let before = diplomacy.as_ref().map(|_| state.clone());
        state
            .apply(decision.action, &mut dice, &mut events)
            .map_err(|error| MatchError::Illegal { seat, error })?;
        if let (Some(d), Some(b)) = (diplomacy.as_mut(), before.as_ref()) {
            d.observe(b, &state);
        }
        for a in agents.iter_mut() {
            a.notify(&events);
        }
        if let Some(w) = log.as_deref_mut() {
            let mut line = json!({"type": "action", "seq": decisions, "turn": turn, "round": round,
                "player": seat, "phase": phase, "action": decision.action, "events": events});
            if let Some(t) = &decision.trace {
                let mut d = serde_json::to_value(t).unwrap();
                d["agent"] = json!(format!("{}#{seat}", labels[seat as usize]));
                line["decision"] = d;
            }
            write_line(w, &line)?;
            // A turn ended if a new turn started or the game finished after a non-setup turn.
            let turn_ended = turn > 0
                && (state.turn != turn || state.is_over());
            if turn_ended {
                let st = state.stats();
                let mut end = json!({"type": "turn_end", "turn": turn, "round": round, "player": seat,
                    "territories": st.territories, "armies": st.armies, "cards": st.cards,
                    "income": st.income, "alive": st.alive});
                if !state.marshals.is_empty() {
                    end["marshals"] = json!(state.marshals);
                }
                if !st.income_carry.is_empty() {
                    end["income_carry"] = json!(st.income_carry);
                }
                if state.units_on() {
                    // Each player's units by type, [infantry, cavalry, artillery].
                    let mut units = vec![[0u32; 3]; n as usize];
                    for t in 0..state.map.num_territories() as u16 {
                        engine::units::add(&mut units[state.owner[t as usize] as usize], &state.kinds_at(t));
                    }
                    end["units"] = json!(units);
                }
                if let Some(d) = diplomacy.as_mut() {
                    end["attitudes"] = d.log_block();
                }
                write_line(w, &end)?;
            }
        }
        decisions += 1;
    }
    let result = state.result.clone().expect("game over has result");
    if let Some(w) = log.as_deref_mut() {
        write_line(w, &json!({"type": "result", "reason": result.reason, "winner": result.winner,
            "placements": result.placements, "turns": result.turns, "rounds": result.rounds}))?;
        w.flush()?;
    }
    for a in agents.iter_mut() {
        a.end_game(&result);
    }
    let st = state.stats();
    Ok(MatchOutcome { result, decisions, agent_time_us, final_territories: st.territories, final_armies: st.armies })
}

/// The nation mechanics in play (phase 5b, `setup.politics`; docs/log-format.md): only the
/// parts whose rule is on.
fn politics_setup(state: &GameState, sc: &engine::scenario::Scenario) -> Value {
    let rn = &state.rules.nations;
    let pol = &sc.politics;
    let seats = sc.seats();
    let mut v = json!({});
    if rn.uprisings {
        v["resistance"] = json!(pol
            .resistance
            .iter()
            .enumerate()
            .filter_map(|(t, r)| r.as_ref().map(|r| json!({"territory": t, "score": r.score, "sympathy": r.sympathy, "rebels": r.rebels, "armies": r.armies})))
            .collect::<Vec<_>>());
        v["rebel_sympathy"] = json!(pol.rebel_sympathy);
        v["near_factor"] = json!(rn.near_factor);
        v["join_fraction"] = json!(rn.join_fraction);
    }
    if rn.relations == engine::politics::Relations::Historical {
        let mut rel = Vec::new();
        for i in 0..seats {
            for j in 0..seats {
                let b = pol.relation(i as PlayerId, j as PlayerId);
                if b != 0.0 {
                    rel.push(json!({"from": i, "to": j, "beta": b}));
                }
            }
        }
        v["relations"] = json!(rel);
    }
    if rn.subsidies {
        v["subsidisers"] = json!((0..seats).filter(|&p| pol.subsidiser[p]).collect::<Vec<_>>());
        v["subsidy_share"] = json!(rn.subsidy_share);
    }
    if rn.decay {
        v["decay"] = json!((0..seats).filter_map(|p| pol.decay[p].map(|d| json!({"player": p, "penalty": d.penalty, "cost": d.cost}))).collect::<Vec<_>>());
    }
    if rn.defeat_reform {
        v["defeat_reform"] = json!((0..seats)
            .filter_map(|p| pol.defeat[p].as_ref().map(|d| json!({"player": p, "capital": d.capital, "army_drop": d.army_drop, "income": d.income, "militia": d.militia, "cost": d.cost})))
            .collect::<Vec<_>>());
    }
    if rn.treaties {
        // Each treaty once (a < b): the two seats and the last round it holds.
        v["treaties"] = json!((0..seats)
            .flat_map(|a| (a + 1..seats).map(move |b| (a, b)))
            .filter_map(|(a, b)| {
                let r = pol.peace_until(a as engine::PlayerId, b as engine::PlayerId);
                (r > 0).then(|| json!({"players": [a, b], "rounds": r}))
            })
            .collect::<Vec<_>>());
    }
    // Diplomacy round.
    if rn.subsidies_general {
        v["subsidies_general"] = json!(true);
    }
    if rn.passive_unrest {
        v["passive"] = json!((0..seats).filter_map(|p| pol.passive[p].map(|(r, rise)| json!({"player": p, "against": r, "rise": rise}))).collect::<Vec<_>>());
    }
    if rn.breakable {
        v["break_unrest"] = json!(rn.break_unrest);
        v["break_beta"] = json!(rn.break_beta);
    }
    if rn.diplomacy {
        v["trade_income"] = json!(rn.trade_income);
        v["trade_max"] = json!(rn.trade_max);
        v["offer_rounds"] = json!(rn.offer_rounds);
    }
    if rn.access_stay && rn.diplomacy {
        v["access_stay"] = json!(true);
        v["guest_unrest"] = json!(rn.guest_unrest);
        v["guest_beta"] = json!(rn.guest_beta);
    }
    v
}

/// Scenario fields of the log's `setup` line (docs/log-format.md): the scenario, nation names
/// and colours per seat (with `minor` marked), marshal names by id, and the starting ships.
pub fn scenario_setup(setup: &mut Value, state: &GameState, sc: &engine::scenario::Scenario) {
    setup["scenario"] = json!({"key": sc.key, "name": sc.def.name});
    setup["nations"] = json!(sc
        .def
        .nations
        .iter()
        .enumerate()
        .map(|(p, n)| {
            let mut v = json!({"name": n.name, "colour": n.colour});
            if n.minor {
                v["minor"] = json!(true);
            }
            if sc.rebels[p] {
                v["rebels"] = json!(true);
            }
            v
        })
        .collect::<Vec<_>>());
    // Domestic unrest (rule on): who has it, its rebel seat and numbers.
    let unrest: Vec<Value> = (0..sc.seats())
        .filter_map(|p| {
            state.unrest_rule(p as PlayerId).map(|(u, r)| {
                let mut v = json!({"player": p, "rebels": r, "rise": u.rise, "leader_rise": u.leader_rise, "threshold": u.threshold, "armies": u.armies});
                if u.home_rise > 0 || u.invader_rise > 0 {
                    v["home_rise"] = json!(u.home_rise);
                    v["invader_rise"] = json!(u.invader_rise);
                }
                v
            })
        })
        .collect();
    if !unrest.is_empty() {
        setup["unrest"] = json!(unrest);
    }
    if !state.rules.nations.is_default() {
        setup["politics"] = politics_setup(state, sc);
    }
    if !state.marshals.is_empty() {
        setup["marshal_names"] = json!(sc.marshal_names);
    }
    if !state.ships.is_empty() {
        setup["ships"] = json!(state
            .ships
            .iter()
            .map(|s| json!({"id": s.id, "owner": s.owner, "kind": s.kind, "zone": s.zone}))
            .collect::<Vec<_>>());
    }
    if !sc.trade.is_empty() {
        setup["trade_zones"] = json!(state.trade_zones().iter().map(|&(z, v)| json!({"zone": z, "amount": v})).collect::<Vec<_>>());
    }
    if !state.vp_cities().is_empty() {
        setup["victory_cities"] = json!(sc
            .vp_cities
            .iter()
            .zip(&sc.vp_names)
            .map(|(&t, n)| json!({"territory": t, "city": n}))
            .collect::<Vec<_>>());
        // The sudden-death threshold (0: none, total domination) and the named length.
        let r = &state.rules.scenario_rules;
        setup["victory_vp"] = json!(r.sudden_death_vp().unwrap_or(0));
        if let Some(l) = r.length {
            setup["game_length"] = json!(l.name());
        }
    }
    let r = &state.rules.scenario_rules;
    // City-only recruiting: every city (victory city or town) and the home price rule.
    if r.city_recruiting {
        setup["cities"] = json!((0..sc.city.len())
            .filter(|&t| sc.city[t])
            .map(|t| json!({"territory": t, "city": sc.city_names[t]}))
            .collect::<Vec<_>>());
    }
    // Province income: base values (non-zero) and the home divisor.
    if r.province_income {
        setup["province_values"] = json!((0..sc.value.len())
            .filter(|&t| sc.value[t] > 0)
            .map(|t| json!({"territory": t, "value": sc.value[t]}))
            .collect::<Vec<_>>());
        setup["home_income_per"] = json!(sc.home_income_per);
        // Scaled province income: points per province (every one) and per home province held,
        // and the points per unit.
        if let Some(scale) = state.income_scale() {
            setup["income_scale"] = json!(scale);
            setup["province_points"] = json!((0..sc.points.len())
                .map(|t| json!({"territory": t, "points": sc.points[t]}))
                .collect::<Vec<_>>());
            setup["home_points"] = json!(sc.def.home_points);
        }
    }
    // Fortresses: walls per territory, and whether they count only for the home nation.
    if r.fortresses {
        setup["fortresses"] = json!((0..sc.walls.len())
            .filter(|&t| sc.walls[t] > 0)
            .map(|t| json!({"territory": t, "name": sc.fortress_names[t], "walls": sc.walls[t], "home_only": sc.walls_home_only[t]}))
            .collect::<Vec<_>>());
    }
}

/// Play a game with no logging and no agents' event notifications beyond the interface: the
/// fastest path, used by benchmarks.
pub fn play_silent(spec: &MatchSpec, agents: &mut [Box<dyn Agent>]) -> Result<MatchOutcome, MatchError> {
    let labels: Vec<String> = agents.iter().map(|a| a.kind().to_string()).collect();
    play_match(spec, agents, &labels, None, false)
}

// ---------------------------------------------------------------------- tournaments

#[derive(Clone)]
pub struct NamedMap {
    pub file: String,
    pub map: Arc<Map>,
}

pub struct TournamentSpec {
    pub maps: Vec<NamedMap>,
    pub agents: Vec<AgentSpec>,
    pub players: usize,
    /// Deals per map. Each deal is played once per seat rotation.
    pub deals: usize,
    pub seed: u64,
    pub rules: Arc<RulesConfig>,
    /// Write one JSONL log per game here, if set.
    pub log_dir: Option<PathBuf>,
    pub trace: bool,
    /// Reuse games already finished in `log_dir` (by an interrupted run) instead of replaying them.
    pub resume: bool,
}

#[derive(Clone, Debug)]
pub struct Job {
    pub id: usize,
    pub map_index: usize,
    pub deal: usize,
    pub rotation: usize,
    pub seed: u64,
    /// Agent index (into `TournamentSpec::agents`) for each seat.
    pub seats: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct SeatResult {
    pub job: Job,
    pub seat: usize,
    pub agent: usize,
    pub placement: usize,
    pub outcome: Arc<MatchOutcome>,
}

/// Build the schedule. Each deal picks a lineup (all agents if they fit, otherwise a random
/// subset) and plays it in every distinct seat rotation with the same seed (duplicate format),
/// so the deal and seat-order advantage cancel out.
pub fn schedule(spec: &TournamentSpec) -> Vec<Job> {
    let mut jobs = Vec::new();
    let k = spec.agents.len();
    for (mi, _) in spec.maps.iter().enumerate() {
        for deal in 0..spec.deals {
            let seed = mix(spec.seed, ((mi as u64) << 32) | deal as u64);
            let mut lineup: Vec<usize> = (0..k).collect();
            if k > spec.players {
                let mut rng = engine::Rng::new(seed ^ 0x5EA7);
                rng.shuffle(&mut lineup);
                lineup.truncate(spec.players);
            } else {
                // Fewer distinct agents than seats: repeat them.
                lineup = (0..spec.players).map(|i| i % k).collect();
            }
            let mut seen: Vec<Vec<usize>> = Vec::new();
            for rotation in 0..spec.players {
                // Ids count every rotation, played or not, so they stay stable.
                let id = (mi * spec.deals + deal) * spec.players + rotation;
                let seats: Vec<usize> = (0..spec.players).map(|s| lineup[(s + rotation) % spec.players]).collect();
                // A repeated lineup (e.g. A B A B) gives the same seating in two rotations, and
                // with the same seed an identical game, so play it only once.
                if seen.contains(&seats) {
                    continue;
                }
                seen.push(seats.clone());
                jobs.push(Job { id, map_index: mi, deal, rotation, seed, seats });
            }
        }
    }
    jobs
}

/// Read a game log as text, gunzipping it first if it's compressed (`.jsonl.gz`; detected by
/// the gzip magic bytes, and concatenated gzip members are read as one stream).
pub fn read_log(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let bytes = std::fs::read(path)?;
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut text = String::new();
        flate2::read::MultiGzDecoder::new(&bytes[..]).read_to_string(&mut text)?;
        Ok(text)
    } else {
        String::from_utf8(bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

/// True for file names `arena` reads as game logs: `*.jsonl` and `*.jsonl.gz`.
pub fn is_log_file(p: &Path) -> bool {
    let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    n.ends_with(".jsonl") || n.ends_with(".jsonl.gz")
}

/// Minor-power seats a scenario adds after the `players` major seats of a job (0 without a
/// scenario). They are always played by the `minor` agent, take no part in the seat rotation
/// and get no results.
pub fn minor_seats(spec: &TournamentSpec, map_index: usize) -> usize {
    if spec.rules.setup != engine::rules::SetupMode::Scenario {
        return 0;
    }
    spec.maps[map_index].map.scenario(spec.rules.scenario.as_deref()).map_or(0, |sc| sc.seats() - sc.majors())
}

/// Seat labels of a job (as in its log, without the `#seat` suffix), minor seats included.
fn job_labels(spec: &TournamentSpec, job: &Job) -> Vec<String> {
    let mut v: Vec<String> = job.seats.iter().map(|&a| spec.agents[a].label.clone()).collect();
    v.extend(std::iter::repeat_n("minor".to_string(), minor_seats(spec, job.map_index)));
    v
}

/// Log file of a tournament game, and its `.done` record (the exact `MatchOutcome`, written
/// once the log is complete).
pub fn job_paths(spec: &TournamentSpec, dir: &Path, job: &Job) -> (PathBuf, PathBuf) {
    let id = &spec.maps[job.map_index].map.def.id;
    let log = dir.join(format!("game-{:05}-{}-d{}-r{}.jsonl", job.id, id, job.deal, job.rotation));
    let done = log.with_extension("done");
    (log, done)
}

/// The outcome of a game an earlier run already finished, if its log matches this job.
/// Prefers the `.done` record. Logs from before `.done` records existed are read directly;
/// their `agent_time_us` is then the sum of the traced search times (0 for untraced agents).
pub fn recover_job(spec: &TournamentSpec, job: &Job) -> Option<MatchOutcome> {
    let (log, done) = job_paths(spec, spec.log_dir.as_deref()?, job);
    // A log compressed since (`gzip game-*.jsonl`) counts too.
    let text = read_log(&log).or_else(|_| read_log(&log.with_extension("jsonl.gz"))).ok()?;
    // The log must be for this job (same seed, map and lineup) and complete. Only the header
    // and the last lines are parsed in full; logs with traces run to gigabytes.
    let header: Value = serde_json::from_str(text.lines().next()?).ok()?;
    let labels: Vec<String> = job_labels(spec, job).iter().enumerate().map(|(i, l)| format!("{l}#{i}")).collect();
    let names: Vec<&str> = header["players"].as_array()?.iter().filter_map(|p| p["name"].as_str()).collect();
    if header["seed"].as_u64()? != job.seed
        || header["map_id"].as_str()? != spec.maps[job.map_index].map.def.id
        || names != labels
    {
        return None;
    }
    let mut tail = text.lines().rev();
    let last: Value = serde_json::from_str(tail.next()?).ok()?;
    if last["type"] != "result" {
        return None;
    }
    let result: GameResult = serde_json::from_value(last).ok()?;
    if let Some(o) = std::fs::read_to_string(&done).ok().and_then(|t| serde_json::from_str::<MatchOutcome>(&t).ok()) {
        return (o.result == result).then_some(o);
    }
    let end: Value = serde_json::from_str(tail.find(|l| l.contains(r#""type":"turn_end""#))?).ok()?;
    let per_seat = |k: &str| -> Option<Vec<u32>> { serde_json::from_value(end[k].clone()).ok() };
    // Typed, borrow-only parse of action lines: just the seat and the traced search time.
    #[derive(Deserialize)]
    struct Line<'a> {
        #[serde(rename = "type", borrow)]
        kind: &'a str,
        player: Option<usize>,
        decision: Option<Dec>,
    }
    #[derive(Deserialize)]
    struct Dec {
        stats: Option<Stats>,
    }
    #[derive(Deserialize)]
    struct Stats {
        time_us: Option<u64>,
    }
    let mut agent_time_us = vec![0u64; labels.len()];
    let mut decisions = 0;
    for l in text.lines() {
        let l: Line = serde_json::from_str(l).ok()?;
        if l.kind == "action" {
            decisions += 1;
            if let (Some(p), Some(t)) = (l.player, l.decision.and_then(|d| d.stats).and_then(|s| s.time_us)) {
                *agent_time_us.get_mut(p)? += t;
            }
        }
    }
    Some(MatchOutcome { result, decisions, agent_time_us, final_territories: per_seat("territories")?, final_armies: per_seat("armies")? })
}

/// Cheap check that a job's log looks finished (has a `.done` record, or ends with a result
/// line), for progress reporting. `recover_job` does the real validation.
pub fn job_looks_finished(spec: &TournamentSpec, job: &Job) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Some(dir) = spec.log_dir.as_deref() else { return false };
    let (log, done) = job_paths(spec, dir, job);
    if done.exists() {
        return true;
    }
    let Ok(mut f) = std::fs::File::open(&log) else { return false };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut buf = Vec::new();
    f.seek(SeekFrom::Start(len.saturating_sub(512))).is_ok()
        && f.read_to_end(&mut buf).is_ok()
        && String::from_utf8_lossy(&buf).trim_end().rsplit('\n').next().is_some_and(|l| l.contains(r#""type":"result""#))
}

pub fn run_job(spec: &TournamentSpec, job: &Job) -> Result<Vec<SeatResult>, String> {
    let outcome = match spec.resume.then(|| recover_job(spec, job)).flatten() {
        Some(o) => {
            let (_, done) = job_paths(spec, spec.log_dir.as_deref().expect("resume needs logs"), job);
            if !done.exists() {
                write_record(&done, &o)?;
            }
            o
        }
        None => play_job(spec, job)?,
    };
    let outcome = Arc::new(outcome);
    Ok(job
        .seats
        .iter()
        .enumerate()
        .map(|(seat, &agent)| SeatResult {
            job: job.clone(),
            seat,
            agent,
            placement: outcome.result.place_of(seat as PlayerId),
            outcome: outcome.clone(),
        })
        .collect())
}

fn play_job(spec: &TournamentSpec, job: &Job) -> Result<MatchOutcome, String> {
    let m = &spec.maps[job.map_index];
    let ms = MatchSpec { map: m.map.clone(), map_file: Some(m.file.clone()), rules: spec.rules.clone(), seed: job.seed };
    let mut agents: Vec<Box<dyn Agent>> =
        job.seats.iter().map(|&a| ai::build_agent(&spec.agents[a])).collect::<Result<_, _>>()?;
    for _ in 0..minor_seats(spec, job.map_index) {
        agents.push(Box::new(ai::minor::MinorAgent));
    }
    let labels = job_labels(spec, job);
    let fail = |e: MatchError| format!("job {}: {e}", job.id);
    let Some(dir) = &spec.log_dir else {
        return play_match(&ms, &mut agents, &labels, None, false).map_err(fail);
    };
    let (log, done) = job_paths(spec, dir, job);
    let _ = std::fs::remove_file(&done);
    let mut w = io::BufWriter::new(std::fs::File::create(&log).map_err(|e| e.to_string())?);
    let outcome = play_match(&ms, &mut agents, &labels, Some(&mut w), spec.trace).map_err(fail)?;
    drop(w);
    write_record(&done, &outcome)?;
    Ok(outcome)
}

/// Write a `.done` record under a temporary name and rename it, so it is never seen half-written.
fn write_record(done: &Path, outcome: &MatchOutcome) -> Result<(), String> {
    let tmp = done.with_extension("done.tmp");
    std::fs::write(&tmp, serde_json::to_string(outcome).unwrap()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, done).map_err(|e| e.to_string())
}

/// Run all jobs in parallel. Results come back in job order, so the output doesn't depend on
/// the thread count.
pub fn run_tournament(spec: &TournamentSpec, jobs: &[Job]) -> Result<Vec<SeatResult>, String> {
    if let Some(d) = &spec.log_dir {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let results: Result<Vec<Vec<SeatResult>>, String> = jobs.par_iter().map(|j| run_job(spec, j)).collect();
    Ok(results?.into_iter().flatten().collect())
}

pub fn write_results_csv(path: &Path, spec: &TournamentSpec, rows: &[SeatResult]) -> io::Result<()> {
    let mut w = io::BufWriter::new(std::fs::File::create(path)?);
    writeln!(w, "job,map,deal,rotation,seed,seat,agent,placement,players,reason,turns,rounds,final_territories,final_armies,decisions,agent_time_us")?;
    for r in rows {
        let o = &r.outcome;
        let reason = match o.result.reason {
            engine::EndReason::Conquest => "conquest",
            engine::EndReason::TurnLimit => "turn_limit",
            engine::EndReason::Victory => "victory",
        };
        writeln!(
            w,
            "{},{},{},{},{},{},\"{}\",{},{},{},{},{},{},{},{},{}",
            r.job.id,
            spec.maps[r.job.map_index].map.def.id,
            r.job.deal,
            r.job.rotation,
            r.job.seed,
            r.seat,
            spec.agents[r.agent].label.replace('"', "\"\""),
            r.placement,
            spec.players,
            reason,
            o.result.turns,
            o.result.rounds,
            o.final_territories[r.seat],
            o.final_armies[r.seat],
            o.decisions,
            o.agent_time_us[r.seat],
        )?;
    }
    w.flush()
}

/// Per-agent summary: games, wins (by conquest or sudden death), mean score (1 for first place down to 0 for
/// last) with a standard error, and two variants that don't trust turn-limit adjudication:
/// `draw_score` scores a turn-limit game as a draw among its survivors (each gets the mean of
/// the places they span), and `decisive_score` uses decided games only (conquest or victory).
pub struct AgentSummary {
    pub label: String,
    pub games: usize,
    pub wins: usize,
    pub mean_score: f64,
    pub stderr: f64,
    pub draw_score: f64,
    pub draw_stderr: f64,
    pub decisive_score: f64,
    pub decisive_games: usize,
    pub mean_time_ms_per_game: f64,
}

/// Placement score, 1 for first down to 0 for last.
fn place_score(placement: usize, n: f64) -> f64 {
    (n - 1.0 - placement as f64) / (n - 1.0)
}

/// Score with turn-limit games as a draw among the survivors.
fn draw_score(r: &SeatResult, n: f64) -> f64 {
    let o = &r.outcome;
    if o.result.reason != engine::EndReason::TurnLimit {
        return place_score(r.placement, n);
    }
    // Major seats only (a scenario's minor seats come after them and aren't placed).
    let survivors = o.final_territories.iter().take(n as usize).filter(|&&t| t > 0).count();
    if r.placement < survivors {
        (0..survivors).map(|p| place_score(p, n)).sum::<f64>() / survivors as f64
    } else {
        place_score(r.placement, n)
    }
}

fn mean_se(xs: &[f64]) -> (f64, f64) {
    let g = xs.len().max(1) as f64;
    let mean = xs.iter().sum::<f64>() / g;
    let var = xs.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / (g - 1.0).max(1.0);
    (mean, (var / g).sqrt())
}

pub fn summarise(spec: &TournamentSpec, rows: &[SeatResult]) -> Vec<AgentSummary> {
    let n = spec.players as f64;
    let mut out: Vec<AgentSummary> = spec
        .agents
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let mine: Vec<&SeatResult> = rows.iter().filter(|r| r.agent == i).collect();
            let scores: Vec<f64> = mine.iter().map(|r| place_score(r.placement, n)).collect();
            let g = scores.len().max(1) as f64;
            let (mean, se) = mean_se(&scores);
            let draws: Vec<f64> = mine.iter().map(|r| draw_score(r, n)).collect();
            let (draw_mean, draw_se) = mean_se(&draws);
            let decisive: Vec<f64> = mine
                .iter()
                .filter(|r| r.outcome.result.reason != engine::EndReason::TurnLimit)
                .map(|r| place_score(r.placement, n))
                .collect();
            AgentSummary {
                label: a.label.clone(),
                games: mine.len(),
                wins: mine.iter().filter(|r| r.placement == 0 && r.outcome.result.winner.is_some()).count(),
                mean_score: mean,
                stderr: se,
                draw_score: draw_mean,
                draw_stderr: draw_se,
                decisive_score: mean_se(&decisive).0,
                decisive_games: decisive.len(),
                mean_time_ms_per_game: mine.iter().map(|r| r.outcome.agent_time_us[r.seat] as f64).sum::<f64>()
                    / g
                    / 1000.0,
            }
        })
        .collect();
    out.sort_by(|a, b| b.mean_score.partial_cmp(&a.mean_score).unwrap());
    out
}
