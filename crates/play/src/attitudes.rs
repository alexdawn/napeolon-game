//! Attitudes and difficulty in human play (docs/attitudes.md): the new-game request's
//! `difficulty` and per-seat `personalities` turn into attitude roles. Kept apart from
//! `session` so the rest of the server stays as it was.

use ai::attitudes::{AttitudeAgent, Difficulty, Role, ATTITUDE_KINDS, PERSONALITIES};
use ai::{Agent, AgentSpec};
use serde::Deserialize;

/// The attitude part of a new-game request (flattened into `NewGame`).
#[derive(Clone, Debug, Default, Deserialize)]
pub struct AttitudeOptions {
    /// `easy`, `normal`, `hard` (unbiased) or `expert`: how AIs treat human seats. Missing or `off`: no attitudes
    /// (unless an AI spec asks for them itself).
    #[serde(default)]
    pub difficulty: Option<String>,
    /// Personality per seat (ignored for humans): a preset name, or `random` / missing for a
    /// random preset (fixed by the game seed).
    #[serde(default)]
    pub personalities: Vec<Option<String>>,
}

impl AttitudeOptions {
    pub fn difficulty(&self) -> Result<Option<Difficulty>, String> {
        match self.difficulty.as_deref().map(str::trim) {
            None | Some("") | Some("off") => Ok(None),
            Some(s) => Difficulty::parse(s).map(Some).ok_or_else(|| format!("unknown difficulty '{s}' (easy, normal, hard, expert or off)")),
        }
    }

    /// The spec to build for AI seat `seat`: with a difficulty set and no attitude keys in the
    /// spec already, `personality=NAME` is added (a random preset unless one is chosen), for
    /// the kinds that play by attitudes (`ATTITUDE_KINDS`).
    pub fn ai_spec(&self, spec: &str, seat: usize, seed: u64) -> Result<String, String> {
        if self.difficulty()?.is_none() {
            return Ok(spec.to_string());
        }
        let parsed = AgentSpec::parse(spec)?;
        let (role, _) = ai::attitudes::split_spec(&parsed.params)?;
        if role.is_some() || parsed.params.contains_key("attitudes") || !ATTITUDE_KINDS.contains(&parsed.kind.as_str()) {
            return Ok(spec.to_string());
        }
        let choice = self.personalities.get(seat).cloned().flatten();
        let name = match choice.as_deref().map(str::trim) {
            None | Some("") | Some("random") => {
                let k = engine::rng::mix(seed, 0xA77 + seat as u64) as usize % PERSONALITIES.len();
                PERSONALITIES[k].to_string()
            }
            Some(n) if PERSONALITIES.contains(&n) => n.to_string(),
            Some(n) => return Err(format!("unknown personality '{n}', known: {PERSONALITIES:?}")),
        };
        let sep = if spec.contains(':') { "," } else { ":" };
        Ok(format!("{}{sep}personality={name}", spec.trim()))
    }

    /// A human seat under a difficulty: AIs treat it by the difficulty's attitude range.
    pub fn wrap_human(&self, agent: Box<dyn Agent>) -> Result<Box<dyn Agent>, String> {
        Ok(match self.difficulty()? {
            Some(d) => Box::new(AttitudeAgent { inner: agent, role: Role::Human(d, d.range()) }),
            None => agent,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_get_personalities() {
        let o = AttitudeOptions { difficulty: Some("easy".into()), personalities: vec![None, Some("vengeful".into())] };
        assert_eq!(o.ai_spec("greedy", 1, 3).unwrap(), "greedy:personality=vengeful");
        assert_eq!(o.ai_spec("mcts:time_ms=300", 1, 3).unwrap(), "mcts:time_ms=300,personality=vengeful");
        let r = o.ai_spec("wolf", 0, 3).unwrap();
        assert!(r.starts_with("wolf:personality="), "{r}");
        assert_eq!(r, o.ai_spec("wolf", 0, 3).unwrap(), "random pick is fixed by the seed");
        // A spec with its own attitude keys is left alone.
        assert_eq!(o.ai_spec("greedy:personality=fearful", 1, 3).unwrap(), "greedy:personality=fearful");
        assert_eq!(o.ai_spec("greedy:attitudes=false", 1, 3).unwrap(), "greedy:attitudes=false");
        assert_eq!(o.ai_spec("random", 1, 3).unwrap(), "random");
        // No difficulty: no attitudes.
        let off = AttitudeOptions::default();
        assert_eq!(off.ai_spec("greedy", 1, 3).unwrap(), "greedy");
        assert!(AttitudeOptions { difficulty: Some("brutal".into()), ..Default::default() }.difficulty().is_err());
        for d in ["easy", "normal", "hard", "expert"] {
            assert!(AttitudeOptions { difficulty: Some(d.into()), ..Default::default() }.difficulty().unwrap().is_some());
        }
        let bad = AttitudeOptions { difficulty: Some("hard".into()), personalities: vec![Some("x".into())] };
        assert!(bad.ai_spec("greedy", 0, 1).is_err());
    }
}
