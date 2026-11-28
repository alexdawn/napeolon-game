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
        /// Rules config as JSON (fields from RulesConfig; missing fields from the standard rules,
        /// which have fixed cards: pass {"card_bonus":"escalating"} for escalating).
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
        /// Reuse games an interrupted run already finished in <out>/logs, and play only the
        /// rest (implies --logs). Results are the same as an uninterrupted run.
        #[arg(long)]
        resume: bool,
        /// Leave decision traces out of the logs (smaller, faster; fine for outcome and
        /// attitude analysis).
        #[arg(long)]
        no_trace: bool,
        #[arg(long)]
        threads: Option<usize>,
        /// Rules config as JSON, as for `play` (fixed cards unless card_bonus is given).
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
    /// Time MCTS search on fixed mid-game positions: µs per iteration and depth stats.
    SearchBench {
        #[arg(long, default_value = "maps/twin-seas.json")]
        map: PathBuf,
        /// MCTS specs to compare (kind must be `mcts`).
        #[arg(long = "agent", required = true)]
        agents: Vec<String>,
        /// Positions sampled from greedy self-play games.
        #[arg(long, default_value_t = 200)]
        positions: usize,
        #[arg(long, default_value_t = 4)]
        players: usize,
    },
    /// Rebuild positions from game logs and write per-player position features (rows.csv) and
    /// per-game metadata (games.csv), for fitting an evaluation (tools/fit_eval.py).
    Features {
        /// Log files, or directories searched for *.jsonl and *.jsonl.gz (recursively).
        #[arg(required = true)]
        logs: Vec<PathBuf>,
        /// Snapshot every this many player-turns.
        #[arg(long, default_value_t = 4)]
        every: u32,
        #[arg(long, default_value = "runs/features")]
        out: PathBuf,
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
        /// Generate an archipelago instead (islands joined only by sea zones); uses --islands
        /// and --per-island, not --territories/--regions.
        #[arg(long)]
        archipelago: bool,
        #[arg(long, default_value_t = 5)]
        islands: usize,
        #[arg(long, default_value_t = 6)]
        per_island: usize,
    },
}

fn load_map(p: &Path) -> Arc<Map> {
    Arc::new(Map::load(p).unwrap_or_else(|e| panic!("loading {}: {e}", p.display())))
}

fn parse_rules(s: &Option<String>) -> Arc<RulesConfig> {
    Arc::new(match s {
        // A preset name or a JSON object; JSON fields missing come from the standard rules
        // (fixed cards), see RulesConfig::parse_arg.
        Some(j) => RulesConfig::parse_arg(j).unwrap_or_else(|e| panic!("bad --rules: {e}")),
        None => RulesConfig::standard(),
    })
}

/// Seats of the rules' scenario on `map`: (all seats, major seats), if the setup is a scenario.
fn scenario_seats(map: &Map, rules: &RulesConfig) -> Option<(usize, usize)> {
    if rules.setup != engine::rules::SetupMode::Scenario {
        return None;
    }
    let sc = map.scenario(rules.scenario.as_deref()).unwrap_or_else(|| panic!("map {} has no scenario {:?}", map.def.id, rules.scenario));
    Some((sc.seats(), sc.majors()))
}

fn specs(agents: &[String]) -> Vec<AgentSpec> {
    agents.iter().map(|a| AgentSpec::parse(a).unwrap_or_else(|e| panic!("{e}"))).collect()
}

