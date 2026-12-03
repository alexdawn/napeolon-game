//! Agent interface, decision traces, and the registry that builds agents from spec strings.
//!
//! An agent is described by a spec such as `greedy` or `greedy:attack_threshold=0.7`. The spec
//! string is also the agent's identity in tournament results, so parameter variants of one
//! algorithm can be compared and tuned.

pub mod attitudes;
pub mod baseline;
pub mod diplomacy;
pub mod features;
pub mod greedy;
pub mod greedy_invasion;
pub mod greedy_landing;
pub mod greedy_marshal;
pub mod greedy_naval;
pub mod greedy_units;
pub mod hahn;
pub mod marshal_util;
pub mod mcts;
pub mod minor;
pub mod retreat_odds;
pub mod sea;
pub mod util;
pub mod wolf;

use engine::{Action, Event, GameResult, GameState, Observation, PlayerId};
use serde::Serialize;
use serde_json::{Map as JsonMap, Value};
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct Budget {
    /// Search iterations / nodes. Use this in tournaments: it is reproducible and doesn't
    /// depend on the hardware.
    pub iterations: Option<u64>,
    /// Wall-clock limit, for interactive play.
    pub time: Option<Duration>,
}

#[derive(Clone, Debug, Default)]
pub struct ActContext {
    pub budget: Budget,
    /// The caller is logging decision traces. Agents should skip building them when this is
    /// false.
    pub trace: bool,
    /// Public attitudes, given only to seats that play by them (`attitudes::Role::Ai`).
    /// `None` means play as without attitudes.
    pub attitudes: Option<std::sync::Arc<attitudes::AttitudeView>>,
    /// Seats played by humans (bit per seat; `Agent::is_human`), set by the match driver.
    /// AIs make only offers a human would find reasonable to these seats (`diplomacy`).
    pub humans: u32,
}

pub struct Decision {
    pub action: Action,
    pub trace: Option<Trace>,
}

impl Decision {
    pub fn new(action: Action) -> Self {
        Decision { action, trace: None }
    }
}

/// Explanation of a decision. Serialised as the `decision` field of an `action` log line
/// (see docs/log-format.md).
#[derive(Clone, Debug, Default, Serialize)]
pub struct Trace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<Candidate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<PlanNode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub action: Action,
    pub score: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlanNode {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<PlanNode>,
}

impl PlanNode {
    pub fn leaf(label: impl Into<String>, detail: Option<String>) -> Self {
        PlanNode { label: label.into(), detail, children: Vec::new() }
    }
}

pub trait Agent: Send {
    /// Algorithm name, e.g. "greedy".
    fn kind(&self) -> &'static str;
    /// Effective parameters (after defaults are filled in), for logs and results.
    fn config(&self) -> Value {
        Value::Object(JsonMap::new())
    }
    /// Called once per game. `seed` is this agent's own random stream for the game.
    fn new_game(&mut self, _seat: PlayerId, _state: &GameState, _seed: u64) {}
    /// Choose an action. `legal` is never empty, and the agent may return any action that
    /// `GameState::check` accepts, including ones not in `legal`.
    fn act(&mut self, obs: Observation, legal: &[Action], ctx: &ActContext) -> Decision;
    /// Every action's events, including those caused by other players.
    fn notify(&mut self, _events: &[Event]) {}
    fn end_game(&mut self, _result: &GameResult) {}
    /// The seat's attitude role (`attitudes::AttitudeAgent` sets it), if any.
    fn attitude_role(&self) -> Option<&attitudes::Role> {
        None
    }
    /// Is this seat a human (the play server's human seats), or an agent standing in for one
    /// (an attitude role `human=...`)? The match driver passes the human seats to every agent
    /// (`ActContext::humans`).
    fn is_human(&self) -> bool {
        matches!(self.attitude_role(), Some(attitudes::Role::Human(..)))
    }
}

/// Parsed agent spec, `kind[:key=value,key=value...]`.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentSpec {
    pub label: String,
    pub kind: String,
    pub params: JsonMap<String, Value>,
}

impl AgentSpec {
    pub fn parse(s: &str) -> Result<AgentSpec, String> {
        let s = s.trim();
        let (kind, rest) = match s.split_once(':') {
            Some((k, r)) => (k, r),
            None => (s, ""),
        };
        let mut params = JsonMap::new();
        for kv in rest.split(',').filter(|x| !x.trim().is_empty()) {
            let (k, v) = kv.split_once('=').ok_or_else(|| format!("expected key=value, got '{kv}'"))?;
            let v = v.trim();
            let val = serde_json::from_str::<Value>(v).unwrap_or_else(|_| Value::String(v.to_string()));
            params.insert(k.trim().to_string(), val);
        }
        Ok(AgentSpec { label: s.to_string(), kind: kind.to_string(), params })
    }
}

pub const AGENT_KINDS: &[&str] = &["random", "passive", "aggressive", "greedy", "mcts", "hahn", "wolf", "minor"];

/// Build an agent from its spec. Attitude keys (`personality`, `attitudes`, `att_*`, `human`;
/// see `attitudes::split_spec`) wrap the agent in an `attitudes::AttitudeAgent`.
pub fn build_agent(spec: &AgentSpec) -> Result<Box<dyn Agent>, String> {
    let (role, params) = attitudes::split_spec(&spec.params)?;
    let agent = build_plain(spec, params)?;
    Ok(match role {
        Some(role) => Box::new(attitudes::AttitudeAgent { inner: agent, role }),
        None => agent,
    })
}

fn build_plain(spec: &AgentSpec, params: JsonMap<String, Value>) -> Result<Box<dyn Agent>, String> {
    let params = Value::Object(params);
    let bad = |e: serde_json::Error| format!("bad params for {}: {e}", spec.kind);
    Ok(match spec.kind.as_str() {
        "random" => Box::new(baseline::RandomAgent::default()),
        "passive" => Box::new(baseline::PassiveAgent),
        "aggressive" => Box::new(baseline::AggressiveAgent),
        "greedy" => Box::new(greedy::GreedyAgent::new(serde_json::from_value(params).map_err(bad)?)),
        "mcts" => Box::new(mcts::MctsAgent::try_new(serde_json::from_value(params).map_err(bad)?)?),
        "hahn" => Box::new(hahn::HahnAgent::new(serde_json::from_value(params).map_err(bad)?)),
        "wolf" => Box::new(wolf::WolfAgent::new(serde_json::from_value(params).map_err(bad)?)),
        "minor" => Box::new(minor::MinorAgent),
        other => return Err(format!("unknown agent kind '{other}', known: {AGENT_KINDS:?}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_spec() {
        let s = AgentSpec::parse("greedy:attack_threshold=0.7, name=x").unwrap();
        assert_eq!(s.kind, "greedy");
        assert_eq!(s.params["attack_threshold"], serde_json::json!(0.7));
        assert_eq!(s.params["name"], serde_json::json!("x"));
        assert!(build_agent(&AgentSpec::parse("nope").unwrap()).is_err());
        assert!(build_agent(&AgentSpec::parse("greedy:bogus=1").unwrap()).is_err());
    }
}
