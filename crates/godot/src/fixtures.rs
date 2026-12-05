//! Fresh game logs from the current engine, for the replay tests and the Godot checks
//! (`replay_fixtures` binary, run by tools/godot_check.sh). Old sample logs may no longer
//! re-simulate (the rules changed since), so the engine comparison uses these.

use arena::{play_match, MatchSpec};
use engine::{Map, RulesConfig};
use std::path::Path;
use std::sync::Arc;

/// Napoleonic rules used for the fixtures: marshals, army battles, unit types and forage.
pub const NAPOLEONIC_RULES: &str =
    r#"{"marshals":{"enabled":true},"battles":{"enabled":true},"units":{"enabled":true},"forage":{"enabled":true}}"#;

pub struct Fixture {
    pub name: &'static str,
    /// Relative to the repository root, as logs record it.
    pub map_file: &'static str,
    pub rules: &'static str,
    pub agents: &'static [&'static str],
    pub seed: u64,
    pub gzip: bool,
}

pub const FIXTURES: &[Fixture] = &[
    Fixture { name: "classic", map_file: "maps/twin-seas.json", rules: "{}", agents: &["greedy", "greedy", "random"], seed: 7, gzip: true },
    // Invasion plans off: `greedy_invasion` overflows a u32 in debug builds (armies - 1 on an
    // empty coast); see docs/godot-plan.md, M2 findings.
    Fixture {
        name: "naval",
        map_file: "maps/twin-seas-naval.json",
        rules: "{}",
        agents: &["greedy:invasions=false", "greedy:invasions=false", "greedy:invasions=false"],
        seed: 9,
        gzip: false,
    },
    Fixture {
        name: "napoleonic",
        map_file: "maps/twin-seas.json",
        rules: NAPOLEONIC_RULES,
        agents: &["greedy", "greedy", "greedy"],
        seed: 3,
        gzip: false,
    },
    Fixture {
        name: "europe-napoleonic",
        map_file: "maps/europe-napoleonic.json",
        rules: NAPOLEONIC_RULES,
        agents: &["greedy", "greedy", "greedy", "greedy"],
        seed: 5,
        gzip: true,
    },
    // The Europe 1805 preset (balance round: fortresses, treaties, scaled income, nation
    // mechanics; phase 4 naval), short game; minors and rebels get their own agents.
    Fixture {
        name: "europe-preset",
        map_file: "maps/europe-naval.json",
        rules: r#"{"preset":"napoleonic-europe","scenario_rules":{"length":"short"}}"#,
        agents: &["greedy", "greedy", "greedy", "greedy", "greedy", "greedy", "greedy"],
        seed: 2,
        gzip: true,
    },
];

impl Fixture {
    pub fn file_name(&self) -> String {
        format!("{}.jsonl{}", self.name, if self.gzip { ".gz" } else { "" })
    }

    /// Play the game (maps resolved under `root`) and return the log text.
    pub fn play(&self, root: &Path) -> Result<String, String> {
        let map = Arc::new(Map::load(&root.join(self.map_file)).map_err(|e| format!("{}: {e}", self.map_file))?);
        let rules: RulesConfig = if self.rules.contains("\"preset\"") {
            RulesConfig::parse_arg(self.rules).map_err(|e| format!("rules: {e}"))?
        } else {
            serde_json::from_str(self.rules).map_err(|e| format!("rules: {e}"))?
        };
        let mut specs: Vec<ai::AgentSpec> = self.agents.iter().map(|a| ai::AgentSpec::parse(a)).collect::<Result<_, _>>()?;
        // A scenario's minor and rebel seats get `minor` agents, as the arena does.
        if rules.setup == engine::rules::SetupMode::Scenario {
            if let Some(sc) = map.scenario(rules.scenario.as_deref()) {
                if specs.len() == sc.majors() {
                    specs.extend((sc.majors()..sc.seats()).map(|_| ai::AgentSpec::parse("minor").unwrap()));
                }
            }
        }
        let mut agents: Vec<Box<dyn ai::Agent>> = specs.iter().map(ai::build_agent).collect::<Result<_, _>>()?;
        let labels: Vec<String> = specs.iter().map(|s| s.label.clone()).collect();
        let spec = MatchSpec { map, map_file: Some(self.map_file.to_string()), rules: Arc::new(rules), seed: self.seed };
        let mut out = Vec::new();
        play_match(&spec, &mut agents, &labels, Some(&mut out), true).map_err(|e| format!("{e:?}"))?;
        String::from_utf8(out).map_err(|e| e.to_string())
    }

