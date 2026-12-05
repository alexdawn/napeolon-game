//! One-step heuristic agent built on the exact battle odds. It is the first agent that writes
//! decision traces, and the first with tunable parameters.
//!
//! Besides the `Agent` impl, `GreedyAgent` is a cheap policy for search: `choose` returns the
//! action greedy would play, and `score_actions` scores every action in a list (used as
//! priors). Neither needs an `Observation` or `ActContext`, and neither allocates notes.

use crate::greedy_naval::NavalView;
use crate::util::{best_trade, fmt_action, is_border, region_share, threat};
use crate::{ActContext, Agent, Candidate, Decision, PlanNode, Trace};
use engine::{Action, BattleOdds, GameState, Observation, Phase, PlayerId, TerritoryId};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// One shared odds table for every greedy instance and thread.
pub(crate) fn odds() -> &'static BattleOdds {
    static O: OnceLock<BattleOdds> = OnceLock::new();
    O.get_or_init(|| BattleOdds::new(80))
}

/// Score given by `score_actions` to actions greedy never considers (single-roll attacks,
/// partial placements, blitzes below the threshold, non-chosen trades and fortifies).
pub const IGNORED_SCORE: f64 = -1.0;
/// Score given by `score_actions` to the best card trade (greedy always trades when it can).
pub const TRADE_SCORE: f64 = 10.0;
/// Turns of attrition a placement is charged for under the forage ruleset.
pub const FORAGE_TURNS: f64 = 2.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GreedyConfig {
    /// Minimum P(conquer) to start a blitz. Default 0.7 since 2026-11-28 (was 0.6; always
    /// serialised, so logged configs keep their value).
    pub attack_threshold: f64,
    /// Weight on completing a region (times the region bonus).
    pub region_weight: f64,
    /// Weight on progress within a region (times bonus times share gained).
    pub progress_weight: f64,
    /// Weight on breaking an opponent's complete region (times bonus).
    pub break_weight: f64,
    /// Value of the first conquest of the turn, which earns a card.
    pub card_value: f64,
    /// Value of eliminating a player, who gives up their cards.
    pub elimination_value: f64,
    /// Cost per expected army lost, relative to the value of one territory.
    pub loss_cost: f64,
    /// Weight on defending threatened borders when placing.
    pub defence_weight: f64,
    /// Use the naval heuristics on maps with seas (`greedy_naval`). The naval fields are left
    /// out of serialised configs when default, so land-map logs are unchanged.
    #[serde(skip_serializing_if = "is_true")]
    pub naval: bool,
    /// Weight on naval plan values against land scores.
    #[serde(skip_serializing_if = "is_one")]
    pub naval_weight: f64,
    /// Discount per turn until a landing.
    #[serde(skip_serializing_if = "is_default_discount")]
    pub naval_discount: f64,
    /// Armies a landing target is assumed to gain per turn waited.
    #[serde(skip_serializing_if = "is_one")]
    pub defender_growth: f64,
    /// Battle ruleset: score army attacks by retreat-aware odds with joining armies counted
    /// (`retreat_odds`), instead of fight-to-the-end odds for the lead army alone. Off by
    /// default: measured neutral in score and worse in attrition (docs/notes.md).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub retreat_odds: bool,
    /// Battle ruleset: commit another army to a declared battle while P(win) is below
    /// `join_enough`, if it raises P(win) by at least `join_gain` (joined armies take losses
    /// and leave their own territory thin).
    #[serde(skip_serializing_if = "is_default_join_enough")]
    pub join_enough: f64,
    #[serde(skip_serializing_if = "is_default_join_gain")]
    pub join_gain: f64,
    /// Battle ruleset: retreat from an army battle when P(win) drops below this.
    #[serde(skip_serializing_if = "is_default_retreat")]
    pub retreat_p: f64,
    /// Forage ruleset: weight on the attrition a placement would cause (priced at `loss_cost`
    /// per army over `FORAGE_TURNS` turns). Only matters when forage is on.
    #[serde(skip_serializing_if = "is_one")]
    pub forage_weight: f64,
    /// Bonus (fraction of the target's value) for a transport group's committed target.
    #[serde(skip_serializing_if = "is_default_commit_bonus")]
    pub commit_bonus: f64,
    /// A committed target stays worth pursuing down to `attack_threshold - commit_slack`.
    #[serde(skip_serializing_if = "is_default_commit_slack")]
    pub commit_slack: f64,
    /// Own turns after which an unfulfilled commitment is dropped.
    #[serde(skip_serializing_if = "is_default_commit_turns")]
    pub commit_turns: u32,
    /// Sea-aware terms on maps with seas (`crate::sea`): amphibious threat in border pressure
    /// and fortify targets, threat projection for transports, and fleet jobs (sea control,
    /// escort, hunting). `false` gives the earlier naval play, for comparison.
    #[serde(skip_serializing_if = "is_true")]
    pub sea_terms: bool,
    /// Weight of the amphibious threat (armies) against the land threat.
    #[serde(skip_serializing_if = "is_one")]
    pub sea_threat_weight: f64,
    /// Value per threatened enemy coast for loaded transports, as a fraction of its target value.
    #[serde(skip_serializing_if = "is_default_projection")]
    pub projection_weight: f64,
    /// Fleet jobs (with sea terms): piecemeal-attack odds, hunting, and holding seas next to
    /// our coasts.
    #[serde(skip_serializing_if = "is_true")]
    pub fleet_jobs: bool,
    /// Garrison battles (`battles.garrison`): judge garrison attacks by the typed estimate of
    /// the battle with the defender's standing joiners, not the Risk table on counts.
    #[serde(skip_serializing_if = "is_true")]
    pub garrison_odds: bool,
    /// Multi-turn invasion plans on maps with seas (`greedy_invasion`). `false` gives the
    /// earlier naval play.
    #[serde(skip_serializing_if = "is_true")]
    pub invasions: bool,
    /// P(win) the landing chain must reach (at launch, and when sizing the force).
    #[serde(skip_serializing_if = "is_default_inv_launch_p")]
    pub inv_launch_p: f64,
    /// The beachhead must keep this times the largest enemy stack next to it (plus its
    /// owner's next reinforcements).
    #[serde(skip_serializing_if = "is_one")]
    pub inv_hold: f64,
    /// Own turns a plan may run, and may go without progress.
    #[serde(skip_serializing_if = "is_default_inv_turns")]
    pub inv_turns: u32,
    #[serde(skip_serializing_if = "is_default_inv_stuck")]
    pub inv_stuck: u32,
    /// Largest plan cost to start, in turns of income.
    #[serde(skip_serializing_if = "is_default_inv_max_turns")]
    pub inv_max_turns: f64,
    /// Plans are the only invasions: normal play never loads or builds transports. `false`:
    /// the one-turn transport play runs while no plan is in force.
    #[serde(skip_serializing_if = "is_true")]
    pub inv_exclusive: bool,
    /// Beachhead hold against all adjacent enemy stacks plus the amphibious threat, not just
    /// the biggest stack (`greedy_invasion::inv_hold`).
    #[serde(skip_serializing_if = "is_false")]
    pub inv_hold_all: bool,
    /// After a landing, keep the plan going with reinforcement waves (income placed on the
    /// island, spare port armies ferried over) until the island's weakest territory of ours
    /// reaches `inv_safety`.
    #[serde(skip_serializing_if = "is_false")]
    pub inv_waves: bool,
    /// Safety at which the waves stop: armies / (adjacent enemy armies + amphibious threat +
    /// the adjacent enemies' next reinforcements + 1).
    #[serde(skip_serializing_if = "is_one")]
    pub inv_safety: f64,
    /// Unit types: raise cavalry and artillery for armies (`greedy_units`); `false` plays
    /// infantry only (typed odds still used), for comparison.
    #[serde(skip_serializing_if = "is_true")]
    pub raise: bool,
    /// Unit types: the chance that the enemy retreats from a battle an army fights (and,
    /// the same, that the army retreats), which greedy's raise comparison uses to value
    /// pursuit and the cavalry screen (`greedy_units`; 0 ignores them).
    #[serde(skip_serializing_if = "is_default_raise_retreat")]
    pub raise_retreat: f64,
    /// Weight on keeping the territory compact: a conquest scores this much more for each of
    /// our border territories it removes (a neighbour that becomes interior), and this much
    /// less if the conquered territory itself becomes a border. 0 is off. Default 1 since
    /// 2026-11-28 (it was 0, and was then left out of serialised configs): it is always
    /// serialised now, and a logged greedy config without it means 0.
    pub compact_weight: f64,
    /// Victory cities (scenario rules `length` or `victory_vp`): a city is worth this many territories
    /// more as a target, and its defence pressure counts `1 + vp_weight / 3` times. Taking
    /// the city that reaches the sudden-death VP, or one from a player at it, is worth
    /// `VP_DECISIVE` more. Only matters when victory cities are in play.
    #[serde(skip_serializing_if = "is_default_vp_weight")]
    pub vp_weight: f64,
    /// Trade zones (scenarios): a fleet move that gains us a zone's income, or takes it from
    /// an enemy (half weight), scores `trade_weight` per income point; leaving a zone we
    /// collect costs the same ("hold or raid trade"). Only matters with trade zones.
    #[serde(skip_serializing_if = "is_default_trade_weight")]
    pub trade_weight: f64,
}

