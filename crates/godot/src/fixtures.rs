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
