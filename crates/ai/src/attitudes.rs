//! Player attitudes (reciprocity), personalities and human difficulty levels. Design and
//! results: docs/attitudes.md.
//!
//! Each AI seat i keeps an attitude βᵢⱼ toward every other player j, and plays to maximise
//! `uᵢ = pᵢ + Σⱼ β'ᵢⱼ·pⱼ`, where p is P(win) from the learned evaluation and β' is β after the
//! near-win fade and the leader term (`AttitudeView::beta_eff`).
//!
//! - **Harm and help** are measured, not tabled: each of j's combat actions (an attack or
//!   blitz with its occupy, or an army battle) is scored by the change in every other player's
//!   P(win) across it. A loss for i when the action touched i (i lost armies or territory) is
//!   harm; a gain for i when it didn't (j hit someone else) is help.
//! - **Update** at the start of each of i's turns:
//!   `β ← rest + λ·(β − rest) − κ_harm·harm + κ_help·help`, clamped to `[β_min, β_max]`. If i
//!   then retakes a territory j took from it since j's last turn, half that conquest's harm is
//!   forgiven at once.
//! - **Humans**: β toward a human seat uses the difficulty's rest and range instead of the
//!   personality's, trust toward humans grows at half speed and grudges at 1.5x, and the leader
//!   term toward humans is scaled by the difficulty.
//!
//! The `Diplomacy` tracker runs once per game (in `arena::play_match`), since attitudes are
//! public; agents read an `AttitudeView` from `ActContext::attitudes`. With no attitude seats
//! there is no tracker and play is unchanged.

use crate::features::LearnedEval;
use crate::{ActContext, Agent, Decision};
use engine::{Action, Event, GameResult, GameState, Observation, Phase, PlayerId, TerritoryId};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map as JsonMap, Value};
use std::sync::Arc;

/// Attitude parameters of one AI seat. Named presets in `Personality::preset`; spec keys
/// (`personality=NAME`, `att_*=x`) in `split_spec`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Personality {
    pub name: String,
    /// Resting attitude toward AI players: β decays toward it.
    pub rest: f64,
    /// λ, the share of (β − rest) kept per own turn: 1 never forgives, 0 forgets at once.
    pub decay: f64,
    /// Attitude lost per unit of P(win) j's actions cost this player.
    pub kappa_harm: f64,
    /// Attitude gained per unit of P(win) j's actions earned this player.
    pub kappa_help: f64,
    /// Range of β toward AI players.
    pub beta_min: f64,
    pub beta_max: f64,
    /// Positive β toward j is multiplied by max(0, 1 − pⱼ/p_fade): friendship fades as j nears
    /// winning.
    pub p_fade: f64,
    /// Leader pressure: β' toward j is lowered by `leader · Lⱼ`, where Lⱼ is j's P(win) above
    /// a fair share, scaled to [0, 1].
    pub leader: f64,
    /// Appeasement: the resting attitude toward j rises by `fear · max(0, pⱼ − pᵢ)`.
    pub fear: f64,
    /// Predation: the resting attitude toward j falls by `prey · max(0, pᵢ − pⱼ)`.
    pub prey: f64,
    /// Heuristic agents scale the value of attacking j by `1 − sensitivity · β'` (clamped).
    pub sensitivity: f64,
}

/// Agent kinds whose play reads attitudes (others ignore them).
pub const ATTITUDE_KINDS: &[&str] = &["greedy", "wolf", "hahn", "mcts"];

pub const PERSONALITIES: &[&str] = &["neutral", "trusting", "vengeful", "grudger", "fearful", "opportunist", "balancer"];

impl Personality {
    pub fn preset(name: &str) -> Option<Personality> {
        let base = Personality {
            name: name.to_string(),
            rest: 0.0,
            decay: 0.85,
            kappa_harm: 4.0,
            kappa_help: 2.0,
            beta_min: -0.3,
            beta_max: 0.3,
            p_fade: 0.6,
            leader: 0.5,
            fear: 0.0,
            prey: 0.0,
            sensitivity: 2.5,
        };
        Some(match name {
            "neutral" => base,
            // Warms quickly, forgives quickly.
            "trusting" => Personality { rest: 0.1, decay: 0.7, kappa_harm: 3.0, kappa_help: 5.0, beta_max: 0.4, ..base },
            // Hits back hard and long.
            "vengeful" => Personality { decay: 0.95, kappa_harm: 8.0, kappa_help: 1.5, beta_min: -0.5, ..base },
            // Never forgives, never warms.
            "grudger" => Personality { decay: 0.99, kappa_harm: 5.0, kappa_help: 0.0, beta_min: -0.4, ..base },
            // Appeases whoever is stronger than it (the "farmable" AI, on purpose).
            "fearful" => Personality { kappa_harm: 2.0, fear: 1.5, leader: 0.0, beta_max: 0.5, ..base },
            // Short memory; preys on whoever is weaker.
            "opportunist" => Personality { decay: 0.6, kappa_harm: 2.0, kappa_help: 1.0, prey: 1.5, leader: 0.3, ..base },
            // Gangs up on the leader.
            "balancer" => Personality { leader: 1.5, ..base },
            _ => return None,
        })
    }
}

/// Difficulty levels for human seats: how AIs treat humans, not how well they play.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Easy,
    Normal,
    /// Unbiased: AIs treat a human exactly as they treat each other.
    Hard,
    Expert,
}

/// What a difficulty level sets for β toward a human seat.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct HumanRange {
    pub rest: f64,
    pub min: f64,
    pub max: f64,
    /// p_fade toward the human, replacing the personality's.
    pub p_fade: f64,
    /// Multiplies the personality's leader pressure toward the human.
    pub leader_scale: f64,
    /// Multiply κ_help and κ_harm toward the human (slow trust, fast grudges).
    pub help_scale: f64,
    pub harm_scale: f64,
    /// MCTS root term toward the human: an MCTS seat's root actions that attack the human are
    /// credited about `mcts_mercy` less (`AttitudeView::root_penalty`), also in the final duel. The utility term alone can't make MCTS spare a human:
    /// with two players left, `pᵢ + w·pⱼ = pᵢ(1 − w) + w` ranks moves exactly as pᵢ does for any
    /// w < 1, and most Easy games end in a duel between the human and MCTS. 0 at Hard.
    pub mcts_mercy: f64,
    /// Hard: ignore the fields above and use the AI's own personality toward the human, as
    /// toward any AI (rest, range, p_fade, leader pressure, κ). `h_*` overrides turn it off.
    pub unbiased: bool,
}

