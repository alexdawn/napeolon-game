//! Small board-analysis helpers shared by the heuristic agents.

use engine::cards::{self, CardBonus};
use engine::{Action, GameState, PlayerId, TerritoryId};

/// Total armies of other players adjacent to `t`.
pub fn threat(s: &GameState, t: TerritoryId) -> u32 {
    let me = s.owner[t as usize];
    s.map
        .neighbours(t)
        .iter()
        .filter(|&&n| s.owner[n as usize] != me)
        .map(|&n| s.armies[n as usize])
        .sum()
}

pub fn is_border(s: &GameState, t: TerritoryId) -> bool {
    let me = s.owner[t as usize];
    s.map.neighbours(t).iter().any(|&n| s.owner[n as usize] != me)
}

/// Fraction of region `r` owned by `p`.
pub fn region_share(s: &GameState, p: PlayerId, r: u16) -> f64 {
    let m = s.map.region_members(r);
    m.iter().filter(|&&t| s.owner[t as usize] == p).count() as f64 / m.len() as f64
}

/// The most valuable trade in the current hand, if any. Trades from `legal` are scored by
/// armies gained plus the territory bonus.
pub fn best_trade(s: &GameState, legal: &[Action]) -> Option<Action> {
    let p = s.current;
    let hand = &s.hands[p as usize];
    legal
        .iter()
        .filter_map(|a| match a {
            Action::TradeCards { cards: idx } => {
                let set = [hand[idx[0] as usize], hand[idx[1] as usize], hand[idx[2] as usize]];
                let owned_bonus = set
                    .iter()
                    .filter_map(|c| c.territory)
                    .any(|t| s.owner[t as usize] == p) as u32;
                let fixed = cards::set_value_fixed(set).unwrap_or(0);
                Some((fixed * 10 + owned_bonus, *a))
            }
            _ => None,
        })
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}

pub fn fmt_action(s: &GameState, a: &Action) -> String {
    let n = |t: &TerritoryId| s.map.territory_name(*t).to_string();
    match a {
        Action::Place { territory, count } => format!("place {count} on {}", n(territory)),
        Action::TradeCards { .. } => "trade cards".into(),
        Action::Attack { from, to, dice } => format!("attack {} from {} ({dice} dice)", n(to), n(from)),
        Action::Blitz { from, to } => format!("blitz {} from {}", n(to), n(from)),
        Action::EndAttack => "end attack".into(),
        Action::Occupy { count } => format!("occupy with {count}"),
        Action::Fortify { from, to, count } => format!("fortify {count} {} -> {}", n(from), n(to)),
        Action::EndTurn => "end turn".into(),
        Action::Build { zone, ship_kind } => {
            let k = match ship_kind {
                engine::ShipKind::Fleet => "fleet",
                engine::ShipKind::Transport => "transport",
            };
            format!("build {k} in {}", s.map.sea_name(*zone))
        }
        Action::Load { ship, from, count } => format!("load {count} from {} onto ship {ship}", n(from)),
        Action::MoveShip { ship, to } => format!("move ship {ship} to {}", s.map.sea_name(*to)),
        Action::Unload { ship, to } => format!("unload ship {ship} on {}", n(to)),
        Action::MarchArmy { marshal, to } => format!("march army {marshal} to {}", n(to)),
        Action::LevelUp { marshal, skill } => format!("level marshal {marshal} in {skill:?}"),
        Action::ContinueBattle => "continue the battle".into(),
        Action::JoinBattle { marshal } => format!("army {marshal} joins the battle"),
        Action::RetreatBattle => "retreat from the battle".into(),
        Action::Raise { territory, unit, count } => format!("raise {count} {unit:?} on {}", n(territory)),
        Action::OccupyUnits { units } => format!("occupy with {}", fmt_kinds(units)),
        Action::FortifyUnits { from, to, units } => format!("fortify {} {} -> {}", fmt_kinds(units), n(from), n(to)),
        Action::Reform => "reform".into(),
        Action::Appease { amount } => format!("appease {amount}"),
    }
}

/// A typed composition as `8i 2c 2a` (types with none left out).
pub fn fmt_kinds(k: &engine::Kinds) -> String {
    let parts: Vec<String> =
        k.iter().zip(["i", "c", "a"]).filter(|(n, _)| **n > 0).map(|(n, l)| format!("{n}{l}")).collect();
    if parts.is_empty() { "0".into() } else { parts.join(" ") }
}

