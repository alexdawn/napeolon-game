//! Risk-like strategy game engine: map, rules, forward model, battle odds.
//!
//! The entry point is [`GameState`]. Call `legal_actions()` to get choices and
//! `apply(action, dice, sink)` to advance the game. Randomness comes in only through the
//! [`battle::Dice`] argument, and consequences go out through an [`action::EventSink`].

pub mod action;
pub mod battle;
pub mod cards;
pub mod game;
pub mod map;
pub mod marshal;
pub mod mapgen;
pub mod naval;
pub mod politics;
pub mod rng;
pub mod rules;
pub mod scenario;
pub mod units;

pub use action::{Action, BattlePhase, CombatPhase, EndReason, Event, EventSink, PhaseFire, PlayerId, UnitLosses};
pub use battle::{BattleOdds, Dice, OracleDice, RngDice};
pub use game::{GameResult, GameState, IllegalAction, Observation, Phase, PlayerStats};
pub use map::{Map, MapDef, SeaId, TerritoryId};
pub use marshal::{ArmyBattle, Fate, Marshal, MarshalId, Skill};
pub use naval::{NavalOdds, Ship, ShipId, ShipKind};
pub use rng::Rng;
pub use rules::{RulesConfig, ScenarioRules};
pub use units::{Kinds, UnitKind};