impl Difficulty {
    pub fn parse(s: &str) -> Option<Difficulty> {
        match s.to_ascii_lowercase().as_str() {
            "easy" => Some(Difficulty::Easy),
            "normal" => Some(Difficulty::Normal),
            "hard" => Some(Difficulty::Hard),
            "expert" => Some(Difficulty::Expert),
            _ => None,
        }
    }
    pub fn range(self) -> HumanRange {
        // Calibrated with a greedy stand-in for the human, fixed cards (docs/attitudes.md).
        let (rest, min, max, p_fade, leader_scale, mcts_mercy) = match self {
            Difficulty::Easy => (0.3, 0.15, 0.6, 0.9, 0.5, 0.55),
            Difficulty::Normal => (0.0, -0.3, 0.3, 0.6, 0.6, 0.9),
            // The neutral personality's values; with `unbiased` the AI's own personality is used.
            Difficulty::Hard => {
                return HumanRange {
                    rest: 0.0,
                    min: -0.3,
                    max: 0.3,
                    p_fade: 0.6,
                    leader_scale: 1.0,
                    help_scale: 1.0,
                    harm_scale: 1.0,
                    mcts_mercy: 0.0,
                    unbiased: true,
                }
            }
            Difficulty::Expert => (-0.15, -0.4, -0.05, 0.6, 1.5, 0.0),
        };
        HumanRange { rest, min, max, p_fade, leader_scale, help_scale: 0.5, harm_scale: 1.5, mcts_mercy, unbiased: false }
    }
}

/// A seat's part in the attitude system.
#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    /// An AI with attitudes, playing by them.
    Ai(Personality),
    /// A human seat (or an agent standing in for one): AIs treat it by the difficulty's range.
    /// It has no attitudes of its own. The range is the difficulty's, unless overridden by
    /// `h_*` spec keys (for calibration).
    Human(Difficulty, HumanRange),
}

impl Role {
    pub fn to_json(&self) -> Value {
        match self {
            Role::Ai(p) => json!({"role": "ai", "personality": p}),
            Role::Human(d, r) => {
                if *r == d.range() {
                    json!({"role": "human", "difficulty": d})
                } else {
                    json!({"role": "human", "difficulty": d, "range": r})
                }
            }
        }
    }
}

const HUMAN_KEYS: &[&str] = &["h_rest", "h_min", "h_max", "h_fade", "h_leader", "h_help", "h_harm", "h_mcts"];

const ATT_KEYS: &[&str] = &[
    "att_rest", "att_decay", "att_kharm", "att_khelp", "att_min", "att_max", "att_fade", "att_leader", "att_fear",
    "att_prey", "att_sens",
];

/// Split the attitude keys out of an agent spec's params: `personality=NAME` (a preset),
/// `attitudes=true` (the neutral preset), `att_*=x` overrides (each implies `neutral` if no
/// personality is named), or `human=easy|normal|hard|expert` (the seat counts as a human;
/// `h_rest`, `h_min`, `h_max`, `h_fade`, `h_leader`, `h_help`, `h_harm`, `h_mcts` override its
/// range, and make Hard use that range instead of each AI's personality). Returns the
/// role, if any, and the remaining params for the agent itself.
pub fn split_spec(params: &JsonMap<String, Value>) -> Result<(Option<Role>, JsonMap<String, Value>), String> {
    let mut rest = params.clone();
    let personality = rest.remove("personality");
    let enabled = rest.remove("attitudes");
    let human = rest.remove("human");
    let mut overrides = Vec::new();
    for k in ATT_KEYS {
        if let Some(v) = rest.remove(*k) {
            overrides.push((*k, v.as_f64().ok_or_else(|| format!("{k} must be a number"))?));
        }
    }
    if let Some(h) = human {
        if personality.is_some() || enabled.is_some() || !overrides.is_empty() {
            return Err("a human seat (human=...) has no attitudes of its own".into());
        }
        let d = h.as_str().and_then(Difficulty::parse).ok_or("human must be easy, normal, hard or expert")?;
        let mut r = d.range();
        for k in HUMAN_KEYS {
            if let Some(v) = rest.remove(*k) {
                let x = v.as_f64().ok_or_else(|| format!("{k} must be a number"))?;
                r.unbiased = false;
                match *k {
                    "h_rest" => r.rest = x,
                    "h_min" => r.min = x,
                    "h_max" => r.max = x,
                    "h_fade" => r.p_fade = x,
                    "h_leader" => r.leader_scale = x,
                    "h_help" => r.help_scale = x,
                    "h_harm" => r.harm_scale = x,
                    "h_mcts" => r.mcts_mercy = x,
                    _ => unreachable!(),
                }
            }
        }
        if r.min > r.max || r.p_fade <= 0.0 {
            return Err("human range: need h_min <= h_max and h_fade > 0".into());
        }
        return Ok((Some(Role::Human(d, r)), rest));
    }
    let on = match &enabled {
        None => personality.is_some() || !overrides.is_empty(),
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("attitudes must be true or false".into()),
    };
    if !on {
        return Ok((None, rest));
    }
    let name = match &personality {
        None => "neutral".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => return Err(format!("personality must be a name, got {v}")),
    };
    let mut p = Personality::preset(&name).ok_or_else(|| format!("unknown personality '{name}', known: {PERSONALITIES:?}"))?;
    for (k, x) in overrides {
        match k {
            "att_rest" => p.rest = x,
            "att_decay" => p.decay = x,
            "att_kharm" => p.kappa_harm = x,
            "att_khelp" => p.kappa_help = x,
            "att_min" => p.beta_min = x,
            "att_max" => p.beta_max = x,
            "att_fade" => p.p_fade = x,
            "att_leader" => p.leader = x,
            "att_fear" => p.fear = x,
            "att_prey" => p.prey = x,
            "att_sens" => p.sensitivity = x,
            _ => unreachable!(),
        }
    }
    if p.beta_min > p.beta_max || !(0.0..=1.0).contains(&p.decay) || p.p_fade <= 0.0 {
        return Err("attitudes: need att_min <= att_max, 0 <= att_decay <= 1 and att_fade > 0".into());
    }
    Ok((Some(Role::Ai(p)), rest))
}

