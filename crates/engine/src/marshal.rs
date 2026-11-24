//! Marshals and their armies (Napoleonic ruleset, step 2; `docs/rules-napoleonic.md`).
//!
//! Territory totals (`GameState::armies`) still count every unit on a territory. An army is an
//! overlay on those totals: a marshal stands on a territory and leads `units` of the units
//! there. The rest are the territory's **garrison**. Battles and stats work on totals; the
//! marshal rules decide which units may move where.

use crate::action::PlayerId;
use crate::map::TerritoryId;
use serde::{Deserialize, Serialize};

pub type MarshalId = u8;

/// A marshal's two skills, levelled by battles won.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    /// Territories the army may march per turn.
    Movement,
    /// Size of the forage train (extra armies the marshal's territory feeds).
    Supply,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marshal {
    pub id: MarshalId,
    pub owner: PlayerId,
    /// Where the marshal stands; `None` while lost (see `away`).
    pub territory: Option<TerritoryId>,
    /// Units in the army (part of `armies[territory]`).
    pub units: u32,
    /// Marches left this turn.
    pub moves_left: u8,
    /// Movement skill: marches per turn (1 to `movement_max`).
    pub movement: u8,
    /// Supply skill level: the train is `train_base + train_step * supply`.
    pub supply: u8,
    /// Levels won but not yet spent (`Action::LevelUp`).
    pub pending: u8,
    /// Battles won (as attacker or defender).
    pub wins: u32,
    /// While lost: owner's turns until the marshal returns (`u8::MAX` = never, owner
    /// eliminated).
    pub away: u8,
}