    /// Write the log to `dir` (gzipped if `gzip`), returning its path.
    pub fn write(&self, text: &str, dir: &Path) -> std::io::Result<std::path::PathBuf> {
        use std::io::Write;
        let path = dir.join(self.file_name());
        let f = std::fs::File::create(&path)?;
        if self.gzip {
            let mut enc = flate2::write::GzEncoder::new(f, flate2::Compression::fast());
            enc.write_all(text.as_bytes())?;
            enc.finish()?;
        } else {
            std::io::BufWriter::new(f).write_all(text.as_bytes())?;
        }
        Ok(path)
    }
}

/// A greedy seat with a diplomacy script for the march-through check: seat `a` offers military
/// access to `b` (12 rounds) whenever it may and levels its marshals up in movement (marching
/// through takes two marches); `b` accepts `a`'s offers. Everyone else plays greedy.
struct AccessScript {
    inner: Box<dyn ai::Agent>,
    me: u8,
    a: u8,
    b: u8,
}

impl ai::Agent for AccessScript {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn config(&self) -> serde_json::Value {
        self.inner.config()
    }
    fn new_game(&mut self, seat: engine::PlayerId, state: &engine::GameState, seed: u64) {
        self.inner.new_game(seat, state, seed)
    }
    fn act(&mut self, obs: engine::Observation, legal: &[engine::Action], ctx: &ai::ActContext) -> ai::Decision {
        use engine::politics::TreatyKind;
        use engine::Action;
        let pick = |f: &dyn Fn(&Action) -> bool| legal.iter().copied().find(|x| f(x));
        if self.me == self.b {
            if let Some(x) = pick(&|x| matches!(x, Action::Respond { from, accept: true } if *from == self.a)) {
                return ai::Decision::new(x);
            }
        }
        if self.me == self.a {
            if pick(&|x| matches!(x, Action::Offer { to, deal: TreatyKind::Access, .. } if *to == self.b)).is_some() {
                return ai::Decision::new(Action::Offer { to: self.b, deal: TreatyKind::Access, rounds: engine::politics::MAX_OFFER_ROUNDS, payment: 0 });
            }
            if let Some(x) = pick(&|x| matches!(x, Action::LevelUp { skill: engine::Skill::Movement, .. })) {
                return ai::Decision::new(x);
            }
        }
        self.inner.act(obs, legal, ctx)
    }
    fn notify(&mut self, events: &[engine::Event]) {
        self.inner.notify(events)
    }
    fn end_game(&mut self, result: &engine::GameResult) {
        self.inner.end_game(result)
    }
}

/// Positions in [`march_through_game`]'s log for `GameSession.start_fork` (the number of
/// actions replayed before the seat is handed to a human).
pub struct MarchThroughGame {
    pub log: String,
    /// `seat` acts in an attack phase with a legal `march_through` to a territory no plain
    /// march reaches.
    pub march_index: usize,
    pub seat: u8,
    /// Right after `seat`'s first access offer to `partner`: `partner` must answer it.
    pub offer_index: usize,
    pub partner: u8,
}