/// An agent with an attitude role: plays as the inner agent (which reads the attitudes from
/// `ActContext::attitudes`), and tells the runner its role.
pub struct AttitudeAgent {
    pub inner: Box<dyn Agent>,
    pub role: Role,
}

impl Agent for AttitudeAgent {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn config(&self) -> Value {
        let mut c = self.inner.config();
        if let Some(o) = c.as_object_mut() {
            o.insert("attitude".into(), self.role.to_json());
        }
        c
    }
    fn new_game(&mut self, seat: PlayerId, state: &GameState, seed: u64) {
        self.inner.new_game(seat, state, seed)
    }
    fn act(&mut self, obs: Observation, legal: &[Action], ctx: &ActContext) -> Decision {
        self.inner.act(obs, legal, ctx)
    }
    fn notify(&mut self, events: &[Event]) {
        self.inner.notify(events)
    }
    fn end_game(&mut self, result: &GameResult) {
        self.inner.end_game(result)
    }
    fn attitude_role(&self) -> Option<&Role> {
        Some(&self.role)
    }
    fn is_human(&self) -> bool {
        matches!(self.role, Role::Human(..)) || self.inner.is_human()
    }
}

/// The public attitudes at one moment, as agents see them.
#[derive(Clone, Debug)]
pub struct AttitudeView {
    pub n: usize,
    /// Raw βᵢⱼ at `i * n + j`.
    pub beta: Vec<f64>,
    /// p_fade and leader weight per (i, j) (the leader weight already scaled for human j).
    pub p_fade: Vec<f64>,
    pub leader: Vec<f64>,
    /// The difficulty's `mcts_mercy` toward human j, else 0.
    pub mcts_mercy: Vec<f64>,
    pub sensitivity: Vec<f64>,
    /// Seats that play by attitudes (AI roles).
    pub active: Vec<bool>,
    /// P(win) per player at the start of the current turn.
    pub p: Vec<f64>,
}

/// The human's P(win) at which the MCTS mercy term is gone (`AttitudeView::root_penalty`). Kept
/// apart from the level's p_fade: at Normal's 0.6 the mercy vanished early in most duels.
pub const MERCY_FADE: f64 = 0.9;

/// Lⱼ: j's P(win) above a fair share among the `alive` players, scaled to [0, 1].
fn lead(pj: f64, alive: usize) -> f64 {
    if alive < 2 {
        return 0.0;
    }
    let fair = 1.0 / alive as f64;
    ((pj - fair) / (1.0 - fair)).max(0.0)
}

impl AttitudeView {
    /// β'ᵢⱼ given win probabilities `p`: positive β fades as j nears winning, then the leader
    /// term is subtracted. 0 for inactive seats and for i = j.
    pub fn beta_eff(&self, i: usize, j: usize, p: &[f64], alive: usize) -> f64 {
        if i == j || !self.active[i] {
            return 0.0;
        }
        let k = i * self.n + j;
        let b = self.beta[k];
        // Only one player can win: friendship fades as j nears winning, and ends when j is the
        // last opponent (otherwise a friendly AI and a weak human could stall forever).
        let faded = if b > 0.0 && alive > 2 { b * (1.0 - p[j] / self.p_fade[k]).max(0.0) } else { b.min(0.0) };
        faded - self.leader[k] * lead(p[j], alive)
    }

    /// Every player's utility `uᵢ = pᵢ + Σⱼ β'ᵢⱼ·pⱼ` (just pᵢ for inactive seats).
    pub fn utilities(&self, p: &[f64], out: &mut Vec<f64>) {
        let alive = p.iter().filter(|&&x| x > 0.0).count();
        out.clear();
        for i in 0..self.n {
            let mut u = p[i];
            if self.active[i] {
                for j in 0..self.n {
                    if j != i && p[j] > 0.0 {
                        u += self.beta_eff(i, j, p, alive) * p[j];
                    }
                }
            }
            out.push(u);
        }
    }

    /// What MCTS seat i subtracts from the value of a root action that attacks human j:
    /// `mcts_mercy · fade · (1 − pᵢ) · max(0, 1 + β − leader·Lⱼ)` with the turn-start P(win),
    /// where `fade = max(0, 1 − pⱼ/MERCY_FADE)`. A reluctance to attack the human that grows with β,
    /// shrinks with grudges and with the human's lead, fades as either side nears winning, and,
    /// unlike the utility term, holds when j is the last opponent. 0 toward
    /// AIs, at Hard (mcts_mercy 0) and for inactive seats.
    pub fn root_penalty(&self, i: PlayerId, j: PlayerId) -> f64 {
        let (i, j) = (i as usize, j as usize);
        if i == j || !self.active[i] {
            return 0.0;
        }
        let k = i * self.n + j;
        let m = self.mcts_mercy[k];
        if m == 0.0 {
            return 0.0;
        }
        let alive = self.p.iter().filter(|&&x| x > 0.0).count();
        let fade = (1.0 - self.p[j] / MERCY_FADE).max(0.0);
        // Only one player can win: the reluctance fades as either side nears winning, so a
        // dominant AI still finishes the game (a constant penalty stalled duels).
        let own = (1.0 - self.p[i]).max(0.0);
        m * fade * own * (1.0 + self.beta[k] - self.leader[k] * lead(self.p[j], alive)).max(0.0)
    }

    /// Multiplier on the value heuristic agent i puts on attacking j: `1 − sensitivity · β'`,
    /// clamped to [0.1, 3], with β' from the turn-start P(win). 1 for inactive seats.
    pub fn attack_mult(&self, i: PlayerId, j: PlayerId) -> f64 {
        let (i, j) = (i as usize, j as usize);
        if i == j || !self.active[i] {
            return 1.0;
        }
        let alive = self.p.iter().filter(|&&x| x > 0.0).count();
        (1.0 - self.sensitivity[i] * self.beta_eff(i, j, &self.p, alive)).clamp(0.1, 3.0)
    }
}