fn main() {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Play { map, agents, seed, out, trace, rules } => {
            let mut specs = specs(&agents);
            let ms = MatchSpec {
                map: load_map(&map),
                map_file: Some(map.to_string_lossy().into_owned()),
                rules: parse_rules(&rules),
                seed,
            };
            // A scenario's minor seats are filled with `minor` agents when only the majors
            // are given.
            if let Some((all, majors)) = scenario_seats(&ms.map, &ms.rules) {
                if specs.len() == majors {
                    specs.extend((majors..all).map(|_| AgentSpec::parse("minor").unwrap()));
                }
            }
            let mut built: Vec<Box<dyn Agent>> =
                specs.iter().map(|s| build_agent(s).unwrap_or_else(|e| panic!("{e}"))).collect();
            let labels: Vec<String> = specs.iter().map(|s| s.label.clone()).collect();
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
        Cmd::Tournament { maps, agents, players, deals, seed, out, logs, resume, no_trace, threads, rules } => {
            let logs = logs || resume;
            if let Some(t) = threads {
                rayon::ThreadPoolBuilder::new().num_threads(t).build_global().unwrap();
            }
            let maps: Vec<NamedMap> =
                maps.iter().map(|p| NamedMap { file: p.to_string_lossy().into_owned(), map: load_map(p) }).collect();
            let rules = parse_rules(&rules);
            // Scenarios: the players are the major powers (minor seats are added per game).
            let players = match maps.first().and_then(|m| scenario_seats(&m.map, &rules)) {
                Some((_, majors)) => {
                    if players != majors {
                        println!("scenario: {majors} major seats (--players {players} ignored)");
                    }
                    majors
                }
                None => players,
            };
            let spec = TournamentSpec {
                maps,
                agents: specs(&agents),
                players,
                deals,
                seed,
                rules,
                log_dir: logs.then(|| out.join("logs")),
                trace: logs && !no_trace,
                resume,
            };
            for a in &spec.agents {
                build_agent(a).unwrap_or_else(|e| panic!("{e}"));
            }
            let jobs = schedule(&spec);
            std::fs::create_dir_all(&out).unwrap();
            if resume {
                let done = jobs.iter().filter(|j| job_looks_finished(&spec, j)).count();
                println!("resuming: about {done} of {} games already finished", jobs.len());
            }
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
            // score: turn-limit games ranked by adjudication; draw: turn-limit games as a draw
            // among the survivors; decisive: conquest and sudden-death games only (count in brackets).
            println!(
                "{:<40} {:>6} {:>6} {:>8} {:>7} {:>10} {:>7} {:>7} {:>8} {:>6}",
                "agent", "games", "wins", "score", "±se", "ms/game", "draw", "±se", "decisive", "(n)"
            );
            for s in summarise(&spec, &rows) {
                println!(
                    "{:<40} {:>6} {:>6} {:>8.3} {:>7.3} {:>10.2} {:>7.3} {:>7.3} {:>8.3} {:>6}",
                    s.label,
                    s.games,
                    s.wins,
                    s.mean_score,
                    s.stderr,
                    s.mean_time_ms_per_game,
                    s.draw_score,
                    s.draw_stderr,
                    s.decisive_score,
                    s.decisive_games
                );
            }
            println!("results: {}", out.join("results.csv").display());
        }
        Cmd::Bench { map, agent, players, games } => bench(load_map(&map), &agent, players, games),
        Cmd::SearchBench { map, agents, positions, players } => search_bench(load_map(&map), &agents, positions, players),
        Cmd::Features { logs, every, out } => dump_features(&logs, every, &out),
        Cmd::Mapgen { territories, regions, seed, out, archipelago, islands, per_island } if archipelago => {
            let _ = (territories, regions);
            let cfg = mapgen::ArchipelagoConfig { islands, per_island, ..Default::default() };
            let m = mapgen::archipelago(&cfg, seed).expect("generator produced invalid map");
            std::fs::write(&out, serde_json::to_string_pretty(&m.def).unwrap()).unwrap();
            println!(
                "wrote {} ({} islands of {} territories, {} seas)",
                out.display(),
                islands,
                per_island,
                m.def.seas.len()
            );
        }
        Cmd::Mapgen { territories, regions, seed, out, .. } => {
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

/// Positions with a real choice (more than one legal action), sampled every few decisions from
/// greedy self-play.
fn sample_positions(map: &Arc<Map>, players: usize, count: usize) -> Vec<GameState> {
    let rules = Arc::new(RulesConfig::default());
    let greedy = ai::greedy::GreedyAgent::new(Default::default());
    let mut out = Vec::new();
    let mut seed = 0;
    while out.len() < count {
        seed += 1;
        let mut s = GameState::new(map.clone(), rules.clone(), players as u8, seed);
        let mut dice = RngDice::for_game(seed);
        let mut k = 0u64;
        while !s.is_over() && out.len() < count && s.turn < 200 {
            let legal = s.legal_actions();
            if s.turn > players as u32 && legal.len() > 1 && k.is_multiple_of(7) {
                out.push(s.clone());
            }
            k += 1;
            s.apply(greedy.choose(&s, &legal), &mut dice, &mut ()).unwrap();
        }
    }
    out
}

fn search_bench(map: Arc<Map>, agents: &[String], positions: usize, players: usize) {
    use ai::mcts::{MctsAgent, MctsConfig};
    let states = sample_positions(&map, players, positions);
    println!("{} positions from greedy self-play on {}", states.len(), map.def.id);
    policy_costs(&states);
    println!(
        "{:<60} {:>9} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "agent", "us/iter", "ms/dec", "depth", "turns", "maxturn", "horizon"
    );
    for spec in specs(agents) {
        assert_eq!(spec.kind, "mcts", "search-bench only times mcts agents");
        let cfg: MctsConfig = serde_json::from_value(serde_json::Value::Object(spec.params.clone())).unwrap();
        let mut agent = MctsAgent::new(cfg);
        let ctx = ai::ActContext::default();
        let (mut it, mut us, mut depth, mut turns, mut maxt, mut hor) = (0u64, 0u64, 0.0, 0.0, 0.0, 0.0);
        for (i, s) in states.iter().enumerate() {
            agent.new_game(s.current, s, i as u64);
            let legal = s.legal_actions();
            agent.act(s.observe(s.current), &legal, &ctx);
            let st = agent.game_stats.last().unwrap();
            it += st.iterations;
            us += st.time_us;
            depth += st.mean_tree_depth;
            turns += st.mean_tree_turns;
            maxt += st.max_tree_turns as f64;
            hor += st.mean_horizon_turns;
        }
        let n = states.len() as f64;
        println!(
            "{:<60} {:>9.2} {:>8.2} {:>8.2} {:>8.2} {:>8.2} {:>8.2}",
            spec.label,
            us as f64 / it as f64,
            us as f64 / n / 1000.0,
            depth / n,
            turns / n,
            maxt / n,
            hor / n
        );
    }
}

/// Per-call cost of the pieces of a rollout step, averaged over the sampled positions (a
/// stand-in for a profiler where `perf` isn't available).
fn policy_costs(states: &[GameState]) {
    use ai::baseline::AggressiveAgent;
    use ai::greedy::GreedyAgent;
    let greedy = GreedyAgent::new(Default::default());
    let quiet = ai::ActContext::default();
    let legal: Vec<Vec<engine::Action>> = states.iter().map(|s| s.legal_actions()).collect();
    let reps = 200;
    let time = |name: &str, f: &mut dyn FnMut(usize) -> usize| {
        let t0 = Instant::now();
        let mut acc = 0usize;
        for _ in 0..reps {
            for i in 0..states.len() {
                acc = acc.wrapping_add(f(i));
            }
        }
        std::hint::black_box(acc);
        println!("  {name:<28} {:>8.0} ns/call", t0.elapsed().as_nanos() as f64 / (reps * states.len()) as f64);
    };
    let mut buf = Vec::new();
    let mut scores = Vec::new();
    println!("per-call costs (mean over positions, {:.1} legal actions):", legal.iter().map(|l| l.len()).sum::<usize>() as f64 / states.len() as f64);
    time("state clone", &mut |i| states[i].clone().armies.len());
    time("legal_actions", &mut |i| {
        states[i].legal_actions_into(&mut buf);
        buf.len()
    });
    time("aggressive act", &mut |i| {
        let s = &states[i];
        matches!(AggressiveAgent.act(s.observe(s.current), &legal[i], &quiet).action, engine::Action::EndTurn) as usize
    });
    time("greedy choose", &mut |i| matches!(greedy.choose(&states[i], &legal[i]), engine::Action::EndTurn) as usize);
    time("greedy score_actions", &mut |i| {
        greedy.score_actions(&states[i], &legal[i], &mut scores);
        scores.len()
    });
}

fn find_logs(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(p).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for e in entries {
            find_logs(&e, out);
        }
    } else if arena::is_log_file(p) {
        out.push(p.to_path_buf());
    }
}

fn dump_features(inputs: &[PathBuf], every: u32, out: &Path) {
    use arena::features::{game_rows, games_header, rows_header};
    use std::io::Write;
    let mut files = Vec::new();
    for p in inputs {
        find_logs(p, &mut files);
    }
    let t0 = Instant::now();
    let done = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<_> = files
        .par_iter()
        .map(|f| {
            let r = game_rows(f, every);
            let k = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if k % 500 == 0 {
                eprintln!("{k}/{} logs, {:.0}s", files.len(), t0.elapsed().as_secs_f64());
            }
            r
        })
        .collect();
    std::fs::create_dir_all(out).unwrap();
    let mut games = std::io::BufWriter::new(std::fs::File::create(out.join("games.csv")).unwrap());
    let mut rows = std::io::BufWriter::new(std::fs::File::create(out.join("rows.csv")).unwrap());
    writeln!(games, "{}", games_header(8)).unwrap();
    writeln!(rows, "{}", rows_header()).unwrap();
    let (mut ok, mut nrows) = (0usize, 0usize);
    for (f, r) in files.iter().zip(results) {
        match r {
            Ok(g) => {
                writeln!(games, "{ok},{}", g.meta).unwrap();
                let id = ok.to_string();
                for row in &g.rows {
                    writeln!(rows, "{}", row.replacen("{game}", &id, 1)).unwrap();
                }
                nrows += g.rows.len();
                ok += 1;
            }
            Err(e) => eprintln!("skipping {}: {e}", f.display()),
        }
    }
    println!(
        "{ok} of {} games, {nrows} rows in {:.1}s -> {}",
        files.len(),
        t0.elapsed().as_secs_f64(),
        out.display()
    );
}