pub(crate) const VP_WEIGHT: f64 = 3.0;
pub(crate) const VP_DECISIVE: f64 = 10.0;
pub(crate) const TRADE_WEIGHT: f64 = 1.0;
fn is_default_vp_weight(x: &f64) -> bool {
    *x == VP_WEIGHT
}
fn is_default_trade_weight(x: &f64) -> bool {
    *x == TRADE_WEIGHT
}

pub(crate) const RAISE_RETREAT: f64 = 0.3;
fn is_default_raise_retreat(x: &f64) -> bool {
    *x == RAISE_RETREAT
}

const COMMIT_BONUS: f64 = 0.25;
const INV_LAUNCH_P: f64 = 0.8;
const INV_TURNS: u32 = 20;
const INV_STUCK: u32 = 8;
const INV_MAX_TURNS: f64 = 5.0;
fn is_default_inv_launch_p(x: &f64) -> bool {
    *x == INV_LAUNCH_P
}
fn is_default_inv_turns(x: &u32) -> bool {
    *x == INV_TURNS
}
fn is_default_inv_stuck(x: &u32) -> bool {
    *x == INV_STUCK
}
fn is_default_inv_max_turns(x: &f64) -> bool {
    *x == INV_MAX_TURNS
}
pub(crate) const PROJECTION_WEIGHT: f64 = 0.1;
fn is_default_projection(x: &f64) -> bool {
    *x == PROJECTION_WEIGHT
}
const COMMIT_SLACK: f64 = 0.1;
const COMMIT_TURNS: u32 = 4;
fn is_default_commit_bonus(x: &f64) -> bool {
    *x == COMMIT_BONUS
}
fn is_default_commit_slack(x: &f64) -> bool {
    *x == COMMIT_SLACK
}
fn is_default_commit_turns(x: &u32) -> bool {
    *x == COMMIT_TURNS
}

fn is_true(x: &bool) -> bool {
    *x
}
fn is_false(x: &bool) -> bool {
    !*x
}
const RETREAT_P: f64 = 0.3;
const JOIN_ENOUGH: f64 = 0.9;
const JOIN_GAIN: f64 = 0.05;
fn is_default_join_enough(x: &f64) -> bool {
    *x == JOIN_ENOUGH
}
fn is_default_join_gain(x: &f64) -> bool {
    *x == JOIN_GAIN
}
fn is_default_retreat(x: &f64) -> bool {
    *x == RETREAT_P
}
fn is_one(x: &f64) -> bool {
    *x == 1.0
}
const NAVAL_DISCOUNT: f64 = 0.75;
fn is_default_discount(x: &f64) -> bool {
    *x == NAVAL_DISCOUNT
}

impl Default for GreedyConfig {
    fn default() -> Self {
        GreedyConfig {
            attack_threshold: 0.7,
            region_weight: 1.0,
            progress_weight: 0.5,
            break_weight: 0.7,
            card_value: 2.0,
            elimination_value: 4.0,
            loss_cost: 0.15,
            defence_weight: 0.5,
            naval: true,
            naval_weight: 1.0,
            naval_discount: NAVAL_DISCOUNT,
            defender_growth: 1.0,
            forage_weight: 1.0,
            retreat_p: RETREAT_P,
            retreat_odds: false,
            join_enough: JOIN_ENOUGH,
            join_gain: JOIN_GAIN,
            commit_bonus: COMMIT_BONUS,
            commit_slack: COMMIT_SLACK,
            commit_turns: COMMIT_TURNS,
            sea_terms: true,
            sea_threat_weight: 1.0,
            projection_weight: PROJECTION_WEIGHT,
            fleet_jobs: true,
            garrison_odds: true,
            invasions: true,
            inv_launch_p: INV_LAUNCH_P,
            inv_hold: 1.0,
            inv_turns: INV_TURNS,
            inv_stuck: INV_STUCK,
            inv_max_turns: INV_MAX_TURNS,
            inv_exclusive: true,
            inv_waves: false,
            inv_hold_all: false,
            inv_safety: 1.0,
            raise: true,
            raise_retreat: RAISE_RETREAT,
            compact_weight: 1.0,
            vp_weight: VP_WEIGHT,
            trade_weight: TRADE_WEIGHT,
        }
    }
}

#[derive(Clone)]
pub struct GreedyAgent {
    pub(crate) cfg: GreedyConfig,
    me: PlayerId,
    /// Naval commitments (target per loaded transport), kept by `act` only. A greedy used as
    /// a search policy never acts, so it plans without memory.
    pub(crate) commits: Vec<crate::greedy_naval::Commit>,
    /// The invasion plan in force (`greedy_invasion`), kept by `act` only, and recently
    /// aborted targets `(region, staging sea, until turn)`.
    pub(crate) invasion: Option<crate::greedy_invasion::Invasion>,
    pub(crate) inv_tabu: Vec<(engine::map::RegionId, engine::SeaId, u32)>,
    /// Public attitudes (`ActContext::attitudes`): scale target values by
    /// `AttitudeView::attack_mult` of the acting player toward the owner. Set by `act`, or by
    /// a search that uses greedy as its policy.
    pub att: Option<std::sync::Arc<crate::attitudes::AttitudeView>>,
    /// Human seats (`ActContext::humans`), for the offers made to them.
    pub humans: u32,
}

struct Scored {
    action: Action,
    score: f64,
    /// Only built when explaining (tracing).
    note: Option<String>,
}

impl Scored {
    fn new(action: Action, score: f64, note: Option<String>) -> Self {
        Scored { action, score, note }
    }
}

/// What greedy does in a state: a fixed action, or the best of some scored candidates.
enum Choice {
    Fixed(Action),
    Scored(Vec<Scored>),
}