/// Something one player did to another that moved the other's P(win), for logs and the UI.
#[derive(Clone, Debug, Serialize)]
pub struct Incident {
    pub turn: u32,
    /// The acting player.
    pub from: PlayerId,
    /// The player whose attitude it moves.
    pub to: PlayerId,
    /// Change in `to`'s P(win) (negative: harm).
    pub delta: f64,
    /// `bonus` (broke a region bonus), `took` (took a territory), `attacked` (no conquest),
    /// `help` (hurt someone else, which helped `to`), `retook` (`to` took back what `from`
    /// took: half the harm forgiven).
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub territory: Option<String>,
    /// For `help`: the players `from` hurt.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub victims: Vec<PlayerId>,
    /// What `from` did, as `to` would put it ("broke its North bonus").
    pub text: String,
}

/// Incidents smaller than this (in P(win)) aren't logged.
pub const INCIDENT_MIN: f64 = 0.003;
/// Share of a conquest's harm forgiven when the victim takes the territory back.
pub const RETAKE_REFUND: f64 = 0.5;

struct Window {
    actor: PlayerId,
    p_before: Vec<f64>,
    owner: Vec<PlayerId>,
    armies: Vec<u32>,
}

/// A conquest's harm that the victim can partly undo by retaking the territory before the
/// conqueror's next turn.
struct Pending {
    victim: PlayerId,
    harmer: PlayerId,
    territory: TerritoryId,
    harm: f64,
}

/// Historical starting relationships (`nations.relations: historical`, scenario politics): the
/// scenario's β offset of i toward j, added to the resting β at the start (then clamped to the
/// range, which toward a human is the difficulty's) and left to evolve normally. 0 otherwise.
pub fn historical_seed(state: &GameState, i: usize, j: usize) -> f64 {
    if state.rules.nations.relations != engine::politics::Relations::Historical {
        return 0.0;
    }
    state.politics().map_or(0.0, |pol| pol.relation(i as PlayerId, j as PlayerId))
}

/// The per-game attitude tracker (see the module docs).
pub struct Diplomacy {
    n: usize,
    roles: Vec<Option<Role>>,
    beta: Vec<f64>,
    harm: Vec<f64>,
    help: Vec<f64>,
    eval: LearnedEval,
    /// P(win) at the start of the current turn.
    p: Vec<f64>,
    window: Option<Window>,
    pending: Vec<Pending>,
    incidents: Vec<Incident>,
    /// P(win) of the state after the last observed action, keyed by the observation count.
    cache: Option<(u64, Vec<f64>)>,
    seq: u64,
    view: Arc<AttitudeView>,
    /// Keep incidents for `log_block` (off when nothing is logged, so they don't pile up).
    pub record: bool,
}

impl Diplomacy {
    /// A tracker if any seat has a role, else `None` (and play is exactly as without attitudes).
    pub fn new(state: &GameState, roles: Vec<Option<Role>>) -> Option<Diplomacy> {
        if roles.iter().all(Option::is_none) {
            return None;
        }
        let n = roles.len();
        let mut d = Diplomacy {
            n,
            beta: vec![0.0; n * n],
            harm: vec![0.0; n * n],
            help: vec![0.0; n * n],
            eval: LearnedEval::builtin(),
            p: vec![1.0 / n as f64; n],
            window: None,
            pending: Vec::new(),
            incidents: Vec::new(),
            cache: None,
            seq: 0,
            view: Arc::new(AttitudeView {
                n,
                beta: Vec::new(),
                p_fade: Vec::new(),
                leader: Vec::new(),
                mcts_mercy: Vec::new(),
                sensitivity: Vec::new(),
                active: Vec::new(),
                p: Vec::new(),
            }),
            roles,
            record: true,
        };
        for i in 0..n {
            for j in 0..n {
                if i != j {
                    if let Some((rest, lo, hi, ..)) = d.target_params(i, j) {
                        d.beta[i * n + j] = (rest + historical_seed(state, i, j)).clamp(lo, hi);
                    }
                }
            }
        }
        if state.turn > 0 {
            d.p = d.eval.evaluate(state);
        }
        d.rebuild_view();
        Some(d)
    }

    pub fn roles(&self) -> &[Option<Role>] {
        &self.roles
    }

    /// For AI i toward j: (rest, min, max, leader weight, p_fade), with the human range if j
    /// is human. `None` if i isn't an AI with attitudes.
    fn target_params(&self, i: usize, j: usize) -> Option<(f64, f64, f64, f64, f64)> {
        let Some(Role::Ai(p)) = &self.roles[i] else { return None };
        Some(match &self.roles[j] {
            Some(Role::Human(_, r)) if !r.unbiased => (r.rest, r.min, r.max, p.leader * r.leader_scale, r.p_fade),
            _ => (p.rest, p.beta_min, p.beta_max, p.leader, p.p_fade),
        })
    }

    fn kappas(&self, i: usize, j: usize) -> (f64, f64) {
        let Some(Role::Ai(p)) = &self.roles[i] else { return (0.0, 0.0) };
        match &self.roles[j] {
            Some(Role::Human(_, r)) if !r.unbiased => (p.kappa_harm * r.harm_scale, p.kappa_help * r.help_scale),
            _ => (p.kappa_harm, p.kappa_help),
        }
    }

    fn rebuild_view(&mut self) {
        let n = self.n;
        let mut v = AttitudeView {
            n,
            beta: self.beta.clone(),
            p_fade: vec![1.0; n * n],
            leader: vec![0.0; n * n],
            mcts_mercy: vec![0.0; n * n],
            sensitivity: vec![0.0; n],
            active: vec![false; n],
            p: self.p.clone(),
        };
        for i in 0..n {
            if let Some(Role::Ai(p)) = &self.roles[i] {
                v.active[i] = true;
                v.sensitivity[i] = p.sensitivity;
                for j in 0..n {
                    if let Some((_, _, _, leader, fade)) = self.target_params(i, j) {
                        v.p_fade[i * n + j] = fade;
                        v.leader[i * n + j] = leader;
                    }
                    if let Some(Role::Human(_, r)) = &self.roles[j] {
                        v.mcts_mercy[i * n + j] = r.mcts_mercy;
                    }
                }
            }
        }
        self.view = Arc::new(v);
    }

