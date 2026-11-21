use ai::{build_agent, Agent, AgentSpec};
use arena::*;
use clap::{Parser, Subcommand};
use engine::mapgen::{self, MapGenConfig};
use engine::{GameState, Map, RngDice, RulesConfig};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

#[derive(Parser)]
#[command(name = "arena", about = "Play, benchmark and run tournaments for the strategy game AI")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Play one game and write a JSONL log.
    Play {
        #[arg(long, default_value = "maps/twin-seas.json")]
        map: PathBuf,
        /// Agent spec per seat, e.g. --agent greedy --agent random --agent 'greedy:attack_threshold=0.8'
        #[arg(long = "agent", required = true)]
        agents: Vec<String>,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[arg(long, default_value = "runs/sample/game.jsonl")]
        out: PathBuf,
        /// Include agents' decision traces in the log.
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        trace: bool,
        /// Rules config as JSON (fields from RulesConfig; missing fields use defaults).
        #[arg(long)]
        rules: Option<String>,
    },
    /// Run a duplicate-format tournament across maps, in parallel.
    Tournament {
        #[arg(long = "map", required = true)]
        maps: Vec<PathBuf>,
        #[arg(long = "agent", required = true)]
        agents: Vec<String>,
        #[arg(long, default_value_t = 4)]
        players: usize,
        /// Deals per map (each is played in every seat rotation).
        #[arg(long, default_value_t = 25)]
        deals: usize,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[arg(long, default_value = "runs/tournament")]
        out: PathBuf,
        /// Also write a log per game (to <out>/logs).
        #[arg(long)]
        logs: bool,
        #[arg(long)]
        threads: Option<usize>,
        #[arg(long)]
        rules: Option<String>,
    },
    /// Measure engine throughput.
    Bench {
        #[arg(long, default_value = "maps/twin-seas.json")]
        map: PathBuf,
        #[arg(long, default_value = "random")]
        agent: String,
        #[arg(long, default_value_t = 4)]
        players: usize,
        #[arg(long, default_value_t = 2000)]
        games: usize,
    },
    /// Generate a procedural map.
    Mapgen {
        #[arg(long, default_value_t = 40)]
        territories: usize,
        #[arg(long, default_value_t = 6)]
        regions: usize,
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[arg(long)]
        out: PathBuf,
    },
}

fn load_map(p: &Path) -> Arc<Map> {
    Arc::new(Map::load(p).unwrap_or_else(|e| panic!("loading {}: {e}", p.display())))
}

fn parse_rules(s: &Option<String>) -> Arc<RulesConfig> {
    Arc::new(match s {
        Some(j) => serde_json::from_str(j).unwrap_or_else(|e| panic!("bad --rules: {e}")),
        None => RulesConfig::default(),
    })
}

fn specs(agents: &[String]) -> Vec<AgentSpec> {
    agents.iter().map(|a| AgentSpec::parse(a).unwrap_or_else(|e| panic!("{e}"))).collect()
}

