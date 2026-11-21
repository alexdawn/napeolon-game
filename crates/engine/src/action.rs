//! Actions (agent decisions) and events (their consequences, written to logs).

use crate::cards::Card;
use crate::map::TerritoryId;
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
