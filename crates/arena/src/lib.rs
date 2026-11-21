//! Running games: a single match (optionally writing a JSONL log) and parallel tournaments.

use ai::{ActContext, Agent, AgentSpec};
use engine::rng::{mix, streams};
use engine::{GameResult, GameState, Map, PlayerId, RngDice, RulesConfig};
use rayon::prelude::*;
use serde_json::json;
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

#[derive(Debug, Clone)]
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
            .map(|(i, a)| json!({"seat": i, "name": format!("{}#{i}", labels[i]), "agent": a.kind(), "config": a.config()}))
            .collect();
        write_line(w, &json!({"type": "header", "version": 1, "ruleset": "risk", "map_id": spec.map.def.id,
            "map_file": spec.map_file, "seed": spec.seed, "rules": *spec.rules, "players": players}))?;
        write_line(w, &json!({"type": "setup", "owner": state.owner, "armies": state.armies,
            "current": state.current, "phase": state.phase.name()}))?;
    }

    let ctx = ActContext { trace: trace && log.is_some(), ..Default::default() };
    let mut legal = Vec::new();
    let mut events = Vec::new();
    let mut decisions = 0u64;
    let mut agent_time_us = vec![0u64; n as usize];
    while !state.is_over() {
        state.legal_actions_into(&mut legal);
        let seat = state.current;
        let (turn, round, phase) = (state.turn, state.round, state.phase.name());
        let t0 = Instant::now();
        let decision = agents[seat as usize].act(state.observe(seat), &legal, &ctx);
        agent_time_us[seat as usize] += t0.elapsed().as_micros() as u64;
        events.clear();
        state
            .apply(decision.action, &mut dice, &mut events)
            .map_err(|error| MatchError::Illegal { seat, error })?;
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
                write_line(w, &json!({"type": "turn_end", "turn": turn, "round": round, "player": seat,
                    "territories": st.territories, "armies": st.armies, "cards": st.cards,
                    "income": st.income, "alive": st.alive}))?;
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
/// subset) and plays it in every seat rotation with the same seed (duplicate format), so the
/// deal and seat-order advantage cancel out.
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
            for rotation in 0..spec.players {
                let seats = (0..spec.players).map(|s| lineup[(s + rotation) % spec.players]).collect();
                jobs.push(Job { id: jobs.len(), map_index: mi, deal, rotation, seed, seats });
            }
        }
    }
    jobs
}

pub fn run_job(spec: &TournamentSpec, job: &Job) -> Result<Vec<SeatResult>, String> {
    let m = &spec.maps[job.map_index];
    let ms = MatchSpec { map: m.map.clone(), map_file: Some(m.file.clone()), rules: spec.rules.clone(), seed: job.seed };
    let mut agents: Vec<Box<dyn Agent>> =
        job.seats.iter().map(|&a| ai::build_agent(&spec.agents[a])).collect::<Result<_, _>>()?;
    let labels: Vec<String> = job.seats.iter().map(|&a| spec.agents[a].label.clone()).collect();
    let outcome = if let Some(dir) = &spec.log_dir {
        let path = dir.join(format!("game-{:05}-{}-d{}-r{}.jsonl", job.id, m.map.def.id, job.deal, job.rotation));
        let mut w = io::BufWriter::new(std::fs::File::create(&path).map_err(|e| e.to_string())?);
        play_match(&ms, &mut agents, &labels, Some(&mut w), spec.trace)
    } else {
        play_match(&ms, &mut agents, &labels, None, false)
    }
    .map_err(|e| format!("job {}: {e}", job.id))?;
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

/// Per-agent summary: games, wins, mean score (1 for first place down to 0 for last), with a
/// standard error.
pub struct AgentSummary {
    pub label: String,
    pub games: usize,
    pub wins: usize,
    pub mean_score: f64,
    pub stderr: f64,
    pub mean_time_ms_per_game: f64,
}

pub fn summarise(spec: &TournamentSpec, rows: &[SeatResult]) -> Vec<AgentSummary> {
    let n = spec.players as f64;
    let mut out: Vec<AgentSummary> = spec
        .agents
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let mine: Vec<&SeatResult> = rows.iter().filter(|r| r.agent == i).collect();
            let scores: Vec<f64> = mine.iter().map(|r| (n - 1.0 - r.placement as f64) / (n - 1.0)).collect();
            let g = scores.len().max(1) as f64;
            let mean = scores.iter().sum::<f64>() / g;
            let var = scores.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / (g - 1.0).max(1.0);
            AgentSummary {
                label: a.label.clone(),
                games: mine.len(),
                wins: mine.iter().filter(|r| r.placement == 0 && r.outcome.result.winner.is_some()).count(),
                mean_score: mean,
                stderr: (var / g).sqrt(),
                mean_time_ms_per_game: mine.iter().map(|r| r.outcome.agent_time_us[r.seat] as f64).sum::<f64>()
                    / g
                    / 1000.0,
            }
        })
        .collect();
    out.sort_by(|a, b| b.mean_score.partial_cmp(&a.mean_score).unwrap());
    out
}