/// First candidate with the highest score (same tie-breaking as a stable descending sort).
fn argmax(cands: &[Scored]) -> usize {
    let mut best = 0;
    for (i, c) in cands.iter().enumerate().skip(1) {
        if c.score > cands[best].score {
            best = i;
        }
    }
    best
}

/// `garrison_odds`: count odds below this skip the typed garrison-battle estimate.
const GARRISON_PREFILTER: f64 = 0.4;

impl GreedyAgent {
    pub fn new(cfg: GreedyConfig) -> Self {
        GreedyAgent { cfg, me: 0, commits: Vec::new(), invasion: None, inv_tabu: Vec::new(), att: None, humans: 0 }
    }

    /// Value of conquering `to`, ignoring the cost of the battle. Reasons are collected into
    /// `why` only when it is given.
    pub(crate) fn target_value(&self, s: &GameState, to: TerritoryId, mut why: Option<&mut Vec<String>>) -> f64 {
        let me = s.current;
        let r = s.map.region_of(to);
        let bonus = s.map.region_bonus(r) as f64;
        let members = s.map.region_members(r).len() as f64;
        let owner = s.owner[to as usize];
        let mut v = 1.0;
        let mut say = |msg: &dyn Fn() -> String| {
            if let Some(w) = why.as_deref_mut() {
                w.push(msg());
            }
        };
        let share_after = region_share(s, me, r) + 1.0 / members;
        v += self.cfg.progress_weight * bonus * (1.0 / members);
        if share_after >= 0.999 {
            v += self.cfg.region_weight * bonus;
            say(&|| format!("completes region (+{bonus})"));
        }
        if s.owns_region(owner, r) {
            v += self.cfg.break_weight * bonus;
            say(&|| "breaks enemy region".into());
        }
        if self.cfg.compact_weight != 0.0 {
            let d = border_change(s, me, to);
            v -= self.cfg.compact_weight * d as f64;
            say(&|| format!("border change {d:+}"));
        }
        if !s.conquered_this_turn {
            v += self.cfg.card_value;
            say(&|| "earns card".into());
        }
        if s.territory_count[owner as usize] == 1 {
            v += self.cfg.elimination_value + s.hands[owner as usize].len() as f64;
            say(&|| "eliminates player".into());
        }
        if self.cfg.vp_weight != 0.0 && s.vp_cities().contains(&to) {
            v += self.cfg.vp_weight;
            let need = s.rules.scenario_rules.sudden_death_vp().unwrap_or(u32::MAX);
            if s.vp(me) + 1 >= need || (!s.is_minor(owner) && s.vp(owner) >= need) {
                v += VP_DECISIVE;
                say(&|| "decides victory cities".into());
            }
            say(&|| "victory city".into());
        }
        if let Some(att) = &self.att {
            let m = att.attack_mult(me, owner);
            if m != 1.0 {
                v *= m;
                say(&|| format!("attitude x{m:.2}"));
            }
        }
        v
    }

    /// `(score, P(win))` of blitzing `to` with `attackers` fighting armies.
    pub(crate) fn blitz_score(&self, s: &GameState, attackers: u32, to: TerritoryId, why: Option<&mut Vec<String>>) -> (f64, f64) {
        let d = s.defence_armies(to);
        let p = odds().p_win(attackers, d);
        let (ea, _) = odds().expected_survivors(attackers, d);
        let expected_loss = attackers as f64 - ea;
        let v = self.target_value(s, to, why);
        (p * v - self.cfg.loss_cost * expected_loss, p)
    }

    /// `(score, P(win))` of a garrison attack from `from` on `to`: under garrison battles the
    /// typed estimate of the battle with the defender's standing joiners (`garrison_odds`),
    /// else `blitz_score` on counts.
    pub(crate) fn garrison_score(&self, s: &GameState, from: TerritoryId, to: TerritoryId, why: Option<&mut Vec<String>>) -> (f64, f64) {
        if self.cfg.garrison_odds && s.garrison_battles() {
            // A cheap filter first: attacks the count odds call hopeless stay out (joining
            // defenders only lower the odds).
            let quick = self.blitz_score(s, s.attack_units(from), to, None);
            if quick.1 < GARRISON_PREFILTER {
                return quick;
            }
            let (a, d, dm) = s.preview_garrison_battle(from, to);
            let (p, loss) = engine::units::estimate_with(&a, &d, true, &s.combat_with(false, dm));
            let v = self.target_value(s, to, why);
            return (p * v - self.cfg.loss_cost * loss, p);
        }
        self.blitz_score(s, s.attack_units(from), to, why)
    }

    /// Score and P(win) of a blitz action, with an optional note.
    fn scored_blitz(&self, s: &GameState, from: TerritoryId, to: TerritoryId, explain: bool) -> (f64, f64, Option<String>) {
        let mut why = explain.then(Vec::new);
        let (score, p) = self.garrison_score(s, from, to, why.as_mut());
        let note = why.map(|w| format!("P(win)={p:.2} {}", w.join(", ")));
        (score, p, note)
    }

    fn attack_candidates(&self, s: &GameState, legal: &[Action], explain: bool) -> Vec<Scored> {
        let view = self.naval_view(s);
        let mut out: Vec<Scored> = legal
            .iter()
            .filter_map(|a| match *a {
                Action::Blitz { from, to } => {
                    let (score, p, note) = self.scored_blitz(s, from, to, explain);
                    (p >= self.cfg.attack_threshold).then(|| Scored::new(*a, score, note))
                }
                Action::Load { .. } | Action::MoveShip { .. } | Action::Unload { .. } => {
                    let score = self.naval_score(s, view.as_ref()?, a)?;
                    Some(Scored::new(*a, score, explain.then(|| "naval".into())))
                }
                Action::MarchArmy { marshal, to } => {
                    let score = self.march_score(s, marshal, to)?;
                    Some(Scored::new(*a, score, explain.then(|| "army".into())))
                }
                Action::MarchThrough { marshal, to, .. } => {
                    let score = self.march_through_score(s, marshal, to)?;
                    Some(Scored::new(*a, score, explain.then(|| "army through access".into())))
                }
                _ => None,
            })
            .collect();
        out.push(Scored::new(Action::EndAttack, 0.0, explain.then(|| "stop".into())));
        out
    }

    /// The naval picture, on maps with seas when the naval heuristics are on.
    fn naval_view(&self, s: &GameState) -> Option<NavalView> {
        if self.cfg.naval {
            NavalView::new(self, s)
        } else {
            None
        }
    }

    /// Placement score for putting `count` armies on border territory `t` (plus, on maps
    /// with seas, the plan value they add to transports waiting to load there).
    fn placement_score(&self, s: &GameState, v: Option<&NavalView>, t: TerritoryId, count: u32) -> (f64, f64, f64) {
        if s.rules.forage.enabled {
            return self.forage_placement_score(s, v, t, count);
        }
        self.placement_score_abs(s, v, t, count)
    }

    /// Placement score under forage limits: the *gain* from placing (better attack from here,
    /// defence only for armies within the territory's forage room), minus the attrition the
    /// extra armies cause. Absolute stack scores would keep piling onto a saturated border; with
    /// gains, a full border loses to an interior territory with room.
    fn forage_placement_score(&self, s: &GameState, v: Option<&NavalView>, t: TerritoryId, count: u32) -> (f64, f64, f64) {
        let (with, attack, pressure) = self.placement_score_abs(s, v, t, count);
        let (without, attack0, _) = self.placement_score_abs(s, v, t, 0);
        let room = s.forage_limit(t).saturating_sub(s.armies[t as usize]);
        let defended = if count > 0 { room.min(count) as f64 / count as f64 } else { 0.0 };
        // `with - without` holds the attack gain and the attrition penalty; pressure cancels out
        // there, so add it back for the armies the territory can feed.
        let score = with - without + self.cfg.defence_weight * pressure * defended;
        (score, attack - attack0, pressure)
    }

