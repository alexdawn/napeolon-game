//! Marshals and their armies (Napoleonic ruleset, step 2; `docs/rules-napoleonic.md`).
//!
//! Territory totals (`GameState::armies`) still count every unit on a territory. An army is an
//! overlay on those totals: a marshal stands on a territory and leads `units` of the units
//! there. The rest are the territory's **garrison**. Battles and stats work on totals; the
//! marshal rules decide which units may move where.

use crate::action::PlayerId;
use crate::map::TerritoryId;
use crate::units::Kinds;
use serde::{Deserialize, Serialize};

pub type MarshalId = u8;

/// What happened to a marshal whose army was destroyed (battle ruleset).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fate {
    Captured,
    Killed,
}

/// An army battle in progress (battle ruleset): the armies on each side with the units they
/// still have in the battle. The defenders on the target territory itself are its whole
/// total (`armies[to]`); `defenders` lists armies that joined from neighbouring territories.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmyBattle {
    pub from: TerritoryId,
    pub to: TerritoryId,
    pub defender: PlayerId,
    /// (marshal, its territory, units in the battle); the first is the army that attacked.
    pub attackers: Vec<(MarshalId, TerritoryId, u32)>,
    pub defenders: Vec<(MarshalId, TerritoryId, u32)>,
    /// Unit types: each attacker's and each joined defender's units in the battle by type
    /// (parallel to `attackers` and `defenders`; empty when unit types are off).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attacker_units: Vec<Kinds>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defender_units: Vec<Kinds>,
    /// The defending marshal credited with a defensive win.
    pub defending_marshal: Option<MarshalId>,
    pub rounds: u32,
    /// A landing from the sea (battle ruleset): the landing party fights from its ships. It
    /// can't retreat, so the battle is fought to the end once it starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landing: Option<LandingParty>,
    /// The target's walls still standing in this battle (`scenario_rules.fortresses`): extra
    /// defending infantry that take the hits on the target before its own units.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub walls: u32,
    /// A garrison battle (`battles.garrison`): the attacking garrison units of `from` still in
    /// the battle, by type. They fight from where they stand, like joined armies; `attackers`
    /// then holds only the armies that joined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub garrison: Option<Kinds>,
}

/// The units landing from the sea in an army battle (`ArmyBattle::landing`). They have left
/// their ships (whose cargo is now empty) and stand on no territory until the battle ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingParty {
    pub zone: crate::map::SeaId,
    /// The transports they came from (survivors who can't move in go back aboard).
    pub ships: Vec<crate::naval::ShipId>,
    /// Garrison units (not in an army) still in the battle, by type.
    pub units: Kinds,
    /// Armies landing with their marshals, and their units still in the battle (the first,
    /// the largest, leads the landing).
    pub armies: Vec<(MarshalId, Kinds)>,
}

impl LandingParty {
    /// Every unit of the party still in the battle.
    pub fn total(&self) -> Kinds {
        let mut k = self.units;
        for (_, a) in &self.armies {
            crate::units::add(&mut k, a);
        }
        k
    }
}

impl ArmyBattle {
    /// The marshal leading the attack: the landing's lead army, else the first attacker.
    pub fn lead(&self) -> Option<MarshalId> {
        match &self.landing {
            Some(l) => l.armies.first().map(|a| a.0),
            None => self.attackers.first().map(|a| a.0),
        }
    }
}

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
    /// Unit types: cavalry and artillery among `units` (the rest are infantry).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cavalry: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub artillery: u32,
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
    /// At sea with his army aboard transports (`Action::Embark`; `territory` is `None`, the
    /// army is the cargo of the ships whose `marshal` is this one).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub aboard: bool,
    /// Levels won this turn (`marshals.level_after_turn`): they join `pending` when the turn
    /// ends, so a victory can't buy a march in the same turn.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub earned: u8,
    /// Rookie marshals (`marshals.rookies`): 0 for the scenario's own commander, else which
    /// of the nation's rookie names (1-based, in order of appointment) commands now.
    #[serde(default, skip_serializing_if = "is_zero_u8")]
    pub rookie: u8,
    /// Killed while `marshals.rookies` is on: returns as a new rookie commander.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rookie_due: bool,
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

impl Marshal {
    /// The army's units by type `[infantry, cavalry, artillery]`.
    pub fn kinds(&self) -> Kinds {
        [self.units - self.cavalry - self.artillery, self.cavalry, self.artillery]
    }

    pub fn set_kinds(&mut self, k: &Kinds) {
        self.units = k[0] + k[1] + k[2];
        self.cavalry = k[1];
        self.artillery = k[2];
    }
}
