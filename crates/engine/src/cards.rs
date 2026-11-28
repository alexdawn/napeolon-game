//! Territory cards and set trading.

use crate::map::{Map, TerritoryId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    Infantry,
    Cavalry,
    Artillery,
    Wild,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Card {
    pub territory: Option<TerritoryId>,
    pub kind: CardKind,
}

/// One card per territory, cycling through the three kinds, plus `wilds` wild cards.
pub fn build_deck(map: &Map, wilds: u32) -> Vec<Card> {
    let kinds = [CardKind::Infantry, CardKind::Cavalry, CardKind::Artillery];
    let mut deck: Vec<Card> = map
        .territory_ids()
        .map(|t| Card { territory: Some(t), kind: kinds[t as usize % 3] })
        .collect();
    deck.extend((0..wilds).map(|_| Card { territory: None, kind: CardKind::Wild }));
    deck
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardBonus {
    /// 4, 6, 8, 10, 12, 15, then +5 each trade (shared across all players).
    Escalating,
    /// Infantry set 4, cavalry 6, artillery 8, one of each 10. A wild counts as whichever kind
    /// gives the best set.
    Fixed,
    /// No cards: none are drawn, so none are traded (the Europe game without Risk cards).
    None,
}

/// Is this a valid set: three of a kind, or one of each kind? Wild cards stand in for any kind.
pub fn is_set(cards: [Card; 3]) -> bool {
    set_value_fixed(cards).is_some()
}

/// Value of a set under `CardBonus::Fixed`, or `None` if the three cards are not a set.
pub fn set_value_fixed(cards: [Card; 3]) -> Option<u32> {
    let wilds = cards.iter().filter(|c| c.kind == CardKind::Wild).count();
    let mut kinds: Vec<CardKind> =
        cards.iter().map(|c| c.kind).filter(|k| *k != CardKind::Wild).collect();
    kinds.sort();
    kinds.dedup();
    let value = |k: CardKind| match k {
        CardKind::Infantry => 4,
        CardKind::Cavalry => 6,
        CardKind::Artillery => 8,
        CardKind::Wild => 0,
    };
    match (wilds, kinds.len()) {
        // All same kind (or same kind plus wilds); with two distinct real kinds + one wild we
        // can also complete one-of-each.
        (0, 1) | (1, 1) | (2, 1) => {
            let same = value(kinds[0]);
            // With 1-2 wilds and a single real kind, one-of-each (10) is also achievable.
            if wilds >= 1 { Some(10.max(same)) } else { Some(same) }
        }
        (0, 3) => Some(10),
        (1, 2) => Some(10),
        (3, 0) => Some(10),
        _ => None,
    }
}

/// Armies for the `n`th trade (0-based) under the escalating scheme.
pub fn escalating_value(n: u32) -> u32 {
    const START: [u32; 6] = [4, 6, 8, 10, 12, 15];
    if (n as usize) < START.len() {
        START[n as usize]
    } else {
        15 + 5 * (n - 5)
    }
}

/// All valid sets in a hand, as sorted index triples.
pub fn valid_sets(hand: &[Card]) -> Vec<[u8; 3]> {
    let n = hand.len();
    let mut out = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            for k in j + 1..n {
                if is_set([hand[i], hand[j], hand[k]]) {
                    out.push([i as u8, j as u8, k as u8]);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn c(kind: CardKind) -> Card {
        Card { territory: None, kind }
    }
    use CardKind::*;

    #[test]
    fn sets() {
        assert_eq!(set_value_fixed([c(Infantry), c(Infantry), c(Infantry)]), Some(4));
        assert_eq!(set_value_fixed([c(Artillery), c(Artillery), c(Artillery)]), Some(8));
        assert_eq!(set_value_fixed([c(Infantry), c(Cavalry), c(Artillery)]), Some(10));
        assert_eq!(set_value_fixed([c(Infantry), c(Cavalry), c(Wild)]), Some(10));
        assert_eq!(set_value_fixed([c(Infantry), c(Infantry), c(Wild)]), Some(10));
        assert_eq!(set_value_fixed([c(Infantry), c(Infantry), c(Cavalry)]), None);
        assert_eq!(set_value_fixed([c(Wild), c(Wild), c(Wild)]), Some(10));
    }

    #[test]
    fn escalating() {
        let v: Vec<u32> = (0..9).map(escalating_value).collect();
        assert_eq!(v, vec![4, 6, 8, 10, 12, 15, 20, 25, 30]);
    }

    #[test]
    fn valid_set_enumeration() {
        let hand = [c(Infantry), c(Infantry), c(Cavalry), c(Infantry), c(Artillery)];
        let sets = valid_sets(&hand);
        // III: {0,1,3}; one-of-each: choose one I (3 ways) x C x A = 3
        assert_eq!(sets.len(), 4);
    }
}
