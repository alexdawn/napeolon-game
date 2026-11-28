//! Godot 4 bindings (gdext) for the engine. GDScript sees plain data only (packed arrays,
//! vectors, strings); every rule and every bit of map analysis stays in Rust.
//!
//! Classes:
//! - `MapData`: a map JSON plus its optional shapes file (`docs/godot-plan.md`, M0/M1).
//! - `ReplayLog`: a game log replayed from its events, per-position state views (M2).
//!
//! Later milestones add `GameSession` (a session interface: prompt in, action out, redacted
//! events back; never the full game state or the seed) and `OddsTable`.

mod describe;
pub mod fixtures;
pub mod game_session;
pub mod geometry;
mod map_data;
pub mod replay;
mod replay_log;
pub mod viewer;

use godot::prelude::*;

struct StrategyExtension;

#[gdextension]
unsafe impl ExtensionLibrary for StrategyExtension {}