    /// The current public attitudes.
    pub fn view(&self) -> Arc<AttitudeView> {
        self.view.clone()
    }

    pub fn beta(&self, i: usize, j: usize) -> f64 {
        self.beta[i * self.n + j]
    }

    /// Set β directly (tests and tools).
    pub fn set_beta(&mut self, i: usize, j: usize, b: f64) {
        self.beta[i * self.n + j] = b;
        self.rebuild_view();
    }

    fn evaluate_cached(&mut self, s: &GameState, seq: u64) -> Vec<f64> {
        match &self.cache {
            Some((k, p)) if *k == seq => p.clone(),
            _ => {
                let p = self.eval.evaluate(s);
                self.cache = Some((seq, p.clone()));
                p
            }
        }
    }

    /// Call after every action, with the states before and after it.
    pub fn observe(&mut self, before: &GameState, after: &GameState) {
        self.seq += 1;
        let seq = self.seq;
        if before.turn == 0 {
            if after.turn > 0 && !after.is_over() {
                self.turn_start(after);
            }
            return;
        }
        // Breakable treaties: a broken treaty costs the breaker `break_beta` of every AI's β.
        if after.nations.betrayals != before.nations.betrayals {
            let n = self.n;
            let drop = after.rules.nations.break_beta;
            for q in 0..n.min(after.nations.betrayals.len()) {
                let k = after.nations.betrayals[q].saturating_sub(before.nations.betrayals.get(q).copied().unwrap_or(0));
                if k == 0 {
                    continue;
                }
                for i in (0..n).filter(|&i| i != q) {
                    if let Some((_, lo, hi, _, _)) = self.target_params(i, q) {
                        let b = &mut self.beta[i * n + q];
                        *b = (*b - drop * k as f64).clamp(lo, hi);
                    }
                }
            }
            self.rebuild_view();
        }
        // Standing access: a host's friendliness toward a guest that overstays falls.
        if after.nations.grievance != before.nations.grievance {
            let n = self.n;
            for h in 0..n {
                for g in 0..n {
                    let d = after.grievance(h as PlayerId, g as PlayerId) - before.grievance(h as PlayerId, g as PlayerId);
                    if d <= 0.0 {
                        continue;
                    }
                    if let Some((_, lo, hi, _, _)) = self.target_params(h, g) {
                        let b = &mut self.beta[h * n + g];
                        *b = (*b - d).clamp(lo, hi);
                    }
                }
            }
            self.rebuild_view();
        }
        let actor = before.current;
        let n_terr = before.owner.len();
        let combat = (0..n_terr).any(|t| {
            before.owner[t] != actor && (after.owner[t] != before.owner[t] || after.armies[t] < before.armies[t])
        });
        if combat && self.window.is_none() {
            // The state before this action is the one after the previous action.
            let p_before = self.evaluate_cached(before, seq - 1);
            self.window = Some(Window { actor, p_before, owner: before.owner.clone(), armies: before.armies.clone() });
        }
        let mid_combat = matches!(after.phase, Phase::Occupy { .. } | Phase::Battle) && after.current == actor;
        if self.window.is_some() && !mid_combat {
            let p_after = self.evaluate_cached(after, seq);
            self.close_window(after, p_after);
        }
        if (after.turn != before.turn || after.current != before.current) && !after.is_over() {
            self.turn_start(after);
        }
    }

    fn close_window(&mut self, after: &GameState, p_after: Vec<f64>) {
        let Some(w) = self.window.take() else { return };
        let n = self.n;
        let j = w.actor as usize;
        let map = &after.map;
        let n_terr = w.owner.len();
        // Who lost what in the window.
        let mut touched = vec![false; n];
        let mut conquered: Vec<(TerritoryId, PlayerId)> = Vec::new();
        for t in 0..n_terr {
            let o = w.owner[t];
            if o == w.actor {
                continue;
            }
            if after.owner[t] != o {
                touched[o as usize] = true;
                if after.owner[t] == w.actor {
                    conquered.push((t as TerritoryId, o));
                }
            } else if after.armies[t] < w.armies[t] {
                touched[o as usize] = true;
            }
        }
        // Regions held whole before the window and no longer.
        let mut broken: Vec<(PlayerId, u16)> = Vec::new();
        for r in 0..map.num_regions() as u16 {
            let m = map.region_members(r);
            let o = w.owner[m[0] as usize];
            if o != w.actor && m.iter().all(|&t| w.owner[t as usize] == o) && m.iter().any(|&t| after.owner[t as usize] != o) {
                broken.push((o, r));
            }
        }
        let victims: Vec<PlayerId> = (0..n as PlayerId).filter(|&q| touched[q as usize]).collect();
        let mut changed = false;
        for i in 0..n {
            if i == j || w.p_before[i] <= 0.0 || !matches!(self.roles[i], Some(Role::Ai(_))) {
                continue;
            }
            let delta = p_after[i] - w.p_before[i];
            if touched[i] {
                if delta >= 0.0 {
                    continue;
                }
                self.harm[i * n + j] += -delta;
                let mine: Vec<TerritoryId> =
                    conquered.iter().filter(|c| c.1 as usize == i).map(|c| c.0).collect();
                for &t in &mine {
                    self.pending.push(Pending {
                        victim: i as PlayerId,
                        harmer: w.actor,
                        territory: t,
                        harm: -delta / mine.len() as f64,
                    });
                }
                if self.record && -delta >= INCIDENT_MIN {
                    let (kind, region, territory, text) =
                        if let Some(&(_, r)) = broken.iter().find(|b| b.0 as usize == i) {
                            let name = map.def.regions[r as usize].name.clone();
                            ("bonus", Some(name.clone()), None, format!("broke its {name} bonus"))
                        } else if let Some(&t) = mine.first() {
                            let name = map.territory_name(t).to_string();
                            let text = if mine.len() > 1 {
                                format!("took {name} and {} more", mine.len() - 1)
                            } else {
                                format!("took {name}")
                            };
                            ("took", None, Some(name), text)
                        } else {
                            let t = (0..n_terr).find(|&t| w.owner[t] as usize == i && after.armies[t] < w.armies[t]);
                            let name = t.map(|t| map.territory_name(t as TerritoryId).to_string());
                            let text = match &name {
                                Some(x) => format!("attacked {x}"),
                                None => "attacked it".into(),
                            };
                            ("attacked", None, name, text)
                        };
                    self.incidents.push(Incident {
                        turn: after.turn,
                        from: w.actor,
                        to: i as PlayerId,
                        delta: round3(delta),
                        kind,
                        region,
                        territory,
                        victims: Vec::new(),
                        text,
                    });
                }
            } else if delta > 0.0 {
                self.help[i * n + j] += delta;
                if self.record && delta >= INCIDENT_MIN {
                    let text = match victims.as_slice() {
                        [v] => format!("hit P{v}"),
                        _ => "hit its rivals".into(),
                    };
                    self.incidents.push(Incident {
                        turn: after.turn,
                        from: w.actor,
                        to: i as PlayerId,
                        delta: round3(delta),
                        kind: "help",
                        region: None,
                        territory: None,
                        victims: victims.clone(),
                        text,
                    });
                }
            }
        }
        // Retakes: the actor took back territory the previous owner had taken from it.
        if matches!(self.roles[j], Some(Role::Ai(_))) {
            for &(t, prev) in &conquered {
                if let Some(k) = self.pending.iter().position(|p| p.victim == w.actor && p.harmer == prev && p.territory == t) {
                    let pd = self.pending.swap_remove(k);
                    let q = prev as usize;
                    let (kh, _) = self.kappas(j, q);
                    let (_, lo, hi, ..) = self.target_params(j, q).unwrap();
                    let b = &mut self.beta[j * n + q];
                    *b = (*b + kh * RETAKE_REFUND * pd.harm).clamp(lo, hi);
                    // Undo the harm still waiting for the next update first.
                    let h = &mut self.harm[j * n + q];
                    *h = (*h - RETAKE_REFUND * pd.harm).max(0.0);
                    changed = true;
                    if self.record && RETAKE_REFUND * pd.harm >= INCIDENT_MIN {
                        let name = map.territory_name(t).to_string();
                        self.incidents.push(Incident {
                            turn: after.turn,
                            from: prev,
                            to: w.actor,
                            delta: round3(RETAKE_REFUND * pd.harm),
                            kind: "retook",
                            region: None,
                            territory: Some(name.clone()),
                            victims: Vec::new(),
                            text: format!("lost {name} back to it"),
                        });
                    }
                }
            }
        }
        if changed {
            self.rebuild_view();
        }
    }

