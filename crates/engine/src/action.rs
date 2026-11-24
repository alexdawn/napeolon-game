//! Actions (agent decisions) and events (their consequences, written to logs).

use crate::cards::Card;
use crate::map::{SeaId, TerritoryId};
use crate::naval::{ShipId, ShipKind};
use serde::{Deserialize, Serialize};

pub type PlayerId = u8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    Place { territory: TerritoryId, count: u32 },
    TradeCards { cards: [u8; 3] },
    Attack { from: TerritoryId, to: TerritoryId, dice: u8 },
    Blitz { from: TerritoryId, to: TerritoryId },
    EndAttack,
    Occupy { count: u32 },
    Fortify { from: TerritoryId, to: TerritoryId, count: u32 },
    EndTurn,
    // Naval ruleset (maps with seas only).
    /// Buy a ship from the reinforcement pool, in a sea next to an owned coast.
    Build { zone: SeaId, ship_kind: ShipKind },
    /// Move armies from a coastal territory onto a transport that hasn't moved this turn.
    Load { ship: ShipId, from: TerritoryId, count: u32 },
    /// Move a ship one sea zone. A fleet entering enemy ships fights at once.
    MoveShip { ship: ShipId, to: SeaId },
    /// Land all of a transport's armies on a coast: a move if friendly, an assault if not.
    Unload { ship: ShipId, to: TerritoryId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceSource {
    Pool,
    CardBonus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Placed { player: PlayerId, territory: TerritoryId, count: u32, source: PlaceSource },
    Battle { from: TerritoryId, to: TerritoryId, attacker_losses: u32, defender_losses: u32, rolls: u32 },
    Conquered { player: PlayerId, from: TerritoryId, to: TerritoryId, previous_owner: PlayerId },
    Moved { player: PlayerId, from: TerritoryId, to: TerritoryId, count: u32 },
    CardsTraded { player: PlayerId, cards: Vec<Card>, armies: u32 },
    CardDrawn { player: PlayerId, card: Card },
    Eliminated { player: PlayerId, by: PlayerId, cards_taken: u32 },
    TurnStarted { player: PlayerId, turn: u32, round: u32, reinforcements: u32 },
    GameOver { reason: EndReason },
    // Naval ruleset.
    ShipBuilt { player: PlayerId, ship: ShipId, ship_kind: ShipKind, zone: SeaId },
    Loaded { player: PlayerId, ship: ShipId, from: TerritoryId, count: u32 },
    ShipMoved { player: PlayerId, ship: ShipId, from: SeaId, to: SeaId },
    /// Summary of a battle fought to the end; each lost ship also gets a `ShipSunk`.
    NavalBattle { zone: SeaId, attacker: PlayerId, defender: PlayerId, attacker_losses: u32, defender_losses: u32, rounds: u32 },
    ShipSunk { ship: ShipId, owner: PlayerId, zone: SeaId, cargo: u32 },
    /// Forage ruleset: armies lost at the end of the owner's turn for exceeding the limit.
    Attrition { player: PlayerId, territory: TerritoryId, count: u32 },
    /// Armies unloaded into a friendly territory.
    Unloaded { player: PlayerId, ship: ShipId, to: TerritoryId, count: u32 },
    /// Amphibious assault with `count` armies. If `conquered`, `to` changes owner and holds the
    /// `count - attacker_losses` survivors.
    Landed {
        player: PlayerId,
        ship: ShipId,
        to: TerritoryId,
        count: u32,
        attacker_losses: u32,
        defender_losses: u32,
        rolls: u32,
        conquered: bool,
        previous_owner: PlayerId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Conquest,
    TurnLimit,
}

/// Receives events from `GameState::apply`. Use `()` to discard them, which compiles to
/// nothing in search inner loops, or a `Vec<Event>` to collect them.
pub trait EventSink {
    fn emit(&mut self, e: impl FnOnce() -> Event);
}

impl EventSink for () {
    #[inline(always)]
    fn emit(&mut self, _e: impl FnOnce() -> Event) {}
}

impl EventSink for Vec<Event> {
    #[inline]
    fn emit(&mut self, e: impl FnOnce() -> Event) {
        self.push(e());
    }
}