/// Armies `p`'s hand is expected to be worth: a third of a set's value per card. The set value
/// is the next escalating value, or under fixed values the best set in hand (7 without one).
pub fn hand_armies(s: &GameState, p: PlayerId) -> f64 {
    let hand = &s.hands[p as usize];
    if hand.is_empty() {
        return 0.0;
    }
    let value = match s.rules.card_bonus {
        CardBonus::Escalating => cards::escalating_value(s.trades),
        CardBonus::Fixed => cards::valid_sets(hand)
            .iter()
            .filter_map(|i| cards::set_value_fixed([hand[i[0] as usize], hand[i[1] as usize], hand[i[2] as usize]]))
            .max()
            .unwrap_or(7),
        CardBonus::None => 0,
    };
    hand.len() as f64 * value as f64 / 3.0
}

/// The heuristic agents' unrest rule (scenarios, `scenario_rules.unrest`): pay exactly what
/// brings unrest below the revolt threshold before the turn ends, when the pool covers it and a revolt
/// could happen (a home territory without a marshal). A revolt costs a territory and its
/// garrison, far more than the point or two a turn this costs; if the pool can't cover it,
/// the revolt comes anyway (it resets unrest to 0), so nothing is paid.
pub fn appease_action(s: &GameState, legal: &[Action]) -> Option<Action> {
    let p = s.current;
    let need = s.appease_needed(p);
    if need == 0 || s.revolt_candidates(p).is_empty() {
        return None;
    }
    let a = Action::Appease { amount: need };
    legal.contains(&a).then_some(a)
}

/// Rounds of income a reform is expected to pay back over, at most (`reform_action`).
pub const REFORM_HORIZON: u32 = 10;

/// The heuristic agents' reform rule (scenarios): reform as soon as it's legal and pays back,
/// i.e. the penalty times the rounds left (at most `REFORM_HORIZON`) times the success
/// chance (`scenario_rules.reform_success`) exceeds the cost.
pub fn reform_action(s: &GameState, legal: &[Action]) -> Option<Action> {
    if !legal.contains(&Action::Reform) {
        return None;
    }
    let r = s.reform_open(s.current)?;
    let left = (s.rules.max_rounds + 1).saturating_sub(s.round).min(REFORM_HORIZON);
    let p = s.rules.scenario_rules.reform_success.clamp(0.0, 1.0);
    ((r.penalty * left) as f64 * p > r.cost as f64).then_some(Action::Reform)
}

/// City-only recruiting (`scenario_rules.city_recruiting`): an agent's placement aimed at a
/// territory where it can't recruit goes to its nearest recruiting city instead
/// (`GameState::nearest_recruit_site`), with the count cut to what the pool buys there. If
/// that is still not legal, the first legal placement (or `legal[0]`). Other actions, and
/// every action without city-only recruiting, pass unchanged.
pub fn legalize_placement(s: &GameState, a: Action, legal: &[Action]) -> Action {
    if !s.city_recruiting() || s.check(&a).is_ok() {
        return a;
    }
    let p = s.current;
    let fixed = match a {
        Action::Place { territory, count } => s.nearest_recruit_site(p, territory).and_then(|t| {
            let cap = s.place_cap(t);
            (cap > 0).then_some(Action::Place { territory: t, count: count.clamp(1, cap) })
        }),
        Action::Raise { territory, unit, .. } => s
            .nearest_recruit_site(p, territory)
            .map(|t| Action::Raise { territory: t, unit, count: 1 })
            .filter(|r| s.check(r).is_ok())
            .or_else(|| s.nearest_recruit_site(p, territory).map(|t| Action::Place { territory: t, count: s.place_cap(t).max(1) })),
        _ => None,
    };
    match fixed {
        Some(f) if s.check(&f).is_ok() => f,
        _ => legal
            .iter()
            .copied()
            .filter(|x| matches!(x, Action::Place { .. }))
            .max_by_key(|x| if let Action::Place { count, .. } = x { *count } else { 0 })
            .or_else(|| legal.iter().copied().find(|x| !matches!(x, Action::Place { .. } | Action::Raise { .. })))
            .unwrap_or(legal[0]),
    }
}