    /// Start of `s.current`'s turn: refresh P(win), update its attitudes, expire retakes.
    fn turn_start(&mut self, s: &GameState) {
        let n = self.n;
        self.p = self.evaluate_cached(s, self.seq);
        let i = s.current as usize;
        self.pending.retain(|p| p.harmer as usize != i);
        if let Some(Role::Ai(pers)) = self.roles[i].clone() {
            for j in 0..n {
                if j == i || !s.alive[j] {
                    continue;
                }
                let (rest0, lo, hi, ..) = self.target_params(i, j).unwrap();
                let (kh, kp) = self.kappas(i, j);
                let rest = rest0 + pers.fear * (self.p[j] - self.p[i]).max(0.0) - pers.prey * (self.p[i] - self.p[j]).max(0.0);
                let k = i * n + j;
                let b = self.beta[k];
                self.beta[k] = update(b, rest, pers.decay, kh * self.harm[k], kp * self.help[k], lo, hi);
                self.harm[k] = 0.0;
                self.help[k] = 0.0;
            }
        }
        self.rebuild_view();
    }

    /// The `attitudes` field of a `turn_end` log line (docs/log-format.md); drains the
    /// incidents logged since the last call.
    pub fn log_block(&mut self) -> Value {
        let n = self.n;
        let beta: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| round3(self.beta[i * n + j])).collect()).collect();
        let p: Vec<f64> = self.p.iter().map(|&x| round3(x)).collect();
        let incidents = std::mem::take(&mut self.incidents);
        json!({"beta": beta, "p_win": p, "incidents": incidents})
    }
}

