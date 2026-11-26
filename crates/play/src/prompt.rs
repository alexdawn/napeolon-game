//! What the UI needs to let a human choose any legal action: the engine's `legal_actions` only
//! lists representative counts (1/all, min/mid/max), so the prompt gives ranges instead.

use engine::cards::{self, Card, CardBonus};
use engine::rules::FortifyMode;
use engine::{Action, GameState, Phase, PlayerId, TerritoryId};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Prompt {
    pub seat: PlayerId,
    pub phase: &'static str,
    pub turn: u32,
    pub round: u32,
    /// Armies left to place (reinforcement pool, or the setup pool in `setup_place`).
    pub pool: u32,
    /// The prompted seat's own hand, in hand order (trade indices refer to it).
    pub hand: Vec<HandCard>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trade: Option<TradeInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PlaceInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attack: Vec<AttackFrom>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occupy: Option<OccupyInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fortify: Vec<FortifyFrom>,
    /// `"end_attack"`, `"end_turn"` or null: the action that ends the current phase.
    pub can_end: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HandCard {
    pub territory: Option<TerritoryId>,
    pub kind: cards::CardKind,
    /// The prompted seat owns the card's territory (trading it gives the territory bonus).
    pub owned: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TradeInfo {
    pub sets: Vec<TradeSet>,
    /// A trade is required before anything else.
    pub forced: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TradeSet {
    /// Hand indices, sorted.
    pub cards: [u8; 3],
    /// Armies the set gives (added to the pool).
    pub armies: u32,
    /// Territory that would get the card territory bonus, if any.
    pub bonus_territory: Option<TerritoryId>,
    pub bonus: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct PlaceInfo {
    pub territories: Vec<TerritoryId>,
    /// Any count from 1 to `max` may be placed at once.
    pub max: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AttackFrom {
    pub from: TerritoryId,
    pub to: Vec<TerritoryId>,
    /// Dice for a single roll: 1 to `max_dice`.
    pub max_dice: u8,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct OccupyInfo {
    pub from: TerritoryId,
    pub to: TerritoryId,
    pub min: u32,
    pub max: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct FortifyFrom {
    pub from: TerritoryId,
    pub to: Vec<TerritoryId>,
    /// Any count from 1 to `max`.
    pub max: u32,
}

/// Armies a set of hand cards would give, and the territory that would get the card bonus.
/// Mirrors `GameState::trade`: cards are removed in descending index order and the bonus goes to
/// the first owned territory among them.
fn set_value(s: &GameState, p: PlayerId, hand: &[Card], set: [u8; 3]) -> (u32, Option<TerritoryId>) {
    let mut sorted = set;
    sorted.sort_unstable();
    let traded: Vec<Card> = sorted.iter().rev().map(|&i| hand[i as usize]).collect();
    let armies = match s.rules.card_bonus {
        CardBonus::Escalating => cards::escalating_value(s.trades),
        CardBonus::Fixed => cards::set_value_fixed([traded[0], traded[1], traded[2]]).unwrap_or(0),
    };
    let bonus = if s.rules.card_territory_bonus > 0 {
        traded.iter().filter_map(|c| c.territory).find(|&t| s.owner[t as usize] == p)
    } else {
        None
    };
    (armies, bonus)
}

impl Prompt {
    /// The prompt for the current player of `s` (who must be `seat`).
    pub fn new(s: &GameState, seat: PlayerId) -> Prompt {
        let p = seat;
        let hand = &s.hands[p as usize];
        let mut out = Prompt {
            seat,
            phase: s.phase.name(),
            turn: s.turn,
            round: s.round,
            pool: if s.phase == Phase::SetupPlace { s.setup_pool[p as usize] } else { s.pool },
            hand: hand
                .iter()
                .map(|c| HandCard {
                    territory: c.territory,
                    kind: c.kind,
                    owned: c.territory.is_some_and(|t| s.owner[t as usize] == p),
                })
                .collect(),
            trade: None,
            place: None,
            attack: Vec::new(),
            occupy: None,
            fortify: Vec::new(),
            can_end: None,
        };
        let owned: Vec<TerritoryId> = s.owned_by(p).collect();
        match s.phase {
            // Battle: the marshal rulesets aren't offered in human play yet (parse_rules rejects them).
            Phase::GameOver | Phase::Battle | Phase::Join => {}
            Phase::SetupPlace => {
                out.place = Some(PlaceInfo { territories: owned, max: s.setup_pool[p as usize] });
            }
            Phase::Reinforce | Phase::ForcedTrade | Phase::PlaceAfterTrade => {
                let forced = match s.phase {
                    Phase::Reinforce => hand.len() >= s.rules.forced_trade_hand,
                    Phase::ForcedTrade => true,
                    _ => false,
                };
                if s.phase != Phase::PlaceAfterTrade {
                    let sets: Vec<TradeSet> = cards::valid_sets(hand)
                        .into_iter()
                        .map(|set| {
                            let (armies, bonus_territory) = set_value(s, p, hand, set);
                            let bonus = if bonus_territory.is_some() { s.rules.card_territory_bonus } else { 0 };
                            TradeSet { cards: set, armies, bonus_territory, bonus }
                        })
                        .collect();
                    out.trade = Some(TradeInfo { sets, forced });
                }
                if !forced && s.pool > 0 {
                    out.place = Some(PlaceInfo { territories: owned, max: s.pool });
                }
            }
            Phase::Attack => {
                for &from in &owned {
                    let a = s.armies[from as usize];
                    if a < 2 {
                        continue;
                    }
                    let to: Vec<TerritoryId> =
                        s.map.neighbours(from).iter().copied().filter(|&t| s.owner[t as usize] != p).collect();
                    if !to.is_empty() {
                        out.attack.push(AttackFrom { from, to, max_dice: (a - 1).min(3) as u8 });
                    }
                }
                out.can_end = Some("end_attack");
            }
            Phase::Occupy { from, to, min } => {
                out.occupy = Some(OccupyInfo { from, to, min, max: s.armies[from as usize] - 1 });
            }
            Phase::Fortify => {
                let comp = match s.rules.fortify {
                    FortifyMode::Connected => Some(s.owned_components(p)),
                    FortifyMode::Adjacent => None,
                };
                for &from in &owned {
                    let a = s.armies[from as usize];
                    if a < 2 {
                        continue;
                    }
                    let to: Vec<TerritoryId> = match &comp {
                        None => s.map.neighbours(from).iter().copied().filter(|&t| s.owner[t as usize] == p).collect(),
                        Some(c) => owned.iter().copied().filter(|&t| t != from && c[t as usize] == c[from as usize]).collect(),
                    };
                    if !to.is_empty() {
                        out.fortify.push(FortifyFrom { from, to, max: a - 1 });
                    }
                }
                out.can_end = Some("end_turn");
            }
        }
        out
    }

    /// Every action this prompt allows, with every count (for tests and scripted players).
    pub fn all_actions(&self) -> Vec<Action> {
        let mut v = Vec::new();
        if let Some(t) = &self.trade {
            v.extend(t.sets.iter().map(|s| Action::TradeCards { cards: s.cards }));
        }
        if let Some(pl) = &self.place {
            for &t in &pl.territories {
                v.extend((1..=pl.max).map(|count| Action::Place { territory: t, count }));
            }
        }
        for a in &self.attack {
            for &to in &a.to {
                v.extend((1..=a.max_dice).map(|dice| Action::Attack { from: a.from, to, dice }));
                v.push(Action::Blitz { from: a.from, to });
            }
        }
        if let Some(o) = &self.occupy {
            v.extend((o.min..=o.max).map(|count| Action::Occupy { count }));
        }
        for f in &self.fortify {
            for &to in &f.to {
                v.extend((1..=f.max).map(|count| Action::Fortify { from: f.from, to, count }));
            }
        }
        match self.can_end {
            Some("end_attack") => v.push(Action::EndAttack),
            Some("end_turn") => v.push(Action::EndTurn),
            _ => {}
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::rules::SetupMode;
    use engine::{Map, RngDice, RulesConfig};
    use std::collections::HashSet;
    use std::sync::Arc;

    fn map() -> Arc<Map> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../maps/gen-1-42.json");
        Arc::new(Map::load(std::path::Path::new(path)).unwrap())
    }

    /// Over many random games: every action the prompt offers passes `check`, and every
    /// canonical legal action is among them (so the prompt never hides a legal choice).
    #[test]
    fn prompt_matches_rules() {
        let map = map();
        for (g, rules) in [
            RulesConfig::default(),
            RulesConfig { setup: SetupMode::DealAndPlace, card_bonus: CardBonus::Fixed, fortify: FortifyMode::Adjacent, ..Default::default() },
        ]
        .into_iter()
        .enumerate()
        {
            let rules = Arc::new(rules);
            for seed in 0..6u64 {
                let mut s = GameState::new(map.clone(), rules.clone(), 3 + (seed % 3) as u8, seed * 7 + g as u64);
                let mut dice = RngDice::for_game(seed);
                let mut rng = engine::Rng::new(seed);
                let mut steps = 0;
                while !s.is_over() && steps < 3000 {
                    let p = Prompt::new(&s, s.current);
                    let all = p.all_actions();
                    assert!(!all.is_empty(), "no actions in {:?}", s.phase);
                    let set: HashSet<Action> = all.iter().copied().collect();
                    for a in &all {
                        s.check(a).unwrap_or_else(|e| panic!("prompt offered illegal {a:?}: {e}"));
                    }
                    for a in s.legal_actions() {
                        assert!(set.contains(&a), "legal {a:?} missing from prompt in {:?}", s.phase);
                    }
                    // Prefer attacks so games progress and cards get drawn.
                    let pick = if p.phase == "attack" && rng.below(10) < 8 && all.len() > 1 {
                        all[rng.below(all.len() as u32 - 1) as usize]
                    } else {
                        all[rng.below(all.len() as u32) as usize]
                    };
                    s.apply(pick, &mut dice, &mut ()).unwrap();
                    steps += 1;
                }
            }
        }
    }
}