    fn placement_score_abs(&self, s: &GameState, v: Option<&NavalView>, t: TerritoryId, count: u32) -> (f64, f64, f64) {
        let me = s.current;
        let a = s.armies[t as usize] + count;
        let best_attack = s
            .map
            .neighbours(t)
            .iter()
            .filter(|&&n| s.owner[n as usize] != me)
            .map(|&n| self.blitz_score(s, a.saturating_sub(1), n, None).0)
            .fold(0.0, f64::max);
        let thr = self.total_threat(s, v, t);
        let mut pressure = (thr / (s.armies[t as usize] as f64 + 1.0)).min(3.0);
        if self.cfg.vp_weight != 0.0 && s.vp_cities().contains(&t) {
            pressure *= 1.0 + self.cfg.vp_weight / 3.0;
        }
        let staging = if v.is_some() { self.staging_bonus(s, v, t, count) } else { 0.0 };
        let mut score = best_attack + self.cfg.defence_weight * pressure + staging;
        if s.rules.forage.enabled {
            // Attrition is paid after our own attacks (at the end of this turn, or the start of
            // the next): armies an attack from here will move out don't stay to starve. Charge
            // only the stack expected to remain.
            let stays = |stack: u32| self.standing_after_attack(s, t, stack);
            let extra = s.attrition_for(t, stays(a)).saturating_sub(s.attrition_for(t, stays(s.armies[t as usize])));
            score -= self.cfg.forage_weight * FORAGE_TURNS * self.cfg.loss_cost * extra as f64;
        }
        (score, best_attack, pressure)
    }

    /// Armies expected to remain on `t` (holding `stack`) after greedy's attack from it: if
    /// some enemy neighbour can be taken at `attack_threshold`, the armies that attack (all
    /// but one, as a blitz does) leave with probability P(win); otherwise all stay.
    fn standing_after_attack(&self, s: &GameState, t: TerritoryId, stack: u32) -> u32 {
        let me = s.current;
        let attackers = stack.saturating_sub(1);
        let p = s
            .map
            .neighbours(t)
            .iter()
            .filter(|&&n| s.owner[n as usize] != me)
            .map(|&n| odds().p_win(attackers, s.defence_armies(n)))
            .fold(0.0, f64::max);
        if attackers == 0 || p < self.cfg.attack_threshold {
            return stack;
        }
        (stack as f64 - p * attackers as f64).round().max(1.0) as u32
    }

    /// Armies greedy places on `t` from a pool of `pool`: all of them, except under forage
    /// limits, where it places what is useful there and decides again with the rest. Useful is
    /// the larger of the territory's forage headroom and the armies its easiest attack needs to
    /// reach `attack_threshold` (attacking armies leave on a conquest, so they don't stay to
    /// starve), at least 1.
    pub fn place_count(&self, s: &GameState, t: TerritoryId, pool: u32) -> u32 {
        if s.phase == Phase::SetupPlace {
            return pool;
        }
        // City-only recruiting: no more than the pool buys there.
        let pool = if s.city_recruiting() { pool.min(s.place_cap(t)).max(1) } else { pool };
        // Marshal ruleset: no more than the territory can muster.
        let room = s.muster_room(t);
        if !s.rules.forage.enabled {
            return pool.min(room).max(1);
        }
        let me = s.current;
        let here = s.armies[t as usize];
        let headroom = s.forage_limit(t).saturating_sub(here);
        if s.marshals_on() {
            // Garrison attacks use at most the garrison cap, so units beyond the territory's
            // forage (trains included) would only starve in an army: muster what it can feed.
            return headroom.clamp(1, pool).min(room.max(1));
        }
        let need = s
            .map
            .neighbours(t)
            .iter()
            .filter(|&&n| s.owner[n as usize] != me)
            .filter_map(|&n| {
                let d = s.defence_armies(n);
                // Smallest stack (fighting armies + 1 left behind) reaching the threshold.
                (1..=here + pool).find(|&a| odds().p_win(a, d) >= self.cfg.attack_threshold).map(|a| (a + 1).saturating_sub(here))
            })
            .filter(|&k| k <= pool)
            .min()
            .unwrap_or(0);
        headroom.max(need).clamp(1, pool).min(room.max(1))
    }

    /// Territories greedy places on: borders, or all of them if none borders an enemy.
    /// Threat to `t`: adjacent enemy armies, plus (sea terms) the amphibious threat.
    fn total_threat(&self, s: &GameState, v: Option<&NavalView>, t: TerritoryId) -> f64 {
        threat(s, t) as f64 + v.map_or(0.0, |v| self.cfg.sea_threat_weight * v.coast_threat(t))
    }

    /// A front line: a land border, or (sea terms) a coast facing an amphibious threat of at
    /// least one army.
    fn is_front(&self, s: &GameState, v: Option<&NavalView>, t: TerritoryId) -> bool {
        is_border(s, t) || (self.cfg.sea_threat_weight > 0.0 && v.is_some_and(|v| v.coast_threat(t) >= 1.0))
    }