/// One attitude update: decay toward `rest`, subtract weighted harm, add weighted help, clamp.
pub fn update(beta: f64, rest: f64, decay: f64, harm: f64, help: f64, lo: f64, hi: f64) -> f64 {
    (rest + decay * (beta - rest) - harm + help).clamp(lo, hi)
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Short label for an attitude, for the UI: friendly, warm, neutral, wary, hostile.
pub fn label(beta: f64) -> &'static str {
    if beta >= 0.4 {
        "friendly"
    } else if beta >= 0.15 {
        "warm"
    } else if beta > -0.1 {
        "neutral"
    } else if beta > -0.25 {
        "wary"
    } else {
        "hostile"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::{Map, RulesConfig};

    fn spec(s: &str) -> Result<(Option<Role>, JsonMap<String, Value>), String> {
        split_spec(&crate::AgentSpec::parse(s).unwrap().params)
    }

    #[test]
    fn spec_keys() {
        let (r, rest) = spec("greedy:attack_threshold=0.7,personality=vengeful,att_decay=0.5").unwrap();
        let Some(Role::Ai(p)) = r else { panic!() };
        assert_eq!((p.name.as_str(), p.decay, p.kappa_harm), ("vengeful", 0.5, 8.0));
        assert_eq!(rest.len(), 1);
        assert!(matches!(spec("greedy:att_leader=1").unwrap().0, Some(Role::Ai(p)) if p.name == "neutral" && p.leader == 1.0));
        assert!(matches!(spec("greedy:human=easy").unwrap().0, Some(Role::Human(Difficulty::Easy, r)) if r == Difficulty::Easy.range()));
        assert!(matches!(spec("greedy:human=hard,h_rest=-0.1").unwrap().0, Some(Role::Human(Difficulty::Hard, r)) if r.rest == -0.1 && !r.unbiased));
        assert!(matches!(spec("greedy:human=hard").unwrap().0, Some(Role::Human(Difficulty::Hard, r)) if r.unbiased));
        assert!(matches!(spec("greedy:human=expert").unwrap().0, Some(Role::Human(Difficulty::Expert, r)) if r.rest == -0.15));
        assert!(spec("greedy:human=brutal").is_err());
        assert!(spec("greedy").unwrap().0.is_none());
        assert!(spec("greedy:attitudes=false,personality=neutral").unwrap().0.is_none());
        assert!(spec("greedy:personality=nope").is_err());
        assert!(spec("greedy:human=easy,personality=neutral").is_err());
        for name in PERSONALITIES {
            assert!(Personality::preset(name).is_some());
        }
    }

    #[test]
    fn update_decays_and_clamps() {
        // Decay toward rest.
        let mut b = -0.3;
        for _ in 0..30 {
            b = update(b, 0.0, 0.85, 0.0, 0.0, -0.3, 0.3);
        }
        assert!(b.abs() < 0.01, "{b}");
        assert!((update(0.2, 0.1, 0.5, 0.0, 0.0, -1.0, 1.0) - 0.15).abs() < 1e-12);
        // Clamping.
        assert_eq!(update(0.0, 0.0, 0.85, 5.0, 0.0, -0.3, 0.3), -0.3);
        assert_eq!(update(0.0, 0.0, 0.85, 0.0, 5.0, -0.3, 0.3), 0.3);
        // Human range: Easy keeps β in its range whatever happens.
        let r = Difficulty::Easy.range();
        assert_eq!(update(0.5, r.rest, 0.85, 10.0, 0.0, r.min, r.max), r.min);
        assert!(r.min > 0.0);
    }

    #[test]
    fn hard_treats_humans_like_ais() {
        // Seat 0 an AI (vengeful), seat 1 a human on Hard, seat 2 an AI: 0's parameters toward
        // 1 and 2 are the same, and differ on Expert.
        let map = Arc::new(Map::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/twin-seas.json"))).unwrap());
        let s = GameState::new(map, Arc::new(RulesConfig::default()), 3, 1);
        let vengeful = Role::Ai(Personality::preset("vengeful").unwrap());
        let roles = |d: Difficulty| vec![Some(vengeful.clone()), Some(Role::Human(d, d.range())), Some(vengeful.clone())];
        let hard = Diplomacy::new(&s, roles(Difficulty::Hard)).unwrap();
        assert_eq!(hard.target_params(0, 1), hard.target_params(0, 2));
        assert_eq!(hard.kappas(0, 1), hard.kappas(0, 2));
        let v = hard.view();
        assert_eq!(v.mcts_mercy[1], 0.0);
        assert_eq!(v.root_penalty(0, 1), 0.0);
        let expert = Diplomacy::new(&s, roles(Difficulty::Expert)).unwrap();
        assert_ne!(expert.target_params(0, 1), expert.target_params(0, 2));
        assert_eq!(expert.beta(0, 1), -0.15);
    }

    #[test]
    fn historical_relations_seed_starting_attitudes() {
        // Europe 1805 with `nations.relations: historical`: Britain (an AI) starts hostile to
        // France and friendly to Austria; toward a human the difficulty's range clamps it.
        let map = Arc::new(Map::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/europe-naval.json"))).unwrap());
        let n = map.scenario(None).unwrap().seats();
        let mut rules = RulesConfig::preset("napoleonic-europe").unwrap();
        rules.nations.relations = engine::politics::Relations::Ahistorical;
        let off = GameState::new(map.clone(), Arc::new(rules.clone()), n as u8, 1);
        rules.nations.relations = engine::politics::Relations::Historical;
        let s = GameState::new(map, Arc::new(rules), n as u8, 1);
        let (france, britain, austria, spain) = (0, 1, 2, 5);
        let ai = Role::Ai(Personality::preset("neutral").unwrap());
        let mut roles: Vec<Option<Role>> = vec![Some(ai.clone()); 7];
        roles.resize(n, None);
        let d = Diplomacy::new(&s, roles.clone()).unwrap();
        assert_eq!(d.beta(britain, france), -0.3);
        assert_eq!(d.beta(britain, austria), 0.2);
        assert_eq!(d.beta(spain, france), 0.2);
        assert_eq!(d.beta(austria, spain), 0.0);
        assert_eq!(Diplomacy::new(&off, roles.clone()).unwrap().beta(britain, france), 0.0, "ahistorical: all at rest");
        // France a human on Easy: Britain's β toward it is clamped into Easy's [0.15, 0.6].
        roles[france] = Some(Role::Human(Difficulty::Easy, Difficulty::Easy.range()));
        let d = Diplomacy::new(&s, roles.clone()).unwrap();
        assert_eq!(d.beta(britain, france), 0.15);
        // On Normal (rest 0, [-0.3, 0.3]) the hostility shows; on Expert it starts at the floor.
        roles[france] = Some(Role::Human(Difficulty::Normal, Difficulty::Normal.range()));
        assert_eq!(Diplomacy::new(&s, roles.clone()).unwrap().beta(britain, france), -0.3);
        roles[france] = Some(Role::Human(Difficulty::Expert, Difficulty::Expert.range()));
        assert_eq!(Diplomacy::new(&s, roles).unwrap().beta(britain, france), -0.4);
    }

    #[test]
    fn mcts_mercy_fades_as_either_side_nears_winning() {
        let mut v = view(0.3, 0.9, 0.0);
        assert_eq!(v.root_penalty(0, 1), 0.0, "no mercy configured");
        v.mcts_mercy[1] = 0.5;
        // p = [0.4, 0.3, 0.3]: 0.5 · (1 − 0.3/0.9) · (1 − 0.4) · 1.3
        assert!((v.root_penalty(0, 1) - 0.5 * (1.0 - 0.3 / 0.9) * 0.6 * 1.3).abs() < 1e-12);
        v.p = vec![0.05, 0.92, 0.03];
        assert_eq!(v.root_penalty(0, 1), 0.0, "the human is about to win");
        v.p = vec![1.0, 0.0, 0.0];
        assert_eq!(v.root_penalty(0, 1), 0.0, "the AI has won");
        assert_eq!(v.root_penalty(1, 0), 0.0, "inactive seat");
    }

    fn view(beta: f64, p_fade: f64, leader: f64) -> AttitudeView {
        AttitudeView {
            n: 2,
            beta: vec![0.0, beta, 0.0, 0.0],
            p_fade: vec![1.0, p_fade, 1.0, 1.0],
            leader: vec![0.0, leader, 0.0, 0.0],
            mcts_mercy: vec![0.0; 4],
            sensitivity: vec![2.5, 0.0],
            active: vec![true, false],
            // A third player still in the game (only its P(win) matters here).
            p: vec![0.4, 0.3, 0.3],
        }
    }

    #[test]
    fn friendship_fades_near_a_win() {
        let v = view(0.3, 0.6, 0.0);
        assert!((v.beta_eff(0, 1, &[0.7, 0.3], 3) - 0.15).abs() < 1e-12);
        assert_eq!(v.beta_eff(0, 1, &[0.3, 0.6], 3), 0.0);
        assert_eq!(v.beta_eff(0, 1, &[0.1, 0.9], 3), 0.0);
        // With j the last opponent, friendship is over.
        assert_eq!(v.beta_eff(0, 1, &[0.7, 0.3], 2), 0.0);
        // Hostility doesn't fade.
        let v = view(-0.3, 0.6, 0.0);
        assert_eq!(v.beta_eff(0, 1, &[0.1, 0.9], 2), -0.3);
        // The leader term turns a fading friend into a target.
        let v = view(0.3, 0.6, 0.5);
        assert!(v.beta_eff(0, 1, &[0.1, 0.9], 2) < -0.3);
        // Inactive seats: utility is P(win).
        let mut u = Vec::new();
        view(0.3, 0.6, 0.5).utilities(&[0.4, 0.6], &mut u);
        assert_eq!(u[1], 0.6);
        assert!(u[0] < 0.4);
    }

    #[test]
    fn attack_multiplier_follows_attitude() {
        let friendly = view(0.3, 0.6, 0.0);
        let hostile = view(-0.3, 0.6, 0.0);
        assert!(friendly.attack_mult(0, 1) < 1.0);
        assert!(hostile.attack_mult(0, 1) > 1.0);
        assert_eq!(friendly.attack_mult(1, 0), 1.0);
    }

    fn recount(s: &mut GameState) {
        s.territory_count = vec![0; s.num_players as usize];
        for &o in &s.owner {
            s.territory_count[o as usize] += 1;
        }
        s.alive = s.territory_count.iter().map(|&c| c > 0).collect();
    }

    fn map(name: &str) -> Arc<Map> {
        let path = format!("{}/../../maps/{name}.json", env!("CARGO_MANIFEST_DIR"));
        Arc::new(Map::load(std::path::Path::new(&path)).unwrap())
    }

    /// Hand-built position on twin-seas: P0 holds a whole region (with 3 armies on each
    /// territory) and some scattered territories with one army; P1 attacks. Breaking the
    /// region costs P0 much more P(win) than taking a lone 1-army territory.
    #[test]
    fn harm_ordering_card_grab_vs_bonus_break() {
        let m = map("twin-seas");
        let mut s = GameState::new(m.clone(), Arc::new(RulesConfig::default()), 3, 1);
        let n = m.num_territories();
        // Pick the region with the largest bonus for P0.
        let r = (0..m.num_regions() as u16).max_by_key(|&r| m.region_bonus(r)).unwrap();
        for t in 0..n {
            s.owner[t] = (t % 3) as PlayerId;
            s.armies[t] = 3;
        }
        for &t in m.region_members(r) {
            s.owner[t as usize] = 0;
        }
        // A lone P0 territory outside the region, with 1 army, bordering P1.
        let lone = (0..n as TerritoryId)
            .find(|&t| m.region_of(t) != r && s.owner[t as usize] == 0 && m.neighbours(t).iter().any(|&x| s.owner[x as usize] == 1))
            .or_else(|| {
                (0..n as TerritoryId).find(|&t| m.region_of(t) != r && m.neighbours(t).iter().any(|&x| s.owner[x as usize] == 1))
            })
            .unwrap();
        s.owner[lone as usize] = 0;
        s.armies[lone as usize] = 1;
        let edge = *m.region_members(r).iter().find(|&&t| m.neighbours(t).iter().any(|&x| m.region_of(x) != r)).unwrap();
        recount(&mut s);
        s.turn = 5;
        s.current = 1;
        let ev = LearnedEval::builtin();
        let p0 = ev.evaluate(&s)[0];
        let take = |t: TerritoryId| {
            let mut b = s.clone();
            b.owner[t as usize] = 1;
            b.armies[t as usize] = 2;
            recount(&mut b);
            p0 - ev.evaluate(&b)[0]
        };
        let grab = take(lone);
        let brk = take(edge);
        assert!(grab > 0.0 && brk > 0.0, "grab {grab}, break {brk}");
        assert!(brk > 2.0 * grab, "bonus break {brk} should cost far more than a card grab {grab}");
    }

    /// Tracker end to end: a P1 conquest of a P0 territory registers harm toward P1 (β drops
    /// at P0's next turn), and the log block carries the incident.
    #[test]
    fn tracker_registers_harm() {
        let m = map("twin-seas");
        let roles = vec![Some(Role::Ai(Personality::preset("vengeful").unwrap())), None, None];
        let mut s = GameState::new(m.clone(), Arc::new(RulesConfig::default()), 3, 2);
        let mut dice = engine::RngDice::for_game(2);
        let mut d = Diplomacy::new(&s, roles).unwrap();
        let g = crate::greedy::GreedyAgent::new(Default::default());
        let mut harmed = false;
        while !s.is_over() && s.turn < 60 {
            let legal = s.legal_actions();
            let a = g.choose(&s, &legal);
            let before = s.clone();
            s.apply(a, &mut dice, &mut ()).unwrap();
            d.observe(&before, &s);
            let block = d.log_block();
            for inc in block["incidents"].as_array().unwrap() {
                assert_eq!(inc["to"], 0);
                harmed |= inc["delta"].as_f64().unwrap() < 0.0;
            }
            for j in 0..3 {
                let b = d.beta(0, j);
                assert!((-0.5..=0.3).contains(&b));
            }
        }
        assert!(harmed, "P0 was never harmed in 60 turns");
        assert!((1..3).any(|j| d.beta(0, j) < 0.0), "some grudge formed");
    }
}
