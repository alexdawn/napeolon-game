//! Rule variants. Everything that differs between "house rules" lives here, so AIs can be
//! tested across variants as well as across maps.

use crate::cards::CardBonus;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupMode {
    /// Territories are dealt at random with one army each. Players then take turns placing their
    /// remaining starting armies one at a time, and each placement is an agent decision.
    DealAndPlace,
    /// Territories are dealt at random, and the remaining starting armies are also placed at random.
    DealAndRandomPlace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FortifyMode {
    /// Fortify only between adjacent owned territories.
    Adjacent,
    /// Fortify along any path of owned territories.
    Connected,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RulesConfig {
    pub setup: SetupMode,
    /// Starting armies per player. `None` means the classic table (35/30/25/20 for 3/4/5/6
    /// players, 40 for 2), scaled by map size relative to 42 territories.
    pub initial_armies: Option<u32>,
    pub card_bonus: CardBonus,
    pub wild_cards: u32,
    /// Extra armies placed on a traded card's territory if the player owns it.
    pub card_territory_bonus: u32,
    pub fortify: FortifyMode,
    pub min_reinforcement: u32,
    pub territory_divisor: u32,
    /// Must trade when holding at least this many cards at the start of reinforcement.
    pub forced_trade_hand: usize,
    /// After an elimination, if the hand reaches this many cards, trade at once until the hand is
    /// smaller than `forced_trade_hand`.
    pub elimination_trade_hand: usize,
    /// The game is adjudicated after this many full rounds.
    pub max_rounds: u32,
    /// Ship rules; they only matter on maps with seas. Left out of serialised configs (and so
    /// of log headers) when default.
    #[serde(skip_serializing_if = "NavalRules::is_default")]
    pub naval: NavalRules,
}

/// Naval ruleset parameters (`docs/rules-naval.md`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NavalRules {
    /// Reinforcement points per fleet and per transport (an army costs 1).
    pub fleet_cost: u32,
    pub transport_cost: u32,
    /// Armies a transport carries.
    pub transport_capacity: u32,
    /// Sea zones a ship may move per turn.
    pub ship_moves: u8,
    /// A fleet's die hits on this or higher (d6).
    pub fleet_hit: u8,
}

impl Default for NavalRules {
    fn default() -> Self {
        NavalRules { fleet_cost: 3, transport_cost: 2, transport_capacity: 2, ship_moves: 2, fleet_hit: 4 }
    }
}

impl NavalRules {
    pub fn is_default(&self) -> bool {
        *self == NavalRules::default()
    }
}

impl Default for RulesConfig {
    fn default() -> Self {
        RulesConfig {
            setup: SetupMode::DealAndRandomPlace,
            initial_armies: None,
            card_bonus: CardBonus::Escalating,
            wild_cards: 2,
            card_territory_bonus: 2,
            fortify: FortifyMode::Connected,
            min_reinforcement: 3,
            territory_divisor: 3,
            forced_trade_hand: 5,
            elimination_trade_hand: 6,
            max_rounds: 200,
            naval: NavalRules::default(),
        }
    }
}

impl RulesConfig {
    pub fn starting_armies(&self, players: usize, territories: usize) -> u32 {
        if let Some(n) = self.initial_armies {
            return n;
        }
        let base = match players {
            0..=2 => 40.0,
            3 => 35.0,
            4 => 30.0,
            5 => 25.0,
            _ => 20.0,
        };
        let scaled = (base * territories as f64 / 42.0).round() as u32;
        // Always at least one army per dealt territory plus a few to place.
        let per_player_territories = territories.div_ceil(players) as u32;
        scaled.max(per_player_territories + 3)
    }
}