    fn placement_targets<'a>(&'a self, s: &'a GameState, v: Option<&'a NavalView>) -> impl Iterator<Item = TerritoryId> + 'a {
        let me = s.current;
        let is_border = move |s: &GameState, t: TerritoryId| self.is_front(s, v, t);
        // Under forage limits a big pool may not fit on the borders: interior territories with
        // room are candidates too (they score only by the attrition they avoid).
        let any_border = !s.rules.forage.enabled && s.owned_by(me).any(|t| is_border(s, t));
        // Marshal ruleset: only territories with room to muster: borders with room, else any
        // territory with room, else (nothing has room; the units are lost) the usual set.
        let room = |t: TerritoryId| !s.marshals_on() || s.muster_room(t) > 0;
        // City-only recruiting: only the cities where the pool buys a unit.
        let city = s.city_recruiting();
        let site = move |t: TerritoryId| !city || s.place_cap(t) > 0;
        let border_room = any_border && s.owned_by(me).any(|t| site(t) && is_border(s, t) && room(t));
        let any_room = s.owned_by(me).any(|t| site(t) && room(t));
        s.owned_by(me).filter(move |&t| site(t)).filter(move |&t| {
            if border_room {
                is_border(s, t) && room(t)
            } else if any_room {
                room(t)
            } else {
                !any_border || is_border(s, t)
            }
        })
    }

    /// Best placement score for `count` armies (`count` may be 0: the stacks as they are).
    fn best_placement(&self, s: &GameState, v: Option<&NavalView>, count: u32) -> f64 {
        self.placement_targets(s, v).map(|t| self.placement_score(s, v, t, count).0).fold(f64::MIN, f64::max)
    }

    /// Ship builds with their scores (empty on land maps).
    fn build_candidates(&self, s: &GameState, v: Option<&NavalView>, legal: &[Action], explain: bool) -> Vec<Scored> {
        let Some(view) = v else { return Vec::new() };
        let mut reduced: Vec<(u32, f64)> = Vec::new();
        legal
            .iter()
            .filter_map(|a| match *a {
                Action::Build { zone, ship_kind } => {
                    let left = s.pool.saturating_sub(s.build_cost(zone, ship_kind));
                    let base = match reduced.iter().find(|x| x.0 == left) {
                        Some(x) => x.1,
                        None => {
                            let b = self.best_placement(s, v, left);
                            reduced.push((left, b));
                            b
                        }
                    };
                    let score = self.build_score(s, view, zone, ship_kind, base);
                    (score > IGNORED_SCORE).then(|| Scored::new(*a, score, explain.then(|| format!("plan value over placing {left} armies"))))
                }
                _ => None,
            })
            .collect()
    }

    fn placement_candidates(&self, s: &GameState, legal: &[Action], count: u32, explain: bool) -> Vec<Scored> {
        // Border territories; with none (possible on maps with seas, e.g. owning a whole
        // island group), all of them. On maps with seas, ship builds compete too.
        let view = self.naval_view(s);
        let mut out: Vec<Scored> = self
            .placement_targets(s, view.as_ref())
            .map(|t| {
                let count = self.place_count(s, t, count);
                let (score, best_attack, pressure) = self.placement_score(s, view.as_ref(), t, count);
                Scored::new(
                    Action::Place { territory: t, count },
                    score,
                    explain.then(|| format!("attack {best_attack:.2}, pressure {pressure:.2}")),
                )
            })
            .collect();
        out.extend(self.build_candidates(s, view.as_ref(), legal, explain));
        // Treasury: banking scores 0, so it wins when no placement gains anything (under
        // forage limits a placement's score is its gain, negative when it only starves).
        if legal.contains(&Action::Bank) {
            out.push(Scored::new(Action::Bank, 0.0, explain.then(|| "bank: no placement gains".into())));
        }
        out
    }

    fn setup_score(&self, s: &GameState, t: TerritoryId) -> (f64, f64) {
        let r = s.map.region_of(t);
        let share = region_share(s, s.current, r);
        let border = is_border(s, t) as u32 as f64;
        (share * s.map.region_bonus(r) as f64 + border - 0.1 * s.armies[t as usize] as f64, share)
    }

    fn setup_candidates(&self, s: &GameState, explain: bool) -> Vec<Scored> {
        s.owned_by(s.current)
            .map(|t| {
                let (score, share) = self.setup_score(s, t);
                Scored::new(
                    Action::Place { territory: t, count: 1 },
                    score,
                    explain.then(|| format!("region share {share:.2}")),
                )
            })
            .collect()
    }

    fn occupy_count(&self, s: &GameState, from: TerritoryId, to: TerritoryId, min: u32) -> u32 {
        let max = s.occupy_max(from);
        let min = min.min(max);
        let tf = threat(s, from) as f64;
        let tt = threat(s, to) as f64;
        if tf == 0.0 {
            return max;
        }
        // Split what we can move in proportion to the threat each side faces.
        let movable = (s.armies[from as usize] + s.armies[to as usize]) as f64;
        let want = (movable * tt / (tf + tt)).round() as u32;
        want.clamp(min, max)
    }

    fn fortify_action(&self, s: &GameState) -> Option<Action> {
        if s.marshals_on() {
            return self.marshal_fortify(s);
        }
        if s.rules.forage.enabled {
            return self.forage_fortify(s);
        }
        let me = s.current;
        // Biggest interior stack -> connected front with the highest threat ratio. With sea
        // terms, coasts facing an amphibious threat are fronts too.
        let view = self.naval_view(s);
        let v = view.as_ref();
        let from = s
            .owned_by(me)
            .filter(|&t| !self.is_front(s, v, t) && s.armies[t as usize] > 1)
            .max_by_key(|&t| s.armies[t as usize])?;
        let comp = s.owned_components(me);
        let to = s
            .owned_by(me)
            .filter(|&t| t != from && self.is_front(s, v, t) && comp[t as usize] == comp[from as usize])
            .max_by(|&a, &b| {
                let ra = self.total_threat(s, v, a) / s.armies[a as usize] as f64;
                let rb = self.total_threat(s, v, b) / s.armies[b as usize] as f64;
                ra.partial_cmp(&rb).unwrap()
            })?;
        let action = Action::Fortify { from, to, count: s.armies[from as usize] - 1 };
        s.check(&action).ok()?;
        Some(action)
    }

    /// Fortify under forage limits: relieve the territory furthest over its limit, moving the
    /// excess to the connected territory with the most room (borders first, then by threat
    /// ratio). With no excess anywhere, the usual interior-to-border move, but no more than the
    /// destination can feed.
    fn forage_fortify(&self, s: &GameState) -> Option<Action> {
        let me = s.current;
        let comp = s.owned_components(me);
        let room = |t: TerritoryId| s.forage_limit(t).saturating_sub(s.armies[t as usize]);
        let ratio = |t: TerritoryId| threat(s, t) as f64 / s.armies[t as usize] as f64;
        let excess = |t: TerritoryId| s.armies[t as usize].saturating_sub(s.forage_limit(t));
        let best_dest = |from: TerritoryId, border_only: bool| {
            s.owned_by(me)
                .filter(|&t| t != from && comp[t as usize] == comp[from as usize] && room(t) > 0)
                .filter(|&t| !border_only || is_border(s, t))
                .max_by(|&a, &b| {
                    (is_border(s, a), room(a)).cmp(&(is_border(s, b), room(b))).then(ratio(a).total_cmp(&ratio(b)))
                })
        };
        let action = if let Some(from) = s.owned_by(me).filter(|&t| excess(t) > 0).max_by_key(|&t| (excess(t), t)) {
            let to = best_dest(from, false)?;
            let count = excess(from).min(room(to)).min(s.armies[from as usize] - 1).max(1);
            Action::Fortify { from, to, count }
        } else {
            let from = s
                .owned_by(me)
                .filter(|&t| !is_border(s, t) && s.armies[t as usize] > 1)
                .max_by_key(|&t| s.armies[t as usize])?;
            let to = best_dest(from, true)?;
            Action::Fortify { from, to, count: (s.armies[from as usize] - 1).min(room(to)) }
        };
        s.check(&action).ok()?;
        Some(action)
    }

    fn fortify_candidates(&self, s: &GameState, explain: bool) -> Vec<Scored> {
        let mut cands: Vec<Scored> = self
            .fortify_action(s)
            .map(|a| Scored::new(a, 1.0, explain.then(|| "interior stack to most threatened border".into())))
            .into_iter()
            .collect();
        cands.push(Scored::new(Action::EndTurn, 0.0, explain.then(|| "no useful move".into())));
        cands
    }

    fn decide(&self, s: &GameState, legal: &[Action], explain: bool) -> Choice {
        let choice = self.decide_any(s, legal, explain);
        if !s.city_recruiting() || !matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade) {
            return choice;
        }
        // City-only recruiting: a placement aimed off the cities goes to the nearest city.
        let fix = |a: Action| crate::util::legalize_placement(s, a, legal);
        match choice {
            Choice::Fixed(a) => Choice::Fixed(fix(a)),
            Choice::Scored(mut c) => {
                for x in c.iter_mut() {
                    x.action = fix(x.action);
                }
                Choice::Scored(c)
            }
        }
    }

    fn decide_any(&self, s: &GameState, legal: &[Action], explain: bool) -> Choice {
        // Offers: the responder answers by the shared rule.
        if matches!(s.phase, Phase::Respond | Phase::AccessEnd) {
            return Choice::Fixed(crate::diplomacy::interlude_action(s, legal, self.att.as_deref(), self.humans).unwrap_or(legal[0]));
        }
        // Breakable treaties: break only when the attacks it opens clearly beat the cost.
        if let Some(a) = self.break_action(s, legal) {
            return Choice::Fixed(a);
        }
        // Marshal ruleset: levels won are spent first.
        if let Some(l) = self.best_level_up(s, legal) {
            return Choice::Fixed(l);
        }
        // Scenario reforms: before an invasion plan spends the pool (after any trade).
        if matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade) && best_trade(s, legal).is_none() {
            if let Some(r) = crate::util::scenario_action(s, legal, self.att.as_deref(), self.humans) {
                return Choice::Fixed(r);
            }
        }
        // Uprisings: liberating rebels who side with us is free.
        if let Some(a) = crate::util::liberate_action(s, legal) {
            return Choice::Fixed(a);
        }
        // Marshal landings (Napoleonic rules): the plan's action first.
        if let Some(a) = self.landing_action(s, legal).or_else(|| self.landing_build(s, legal)) {
            return Choice::Fixed(a);
        }
        // Invasion plan: its action first; otherwise normal play doesn't load or build
        // transports, and leaves the plan's ships alone.
        let inv = self.inv_override(s, legal);
        if let Some((_, Some(a))) = &inv {
            return Choice::Fixed(*a);
        }
        let choice = self.decide_normal(s, legal, explain);
        let choice = match choice {
            Choice::Scored(mut c) if self.landings_on(s) => {
                c.retain(|x| !self.landing_blocks(s, &x.action));
                Choice::Scored(c)
            }
            choice => choice,
        };
        match choice {
            Choice::Scored(mut c) if self.inv_on(s) => {
                let st = inv.as_ref().map(|x| &x.0);
                c.retain(|x| !self.inv_blocked(s, st, &x.action));
                Choice::Scored(c)
            }
            choice => choice,
        }
    }

    fn decide_normal(&self, s: &GameState, legal: &[Action], explain: bool) -> Choice {
        match s.phase {
            Phase::Reinforce | Phase::ForcedTrade => {
                if let Some(t) = best_trade(s, legal) {
                    return Choice::Fixed(t);
                }
                if let Some(r) = crate::util::scenario_action(s, legal, self.att.as_deref(), self.humans) {
                    return Choice::Fixed(r);
                }
                if let Some(r) = self.raise_action(s, legal) {
                    return Choice::Fixed(r);
                }
                Choice::Scored(self.placement_candidates(s, legal, s.pool, explain))
            }
            Phase::PlaceAfterTrade => {
                if let Some(r) = crate::util::scenario_action(s, legal, self.att.as_deref(), self.humans) {
                    return Choice::Fixed(r);
                }
                if let Some(r) = self.raise_action(s, legal) {
                    return Choice::Fixed(r);
                }
                Choice::Scored(self.placement_candidates(s, legal, s.pool, explain))
            }
            Phase::SetupPlace => Choice::Scored(self.setup_candidates(s, explain)),
            Phase::Attack => Choice::Scored(self.attack_candidates(s, legal, explain)),
            Phase::Occupy { from, to, min } => {
                Choice::Fixed(Action::Occupy { count: self.occupy_count(s, from, to, min) })
            }
            Phase::Fortify => Choice::Scored(self.fortify_candidates(s, explain)),
            Phase::Join if s.units_on() => Choice::Fixed(self.join_typed(s, legal).unwrap_or(legal[0])),
            Phase::Battle if s.units_on() => Choice::Fixed(self.battle_typed(s, legal).unwrap_or(legal[0])),
            Phase::Join => Choice::Fixed(
                crate::marshal_util::join_action(s, legal, crate::marshal_util::join_for_odds(self.cfg.join_enough, self.cfg.join_gain))
                    .unwrap_or(legal[0]),
            ),
            Phase::Battle => Choice::Fixed(
                crate::marshal_util::battle_action(s, legal, crate::marshal_util::retreat_below(self.cfg.retreat_p))
                    .unwrap_or(legal[0]),
            ),
            Phase::GameOver | Phase::Respond | Phase::AccessEnd => Choice::Fixed(legal[0]),
        }
    }

    /// The action greedy plays in `s` (possibly a legal action not in `legal`, e.g. an
    /// occupy count between the canonical ones). Same result as `act`, without tracing.
    pub fn choose(&self, s: &GameState, legal: &[Action]) -> Action {
        match self.decide(s, legal, false) {
            Choice::Fixed(a) => a,
            Choice::Scored(c) => c[argmax(&c)].action,
        }
    }

    /// Score every action in `legal` (in order) into `out` as `(action, score)`. The action
    /// `choose` would play scores highest; actions greedy never considers get
    /// `IGNORED_SCORE` (below `EndAttack`/`EndTurn`, which score 0).
    pub fn score_actions(&self, s: &GameState, legal: &[Action], out: &mut Vec<(Action, f64)>) {
        out.clear();
        let trade = match s.phase {
            Phase::Reinforce | Phase::ForcedTrade => best_trade(s, legal),
            _ => None,
        };
        let fortify = if s.phase == Phase::Fortify { self.fortify_action(s) } else { None };
        // As in `placement_targets`: border territories, or all of them if none borders (or
        // under forage limits).
        let view = self.naval_view(s);
        let any_border = matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade)
            && !s.rules.forage.enabled
            && s.owned_by(s.current).any(|t| self.is_front(s, view.as_ref(), t));
        let builds = match s.phase {
            Phase::Reinforce | Phase::PlaceAfterTrade if trade.is_none() => {
                self.build_candidates(s, view.as_ref(), legal, false)
            }
            _ => Vec::new(),
        };
        let reform = if trade.is_none() { crate::util::reform_action(s, legal) } else { None };
        let appease = if trade.is_none() { crate::util::appease_action(s, legal) } else { None };
        let subsidy = if trade.is_none() { crate::util::subsidy_action(s, legal, self.att.as_deref()) } else { None };
        let offer = if trade.is_none() { crate::diplomacy::propose_action(s, legal, self.att.as_deref(), self.humans) } else { None };
        let respond = crate::diplomacy::interlude_action(s, legal, self.att.as_deref(), self.humans);
        let breaking = self.break_action(s, legal);
        for &a in legal {
            let score = match a {
                Action::Appease { .. } => {
                    if Some(a) == appease {
                        TRADE_SCORE
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::Subsidy { .. } => {
                    if Some(a) == subsidy {
                        TRADE_SCORE
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::Offer { .. } => {
                    if Some(a) == offer {
                        TRADE_SCORE
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::Respond { .. } | Action::Counter { .. } | Action::AccessEnd { .. } => {
                    if Some(a) == respond {
                        TRADE_SCORE
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::BreakTreaty { .. } => {
                    if Some(a) == breaking {
                        INVASION_SCORE
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::MarchThrough { marshal, to, .. } => {
                    if s.phase == Phase::Attack {
                        self.march_through_score(s, marshal, to).unwrap_or(IGNORED_SCORE)
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::Reform => {
                    if reform.is_some() {
                        TRADE_SCORE
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::TradeCards { .. } => {
                    if Some(a) == trade {
                        TRADE_SCORE
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::Place { territory, count } => {
                    if s.phase == Phase::SetupPlace {
                        self.setup_score(s, territory).0
                    } else if count == self.place_count(s, territory, s.pool)
                        && (!any_border || self.is_front(s, view.as_ref(), territory))
                        && trade.is_none()
                        && self.placement_targets(s, view.as_ref()).any(|t| t == territory)
                    {
                        self.placement_score(s, view.as_ref(), territory, count).0
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::Blitz { from, to } => {
                    let (score, p) = self.garrison_score(s, from, to, None);
                    if p >= self.cfg.attack_threshold {
                        score
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::Attack { .. } => IGNORED_SCORE,
                // Unit types: raises and typed moves are chosen in `act`, not scored here.
                Action::Raise { .. } | Action::OccupyUnits { .. } | Action::FortifyUnits { .. } => IGNORED_SCORE,
                Action::Build { .. } => builds.iter().find(|b| b.action == a).map_or(IGNORED_SCORE, |b| b.score),
                Action::Bank => {
                    if trade.is_none() && crate::util::bank_action(s, legal).is_some() {
                        TRADE_SCORE
                    } else if trade.is_none() {
                        0.0
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::Load { .. }
                | Action::MoveShip { .. }
                | Action::Unload { .. }
                | Action::LoadUnits { .. }
                | Action::Embark { .. }
                | Action::MoveGroup { .. }
                | Action::JoinGroup { .. }
                | Action::SplitShip { .. }
                | Action::UnloadGroup { .. } => view
                    .as_ref()
                    .filter(|_| s.phase == Phase::Attack)
                    .and_then(|v| self.naval_score(s, v, &a))
                    .unwrap_or(IGNORED_SCORE),
                Action::MarchArmy { marshal, to } => {
                    if s.phase == Phase::Attack {
                        self.march_score(s, marshal, to).unwrap_or(IGNORED_SCORE)
                    } else {
                        IGNORED_SCORE
                    }
                }
                Action::LevelUp { .. } => self.level_score(s, legal, &a),
                Action::ContinueBattle | Action::RetreatBattle | Action::JoinBattle { .. } => {
                    let pick = if s.phase == Phase::Join {
                        crate::marshal_util::join_action(s, legal, crate::marshal_util::join_for_odds(self.cfg.join_enough, self.cfg.join_gain))
                    } else {
                        crate::marshal_util::battle_action(s, legal, crate::marshal_util::retreat_below(self.cfg.retreat_p))
                    };
                    if pick == Some(a) { 1.0 } else { IGNORED_SCORE }
                }
                Action::EndAttack | Action::EndTurn => 0.0,
                Action::Occupy { count } => match s.phase {
                    Phase::Occupy { from, to, min } => {
                        // 1 for greedy's count, falling linearly to 0 across the allowed range.
                        let want = self.occupy_count(s, from, to, min) as f64;
                        let span = s.occupy_max(from).saturating_sub(min).max(1) as f64;
                        1.0 - (count as f64 - want).abs() / span
                    }
                    _ => IGNORED_SCORE,
                },
                Action::Fortify { .. } => {
                    if Some(a) == fortify {
                        1.0
                    } else {
                        IGNORED_SCORE
                    }
                }
            };
            out.push((a, score));
        }
        // Marshal landings: the plan's action wins; army transports are the plan's.
        if self.landings_on(s) {
            let a = self.landing_action(s, legal).or_else(|| self.landing_build(s, legal));
            for (b, score) in out.iter_mut() {
                if Some(*b) == a {
                    *score = INVASION_SCORE;
                } else if self.landing_blocks(s, b) {
                    *score = IGNORED_SCORE;
                }
            }
        }
        // As in `decide`: the invasion's action wins, and normal play's blocked actions drop.
        if self.inv_on(s) {
            let inv = self.inv_override(s, legal);
            let a = inv.as_ref().and_then(|x| x.1);
            let st = inv.as_ref().map(|x| &x.0);
            for (b, score) in out.iter_mut() {
                if Some(*b) == a {
                    *score = INVASION_SCORE;
                } else if a.is_none() && self.inv_blocked(s, st, b) {
                    *score = IGNORED_SCORE;
                }
            }
        }
    }
}

impl GreedyAgent {
    /// A march through access territory scores as the march into `to` would, a little less
    /// (it takes two marches).
    pub(crate) fn march_through_score(&self, s: &GameState, marshal: engine::MarshalId, to: TerritoryId) -> Option<f64> {
        self.march_score(s, marshal, to).map(|v| 0.9 * v)
    }

    /// Breakable treaties (`nations.breakable`), attack phase: break with a partner when the
    /// best two attacks it opens (garrison blitzes and army marches at P(win) >= 0.9) are
    /// worth more than twice the cost (`diplomacy::break_cost`), it isn't a friend, and the
    /// treaty has more than a round left.
    pub(crate) fn break_action(&self, s: &GameState, legal: &[Action]) -> Option<Action> {
        if s.phase != Phase::Attack || !s.rules.nations.breakable {
            return None;
        }
        let me = s.current;
        let mut best: Option<(f64, Action)> = None;
        for a in legal {
            let Action::BreakTreaty { with } = *a else { continue };
            // A host whose people resent a partner's overstaying armies ends the treaty.
            if crate::diplomacy::overstay_break(s, me, with) {
                return Some(*a);
            }
            if crate::util::friendliness(s, me, with, self.att.as_deref()) > 0.15 {
                continue;
            }
            // Only against a weaker front: at least twice the partner's units on it.
            let (mine, theirs) = (crate::diplomacy::front_units(s, me, with), crate::diplomacy::front_units(s, with, me));
            if mine < 2 * theirs.max(1) {
                continue;
            }
            // Only a clearly stronger power breaks, and never with a power fighting the leader
            // (unless it is the leader itself): coalitions hold.
            if crate::diplomacy::strength(s, me) < 1.3 * crate::diplomacy::strength(s, with) {
                continue;
            }
            if let Some(l) = s.leader() {
                if l != me && l != with && s.fighting(with, l) {
                    continue;
                }
            }
            // A treaty about to end is waited out.
            let ends = s.treaties_between(me, with).map(|t| t.until).max().unwrap_or(0);
            if ends <= s.round + 1 {
                continue;
            }
            let mut gains: Vec<f64> = Vec::new();
            for from in s.owned_by(me) {
                for &to in s.map.neighbours(from) {
                    if s.owner[to as usize] != with {
                        continue;
                    }
                    let a = s.attack_units(from);
                    if a > 0 {
                        let (score, p) = self.blitz_score(s, a, to, None);
                        if p >= 0.9 && score > 0.0 {
                            gains.push(score);
                        }
                    }
                    for m in s.marshals.iter().filter(|m| m.owner == me && m.territory == Some(from) && m.moves_left > 0) {
                        let k = s.commit_kinds(m.id, s.march_attackers(m.id));
                        if engine::units::total(&k) == 0 {
                            continue;
                        }
                        let (score, p) = self.blitz_score_kinds(s, &k, to);
                        if p >= 0.9 && score > 0.0 {
                            gains.push(score);
                        }
                    }
                }
            }
            gains.sort_by(|x, y| y.partial_cmp(x).unwrap());
            let gain: f64 = gains.iter().take(2).sum();
            let cost = crate::diplomacy::break_cost(s, me, with);
            if gain > 2.0 * cost && best.is_none_or(|b| gain - cost > b.0) {
                best = Some((gain - cost, *a));
            }
        }
        best.map(|b| b.1)
    }
}

/// Score of the invasion plan's action in `score_actions` (above anything else).
const INVASION_SCORE: f64 = 1e6;

fn finish(s: &GameState, mut cands: Vec<Scored>, ctx: &ActContext, plan: Option<PlanNode>) -> Decision {
    if !ctx.trace {
        return Decision::new(cands[argmax(&cands)].action);
    }
    cands.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    let best = cands[0].action;
    let note = |c: &Scored| c.note.clone().unwrap_or_default();
    let trace = Trace {
        summary: Some(format!("{} — {}", fmt_action(s, &best), note(&cands[0]))),
        candidates: cands
            .iter()
            .take(6)
            .map(|c| Candidate { action: c.action, score: c.score, note: Some(note(c)) })
            .collect(),
        plan,
        stats: None,
    };
    Decision { action: best, trace: Some(trace) }
}

impl Agent for GreedyAgent {
    fn kind(&self) -> &'static str {
        "greedy"
    }
    fn config(&self) -> serde_json::Value {
        serde_json::to_value(&self.cfg).unwrap()
    }
    fn new_game(&mut self, seat: PlayerId, _state: &GameState, _seed: u64) {
        self.me = seat;
        self.commits.clear();
        self.invasion = None;
        self.inv_tabu.clear();
    }

    fn act(&mut self, obs: Observation, legal: &[Action], ctx: &ActContext) -> Decision {
        let s = obs.state;
        self.att = ctx.attitudes.clone();
        self.humans = ctx.humans;
        let decision = self.decide(s, legal, ctx.trace);
        // Decide first, then remember (as for commitments below).
        let chosen = match &decision {
            Choice::Fixed(a) => *a,
            Choice::Scored(c) => c[argmax(c)].action,
        };
        self.update_invasion(s, legal, &chosen);
        let cands = match decision {
            Choice::Fixed(a) => return Decision::new(a),
            Choice::Scored(c) => c,
        };
        // Decide first, then remember: `choose` (no update) plays exactly what `act` plays.
        if self.cfg.naval && s.map.has_seas() {
            let chosen = cands[argmax(&cands)].action;
            self.update_commits(s, &chosen);
        }
        let plan = (ctx.trace && s.phase == Phase::Attack).then(|| {
            let mut sorted: Vec<&Scored> = cands.iter().filter(|c| c.score > 0.0).collect();
            sorted.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
            PlanNode {
                label: format!("Attack options above P(win) {:.2}", self.cfg.attack_threshold),
                detail: None,
                children: sorted
                    .iter()
                    .take(5)
                    .map(|c| PlanNode::leaf(fmt_action(s, &c.action), c.note.clone()))
                    .collect(),
            }
        });
        finish(s, cands, ctx, plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::mapgen::{generate, MapGenConfig};
    use engine::{RngDice, RulesConfig};
    use std::sync::Arc;

    /// `choose` plays exactly what `act` plays (traced or not), and `score_actions` scores
    /// every action with greedy's choice on top.
    #[test]
    fn policy_api_matches_act() {
        let map = Arc::new(generate(&MapGenConfig::default(), 2).unwrap());
        let mut g = GreedyAgent::new(GreedyConfig::default());
        let traced = ActContext { trace: true, ..Default::default() };
        let quiet = ActContext::default();
        let mut scores = Vec::new();
        let mut checked_scores = 0;
        for seed in 0..6 {
            let mut s = GameState::new(map.clone(), Arc::new(RulesConfig::default()), 4, seed);
            let mut dice = RngDice::for_game(seed);
            while !s.is_over() && s.turn < 150 {
                let legal = s.legal_actions();
                let a = g.choose(&s, &legal);
                assert_eq!(g.act(s.observe(s.current), &legal, &quiet).action, a);
                assert_eq!(g.act(s.observe(s.current), &legal, &traced).action, a);
                g.score_actions(&s, &legal, &mut scores);
                assert_eq!(scores.len(), legal.len());
                assert!(scores.iter().zip(&legal).all(|(x, l)| x.0 == *l && x.1.is_finite()));
                if let Some(i) = legal.iter().position(|l| *l == a) {
                    let top = scores.iter().map(|x| x.1).fold(f64::MIN, f64::max);
                    assert_eq!(scores[i].1, top, "greedy's choice {a:?} should score highest in {:?}", s.phase);
                    checked_scores += 1;
                }
                s.apply(a, &mut dice, &mut ()).unwrap();
            }
        }
        assert!(checked_scores > 500);
    }

    /// With marshals (and forage) on, greedy's choice scores highest in `score_actions`
    /// whenever it is in the legal list, and it marches and levels its armies.
    #[test]
    fn greedy_policy_is_consistent_with_marshals() {
        let map = Arc::new(generate(&MapGenConfig::default(), 3).unwrap());
        let g = GreedyAgent::new(GreedyConfig::default());
        let mut scores = Vec::new();
        let (mut marches, mut levels) = (0, 0);
        for seed in 0..4 {
            let rules = RulesConfig {
                forage: engine::rules::ForageRules { enabled: seed % 2 == 0, ..Default::default() },
                marshals: engine::rules::MarshalRules { enabled: true, ..Default::default() },
                ..Default::default()
            };
            let mut s = GameState::new(map.clone(), Arc::new(rules), 4, seed);
            let mut dice = RngDice::for_game(seed);
            while !s.is_over() && s.turn < 150 {
                let legal = s.legal_actions();
                let a = g.choose(&s, &legal);
                g.score_actions(&s, &legal, &mut scores);
                if let Some(i) = legal.iter().position(|l| *l == a) {
                    let top = scores.iter().map(|x| x.1).fold(f64::MIN, f64::max);
                    assert_eq!(scores[i].1, top, "greedy's choice {a:?} should score highest in {:?}", s.phase);
                }
                marches += matches!(a, Action::MarchArmy { .. }) as u32;
                levels += matches!(a, Action::LevelUp { .. }) as u32;
                s.apply(a, &mut dice, &mut ()).unwrap();
            }
        }
        assert!(marches > 0 && levels > 0, "marches {marches}, levels {levels}");
    }

    /// Under forage limits greedy splits its pool (part on one territory, then decides again),
    /// every placement is legal, and it scores its own choice highest; with forage off it
    /// always places the whole pool.
    #[test]
    fn greedy_splits_the_pool_under_forage() {
        let map = Arc::new(generate(&MapGenConfig::default(), 2).unwrap());
        let g = GreedyAgent::new(GreedyConfig::default());
        let mut scores = Vec::new();
        for forage in [false, true] {
            let rules = RulesConfig {
                card_bonus: engine::cards::CardBonus::Escalating,
                forage: engine::rules::ForageRules { enabled: forage, ..Default::default() },
                ..Default::default()
            };
            let (mut split, mut places) = (0, 0);
            for seed in 0..4 {
                let mut s = GameState::new(map.clone(), Arc::new(rules.clone()), 4, seed);
                let mut dice = RngDice::for_game(seed);
                while !s.is_over() && s.turn < 120 {
                    let legal = s.legal_actions();
                    let a = g.choose(&s, &legal);
                    if let Action::Place { territory, count } = a {
                        if matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade) {
                            places += 1;
                            split += (count < s.pool) as u32;
                            g.score_actions(&s, &[a], &mut scores);
                            assert!(scores[0].1 > IGNORED_SCORE, "greedy scores its own placement");
                            let _ = territory;
                        }
                    }
                    s.check(&a).unwrap();
                    s.apply(a, &mut dice, &mut ()).unwrap();
                }
            }
            if forage {
                assert!(split > 0 && split < places, "split {split} of {places}");
            } else {
                assert_eq!(split, 0);
            }
        }
    }
}

/// Change in the number of `me`'s border territories (territories with an enemy neighbour)
/// if `me` took `to`: +1 if `to` would be a border, minus each neighbour of ours whose only
/// enemy neighbour was `to`.
pub(crate) fn border_change(s: &GameState, me: PlayerId, to: TerritoryId) -> i32 {
    let nb = s.map.neighbours(to);
    let mut d = nb.iter().any(|&n| s.owner[n as usize] != me) as i32;
    for &n in nb {
        if s.owner[n as usize] == me && s.map.neighbours(n).iter().all(|&x| x == to || s.owner[x as usize] == me) {
            d -= 1;
        }
    }
    d
}