fn main() {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Play { map, agents, seed, out, trace, rules } => {
            let specs = specs(&agents);
            let mut built: Vec<Box<dyn Agent>> =
                specs.iter().map(|s| build_agent(s).unwrap_or_else(|e| panic!("{e}"))).collect();
            let labels: Vec<String> = specs.iter().map(|s| s.label.clone()).collect();
            let ms = MatchSpec {
                map: load_map(&map),
                map_file: Some(map.to_string_lossy().into_owned()),
                rules: parse_rules(&rules),
                seed,
            };
            if let Some(dir) = out.parent() {
                std::fs::create_dir_all(dir).unwrap();
            }
            let mut w = std::io::BufWriter::new(std::fs::File::create(&out).unwrap());
            let o = play_match(&ms, &mut built, &labels, Some(&mut w), trace).unwrap();
            println!(
                "{:?} after {} turns ({} rounds, {} decisions). Placements: {}",
                o.result.reason,
                o.result.turns,
                o.result.rounds,
                o.decisions,
                o.result.placements.iter().map(|&p| labels[p as usize].as_str()).collect::<Vec<_>>().join(" > ")
            );
            println!("log: {}", out.display());
        }
        Cmd::Tournament { maps, agents, players, deals, seed, out, logs, threads, rules } => {
            if let Some(t) = threads {
                rayon::ThreadPoolBuilder::new().num_threads(t).build_global().unwrap();
            }
            let spec = TournamentSpec {
                maps: maps
                    .iter()
                    .map(|p| NamedMap { file: p.to_string_lossy().into_owned(), map: load_map(p) })
                    .collect(),
                agents: specs(&agents),
                players,
                deals,
                seed,
                rules: parse_rules(&rules),
                log_dir: logs.then(|| out.join("logs")),
                trace: logs,
            };
            for a in &spec.agents {
                build_agent(a).unwrap_or_else(|e| panic!("{e}"));
            }
            let jobs = schedule(&spec);
            std::fs::create_dir_all(&out).unwrap();
            let t0 = Instant::now();
            let rows = run_tournament(&spec, &jobs).unwrap_or_else(|e| panic!("{e}"));
            let secs = t0.elapsed().as_secs_f64();
            write_results_csv(&out.join("results.csv"), &spec, &rows).unwrap();
            let turn_limited = jobs.len()
                - rows.iter().filter(|r| r.seat == 0 && r.outcome.result.winner.is_some()).count();
            println!(
                "{} games on {} maps in {:.2}s ({:.0} games/s), {} hit the turn limit",
                jobs.len(),
                spec.maps.len(),
                secs,
                jobs.len() as f64 / secs,
                turn_limited
            );
            println!("{:<40} {:>6} {:>6} {:>8} {:>7} {:>10}", "agent", "games", "wins", "score", "±se", "ms/game");
            for s in summarise(&spec, &rows) {
                println!(
                    "{:<40} {:>6} {:>6} {:>8.3} {:>7.3} {:>10.2}",
                    s.label, s.games, s.wins, s.mean_score, s.stderr, s.mean_time_ms_per_game
                );
            }
            println!("results: {}", out.join("results.csv").display());
        }
        Cmd::Bench { map, agent, players, games } => bench(load_map(&map), &agent, players, games),
        Cmd::Mapgen { territories, regions, seed, out } => {
            let cfg = MapGenConfig { territories, regions, ..Default::default() };
            let m = mapgen::generate(&cfg, seed).expect("generator produced invalid map");
            std::fs::write(&out, serde_json::to_string_pretty(&m.def).unwrap()).unwrap();
            println!("wrote {} ({} territories, {} regions, {} edges)", out.display(), territories, regions, m.def.adjacency.len());
        }
    }
}

fn bench(map: Arc<Map>, agent: &str, players: usize, games: usize) {
    let rules = Arc::new(RulesConfig::default());
    let spec = AgentSpec::parse(agent).unwrap();
    let run = |seed: u64| {
        let ms = MatchSpec { map: map.clone(), map_file: None, rules: rules.clone(), seed };
        let mut agents: Vec<Box<dyn Agent>> = (0..players).map(|_| build_agent(&spec).unwrap()).collect();
        play_silent(&ms, &mut agents).unwrap()
    };

    // Primitive operations on a mid-game state.
    let mut s = GameState::new(map.clone(), rules.clone(), players as u8, 7);
    let mut dice = RngDice::for_game(7);
    let mut r = engine::Rng::new(3);
    for _ in 0..200 {
        if s.is_over() {
            break;
        }
        let legal = s.legal_actions();
        s.apply(*r.choose(&legal).unwrap(), &mut dice, &mut ()).unwrap();
    }
    let n = 1_000_000;
    let t0 = Instant::now();
    let mut acc = 0usize;
    for _ in 0..n {
        acc += std::hint::black_box(s.clone()).armies.len();
    }
    let clone_ns = t0.elapsed().as_nanos() as f64 / n as f64;
    let mut buf = Vec::new();
    let t0 = Instant::now();
    for _ in 0..n {
        std::hint::black_box(&s).legal_actions_into(&mut buf);
        acc += buf.len();
    }
    let legal_ns = t0.elapsed().as_nanos() as f64 / n as f64;
    std::hint::black_box(acc);
    println!("state clone: {clone_ns:.0} ns, legal_actions ({} actions, phase {}): {legal_ns:.0} ns", buf.len(), s.phase.name());

    // Whole games, single thread.
    let t0 = Instant::now();
    let single = games.min(500);
    let decisions: u64 = (0..single as u64).map(|g| run(g).decisions).sum();
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "1 thread : {single} games ({agent} x{players}) in {secs:.2}s = {:.0} games/s, {:.2}M decisions/s, {:.0} decisions/game",
        single as f64 / secs,
        decisions as f64 / secs / 1e6,
        decisions as f64 / single as f64
    );

    // Whole games, all threads.
    let t0 = Instant::now();
    let decisions: u64 = (0..games as u64).into_par_iter().map(|g| run(g).decisions).sum();
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "{:>2} threads: {games} games in {secs:.2}s = {:.0} games/s, {:.2}M decisions/s",
        rayon::current_num_threads(),
        games as f64 / secs,
        decisions as f64 / secs / 1e6
    );
}