/// The diplomacy check's positions (`godot/tests/play_check.gd`): a Europe preset game (short)
/// where `a` offers military access to `b`, which accepts, and later marches through. Tries a
/// few seeds and pairs; `None` if none has such a position.
pub fn march_through_game(root: &Path) -> Option<MarchThroughGame> {
    let map_file = "maps/europe-naval.json";
    let map = Arc::new(Map::load(&root.join(map_file)).ok()?);
    let rules = RulesConfig::parse_arg(r#"{"preset":"napoleonic-europe","scenario_rules":{"length":"short"}}"#).ok()?;
    let sc = map.scenario(rules.scenario.as_deref())?;
    let (majors, seats) = (sc.majors(), sc.seats());
    for (seed, a, b) in [(1u64, 2u8, 3u8), (2, 3, 2), (3, 0, 3), (4, 4, 3), (5, 2, 6), (6, 4, 2)] {
        let mut agents: Vec<Box<dyn ai::Agent>> = Vec::new();
        let mut labels = Vec::new();
        for i in 0..seats {
            let spec = ai::AgentSpec::parse(if i < majors { "greedy" } else { "minor" }).ok()?;
            let inner = ai::build_agent(&spec).ok()?;
            labels.push(spec.label.clone());
            agents.push(if i < majors { Box::new(AccessScript { inner, me: i as u8, a, b }) } else { inner });
        }
        let spec = MatchSpec { map: map.clone(), map_file: Some(map_file.to_string()), rules: Arc::new(rules.clone()), seed };
        let mut out = Vec::new();
        if play_match(&spec, &mut agents, &labels, Some(&mut out), false).is_err() {
            continue;
        }
        let text = String::from_utf8(out).ok()?;
        let mut s = engine::GameState::new(map.clone(), Arc::new(rules.clone()), seats as u8, seed);
        let mut dice = engine::RngDice::for_game(seed);
        let mut k = 0;
        let mut offer_index = None;
        for l in text.lines() {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            if v["type"] != "action" {
                continue;
            }
            // A march through to a territory the army can't reach by a plain march.
            let legal = if s.actor() == a && s.phase == engine::Phase::Attack { s.legal_actions() } else { Vec::new() };
            let only_through = legal.iter().any(|x| match *x {
                engine::Action::MarchThrough { marshal, to, .. } => !legal.contains(&engine::Action::MarchArmy { marshal, to }),
                _ => false,
            });
            if only_through {
                let offer_index = offer_index?;
                return Some(MarchThroughGame { log: text, march_index: k, seat: a, offer_index, partner: b });
            }
            let act: engine::Action = serde_json::from_value(v["action"].clone()).ok()?;
            s.apply(act, &mut dice, &mut ()).ok()?;
            k += 1;
            if offer_index.is_none() && matches!(act, engine::Action::Offer { to, .. } if to == b) && s.actor() == b {
                offer_index = Some(k);
            }
        }
    }
    None
}

/// A position in a greedy Europe preset game for `GameSession.start_fork`: `seat` is the
/// actor after the first `index` actions of `log`.
pub struct ForkPosition {
    pub log: String,
    pub index: usize,
    pub seat: u8,
    pub seed: u64,
}

/// Plays greedy Europe preset games (seeds in `seeds`, the one known to hit first: the Godot
/// check builds these in debug) and returns the first position where
/// `want(state)` gives a seat (the actor to hand to a human). For the play check's scripted
/// scenarios, so they don't depend on a random trajectory reaching them.
pub fn find_position(root: &Path, rules: &str, seeds: &[u64], want: &dyn Fn(&engine::GameState) -> Option<u8>) -> Option<ForkPosition> {
    let map_file = "maps/europe-naval.json";
    let map = Arc::new(Map::load(&root.join(map_file)).ok()?);
    let rules = RulesConfig::parse_arg(rules).ok()?;
    let sc = map.scenario(rules.scenario.as_deref())?;
    let (majors, seats) = (sc.majors(), sc.seats());
    for &seed in seeds {
        let mut agents: Vec<Box<dyn ai::Agent>> = Vec::new();
        let mut labels = Vec::new();
        for i in 0..seats {
            let spec = ai::AgentSpec::parse(if i < majors { "greedy" } else { "minor" }).ok()?;
            labels.push(spec.label.clone());
            agents.push(ai::build_agent(&spec).ok()?);
        }
        let spec = MatchSpec { map: map.clone(), map_file: Some(map_file.to_string()), rules: Arc::new(rules.clone()), seed };
        let mut out = Vec::new();
        if play_match(&spec, &mut agents, &labels, Some(&mut out), false).is_err() {
            continue;
        }
        let text = String::from_utf8(out).ok()?;
        let mut s = engine::GameState::new(map.clone(), Arc::new(rules.clone()), seats as u8, seed);
        let mut dice = engine::RngDice::for_game(seed);
        let mut k = 0;
        for l in text.lines() {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            if v["type"] != "action" {
                continue;
            }
            if let Some(seat) = want(&s) {
                return Some(ForkPosition { log: text, index: k, seat, seed });
            }
            let act: engine::Action = serde_json::from_value(v["action"].clone()).ok()?;
            s.apply(act, &mut dice, &mut ()).ok()?;
            k += 1;
        }
    }
    None
}

/// The Europe preset (short game) for the fork positions.
pub const PRESET_SHORT: &str = r#"{"preset":"napoleonic-europe","scenario_rules":{"length":"short"}}"#;

/// Phase 4 in play: Britain (seat 1) in its attack phase with an army aboard ships that may
/// land now (a legal `unload` of a marshal's transport).
pub fn landing_position(root: &Path) -> Option<ForkPosition> {
    find_position(root, PRESET_SHORT, &[2, 3, 4, 5, 6, 7, 8, 9, 10, 11], &|s| {
        let ok = s.actor() == 1 && s.phase == engine::Phase::Attack && s.legal_actions().iter().any(|a| match *a {
            engine::Action::Unload { ship, .. } => s.ships.iter().any(|sh| sh.id == ship && sh.marshal.is_some()),
            _ => false,
        });
        ok.then_some(1)
    })
}

/// Rules round 3: a guest army whose access ended, its owner to choose (`access_end`), with
/// staying regardless allowed.
pub fn access_end_position(root: &Path) -> Option<ForkPosition> {
    find_position(root, PRESET_SHORT, &[6, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], &|s| {
        let ok = s.phase == engine::Phase::AccessEnd && s.pending_access_end().is_some_and(|m| s.may_stay_regardless(m));
        ok.then(|| s.actor())
    })
}

/// Counter offers: a proposer answering a counter to its offer (`respond` with the offer
/// countered).
pub fn countered_position(root: &Path) -> Option<ForkPosition> {
    find_position(root, PRESET_SHORT, &[7, 1, 2, 3, 4, 5, 6, 8, 9, 10, 11, 12], &|s| {
        let ok = s.phase == engine::Phase::Respond && s.pending_offer().is_some_and(|o| o.countered);
        ok.then(|| s.actor())
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn march_through_game_found() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let g = super::march_through_game(&root).expect("a march-through position");
        assert!(g.offer_index < g.march_index);
        eprintln!("march through: seat {} at action {}; offer to {} answered at {}", g.seat, g.march_index, g.partner, g.offer_index);
    }

    #[test]
    fn fork_positions_found() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let l = super::landing_position(&root).expect("a landing position");
        eprintln!("landing: seat {} at action {} (seed {})", l.seat, l.index, l.seed);
        let a = super::access_end_position(&root).expect("an access-end position");
        eprintln!("access end: seat {} at action {} (seed {})", a.seat, a.index, a.seed);
        let c = super::countered_position(&root).expect("a countered offer");
        eprintln!("counter: seat {} at action {} (seed {})", c.seat, c.index, c.seed);
    }
}
