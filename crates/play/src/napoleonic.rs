//! Prompt fields for the Napoleonic rules (marshals, army battles, unit types, forage) and the
//! scenario's nation actions (reform, appease, subsidies), for the Godot front end
//! (`docs/godot-plan.md`, M6). The web play page ignores them (it is frozen at classic and
//! naval). Every range here is checked against the engine by the tests in `prompt.rs`: each
//! action the prompt offers is legal, and every legal action is offered.

use engine::units::{self, Kinds};
use engine::{Action, GameState, MarshalId, Phase, PlayerId, Skill, TerritoryId, UnitKind};
use serde::Serialize;

/// Raising cavalry and artillery (unit types; reinforce phases).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RaiseInfo {
    pub cavalry_cost: u32,
    pub artillery_cost: u32,
    /// Where units may be raised, with the cost factor (2 for cities away from home under
    /// city-only recruiting). Up to `pool / (cost × factor)` units of a kind at once.
    pub sites: Vec<RaiseSite>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RaiseSite {
    pub territory: TerritoryId,
    pub factor: u32,
}

/// An army that can march this turn (attack phase).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MarchInfo {
    pub marshal: MarshalId,
    pub from: TerritoryId,
    pub units: u32,
    /// Infantry, cavalry, artillery (all infantry without unit types).
    pub kinds: Kinds,
    pub moves_left: u8,
    pub movement: u8,
    pub supply: u8,
    pub wins: u32,
    /// The commander's name (the scenario's, or the rookie who replaced a killed marshal).
    pub name: String,
    /// Levels won this turn, spendable from the next turn (`marshals.level_after_turn`).
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub earned: u8,
    /// Victories still needed for the next level (`marshals.level_wins`).
    pub wins_to_level: u32,
    pub to: Vec<MarchTo>,
    /// Phase 4: ship groups the army may embark on (one ship of each group, for `embark`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub embark: Vec<engine::ShipId>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MarchTo {
    pub to: TerritoryId,
    /// An enemy territory: the march starts a battle.
    pub attack: bool,
    /// Attacks: both sides if every attacker army within reach joins and the defender's
    /// armies join by the standing rule, and the attacker's chance of winning (typed
    /// estimate with unit types).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub odds: Option<MarchOdds>,
    /// Friendly moves: attrition the destination would suffer at the end of the turn with the
    /// army there (forage rules; 0 when it can feed them).
    #[serde(skip_serializing_if = "is_zero")]
    pub attrition: u32,
    /// Standing access: `to` is an access partner's land and the army would stay there as a
    /// guest (no battle; `diplomacy.stays` has what staying costs).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stay: bool,
}

fn is_zero(x: &u32) -> bool {
    *x == 0
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct MarchOdds {
    pub attackers: Kinds,
    /// With the target's walls (as infantry).
    pub defenders: Kinds,
    pub p_win: f64,
    /// Fortresses: the target's walls for its holder, part of `defenders` (0: none).
    #[serde(skip_serializing_if = "is_zero")]
    pub walls: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct LevelUpInfo {
    pub marshal: MarshalId,
    pub skills: Vec<Skill>,
}

/// The army battle being fought (`battle` and `join` phases).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BattleInfo {
    pub from: TerritoryId,
    pub to: TerritoryId,
    pub defender: PlayerId,
    pub rounds: u32,
    /// (marshal, territory, units) per side; the first attacker led the attack.
    pub attackers: Vec<BattleArmy>,
    pub defenders: Vec<BattleArmy>,
    pub attacker_kinds: Kinds,
    /// With the target's garrison and armies.
    pub defender_kinds: Kinds,
    /// The attacker's chance of winning if the battle is fought to the end.
    pub p_win: f64,
    /// `join` phase: armies that may still join (units they would bring).
    pub join: Vec<BattleArmy>,
    /// `battle` phase: press on or retreat; `join` phase: join or start the fight.
    pub can_retreat: bool,
    /// A landing from the sea (phase 4): fought to the end, no retreat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub landing: Option<BattleLanding>,
    /// Fortresses: walls still standing in this battle, part of `defender_kinds` (0: none).
    #[serde(skip_serializing_if = "is_zero")]
    pub walls: u32,
    /// A garrison battle (`battles.garrison`): the attacking garrison units of `from` still in
    /// the battle, by type (part of `attacker_kinds`; `attackers` lists only joined armies).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub garrison: Option<Kinds>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BattleLanding {
    pub zone: engine::SeaId,
    /// Marshals landing with their armies (the first leads).
    pub marshals: Vec<MarshalId>,
    /// Units of the landing party still in the battle.
    pub units: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct BattleArmy {
    pub marshal: MarshalId,
    pub territory: TerritoryId,
    pub units: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ReformInfo {
    pub cost: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct AppeaseInfo {
    /// Most points that may go to appeasing unrest now.
    pub max: u32,
    /// Enough to keep the level below the revolt threshold this turn.
    pub needed: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SubsidyInfo {
    pub to: PlayerId,
    pub max: u32,
}

/// The Napoleonic and scenario part of a prompt.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Napoleonic {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raise: Option<RaiseInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub marches: Vec<MarchInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub level_ups: Vec<LevelUpInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battle: Option<BattleInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reform: Option<ReformInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub appease: Option<AppeaseInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub subsidies: Vec<SubsidyInfo>,
    /// Forage rules: armies each territory can feed this round (for the map overlay).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forage: Vec<u32>,
}

/// The largest `n` in `1..=hi` for which `ok(n)` holds, assuming it holds for every smaller n
/// once it holds for 1 (0 if not even 1).
fn max_ok(hi: u32, ok: impl Fn(u32) -> bool) -> u32 {
    if hi == 0 || !ok(1) {
        return 0;
    }
    let (mut lo, mut hi) = (1, hi);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if ok(mid) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

pub fn build(s: &GameState, p: PlayerId) -> Napoleonic {
    let mut out = Napoleonic::default();
    let placing = matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade);
    let ok = |a: Action| s.check(&a).is_ok();
    if s.rules.forage.enabled {
        out.forage = (0..s.map.num_territories() as TerritoryId).map(|t| s.forage_limit(t).min(999)).collect();
    }
    if placing && s.units_on() {
        let sites: Vec<RaiseSite> = s
            .owned_by(p)
            .filter_map(|t| s.recruit_factor(p, t).map(|f| RaiseSite { territory: t, factor: f }))
            .filter(|x| ok(Action::Raise { territory: x.territory, unit: UnitKind::Cavalry, count: 1 })
                || ok(Action::Raise { territory: x.territory, unit: UnitKind::Artillery, count: 1 }))
            .collect();
        if !sites.is_empty() {
            out.raise = Some(RaiseInfo {
                cavalry_cost: s.unit_cost(UnitKind::Cavalry),
                artillery_cost: s.unit_cost(UnitKind::Artillery),
                sites,
            });
        }
    }
    if s.marshals_on() {
        if matches!(s.phase, Phase::Reinforce | Phase::PlaceAfterTrade | Phase::Attack | Phase::Fortify) {
            for m in s.marshals.iter().filter(|m| m.owner == p) {
                let skills: Vec<Skill> = [Skill::Movement, Skill::Supply]
                    .into_iter()
                    .filter(|&skill| ok(Action::LevelUp { marshal: m.id, skill }))
                    .collect();
                if !skills.is_empty() {
                    out.level_ups.push(LevelUpInfo { marshal: m.id, skills });
                }
            }
        }
        if s.phase == Phase::Attack {
            for m in s.marshals.iter().filter(|m| m.owner == p && m.moves_left > 0) {
                let Some(from) = m.territory else { continue };
                let mut to = Vec::new();
                for &t in s.map.neighbours(from) {
                    if !ok(Action::MarchArmy { marshal: m.id, to: t }) {
                        continue;
                    }
                    let stay = s.can_stay(p, t);
                    if s.owner[t as usize] == p || stay {
                        let n = s.armies[t as usize] + m.units;
                        // The army brings its own forage train.
                        let att = s.attrition_for(t, n.saturating_sub(s.train(m)));
                        to.push(MarchTo { to: t, attack: false, odds: None, attrition: att, stay });
                    } else {
                        let (a, d) = s.preview_battle_kinds(m.id, t);
                        let p_win = if s.units_on() {
                            units::p_win_with(&a, &d, true, &s.march_combat(t))
                        } else {
                            crate::prompt::battle_odds().p_win(units::total(&a), units::total(&d).max(1))
                        };
                        to.push(MarchTo { to: t, attack: true, odds: Some(MarchOdds { attackers: a, defenders: d, p_win: r4(p_win), walls: s.walls(t) }), attrition: 0, stay: false });
                    }
                }
                let mut embark: Vec<engine::ShipId> = Vec::new();
                let mut groups_seen: Vec<(engine::SeaId, engine::ShipId)> = Vec::new();
                if s.naval_battles() {
                    for sh in s.ships.iter().filter(|sh| sh.owner == p) {
                        if groups_seen.contains(&(sh.zone, sh.group)) {
                            continue;
                        }
                        if ok(Action::Embark { marshal: m.id, ship: sh.id }) {
                            groups_seen.push((sh.zone, sh.group));
                            embark.push(sh.id);
                        }
                    }
                }
                if !to.is_empty() || !embark.is_empty() {
                    out.marches.push(MarchInfo {
                        marshal: m.id,
                        from,
                        units: m.units,
                        kinds: m.kinds(),
                        moves_left: m.moves_left,
                        movement: m.movement,
                        supply: m.supply,
                        wins: m.wins,
                        name: s.marshal_name(m.id),
                        earned: m.earned,
                        wins_to_level: s.rules.marshals.level_wins.max(1) - m.wins % s.rules.marshals.level_wins.max(1),
                        to,
                        embark,
                    });
                }
            }
        }
    }
    if let (Phase::Battle | Phase::Join, Some(b)) = (s.phase, &s.battle) {
        let (ak, dk) = s.battle_kinds();
        let army = |x: &(MarshalId, TerritoryId, u32)| BattleArmy { marshal: x.0, territory: x.1, units: x.2 };
        let (ak, dk) = if s.units_on() {
            (ak, dk)
        } else {
            let (a, d) = s.battle_strength();
            ([a, 0, 0], [d, 0, 0])
        };
        out.battle = Some(BattleInfo {
            from: b.from,
            to: b.to,
            defender: b.defender,
            rounds: b.rounds,
            attackers: b.attackers.iter().map(army).collect(),
            defenders: b.defenders.iter().map(army).collect(),
            attacker_kinds: ak,
            defender_kinds: dk,
            p_win: r4(s.battle_p_win()),
            join: if s.phase == Phase::Join {
                s.join_candidates()
                    .into_iter()
                    .filter_map(|m| {
                        let mm = &s.marshals[m as usize];
                        Some(BattleArmy { marshal: m, territory: mm.territory?, units: s.spare_units(m) })
                    })
                    .collect()
            } else {
                Vec::new()
            },
            can_retreat: s.phase == Phase::Battle && b.landing.is_none(),
            landing: b.landing.as_ref().map(|l| BattleLanding {
                zone: l.zone,
                marshals: l.armies.iter().map(|a| a.0).collect(),
                units: units::total(&l.total()),
            }),
            walls: b.walls,
            garrison: b.garrison,
        });
    }
    if placing && s.scenario.is_some() {
        if ok(Action::Reform) {
            out.reform = s.reform_open(p).map(|r| ReformInfo { cost: r.cost });
        }
        let most = max_ok(s.appease_max(p), |n| ok(Action::Appease { amount: n }));
        if most > 0 {
            out.appease = Some(AppeaseInfo { max: most, needed: s.appease_needed(p).min(most) });
        }
        for to in 0..s.num_players {
            let max = max_ok(s.pool, |n| ok(Action::Subsidy { to, amount: n }));
            if max > 0 {
                out.subsidies.push(SubsidyInfo { to, max });
            }
        }
    }
    out
}

fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

impl Napoleonic {
    /// Every action these fields offer (counts over their whole ranges).
    pub fn all_actions(&self, pool: u32) -> Vec<Action> {
        let mut v = Vec::new();
        if let Some(r) = &self.raise {
            for site in &r.sites {
                for (unit, cost) in [(UnitKind::Cavalry, r.cavalry_cost), (UnitKind::Artillery, r.artillery_cost)] {
                    let max = pool / (cost.max(1) * site.factor.max(1));
                    v.extend((1..=max).map(|count| Action::Raise { territory: site.territory, unit, count }));
                }
            }
        }
        for m in &self.marches {
            v.extend(m.to.iter().map(|t| Action::MarchArmy { marshal: m.marshal, to: t.to }));
        }
        for l in &self.level_ups {
            v.extend(l.skills.iter().map(|&skill| Action::LevelUp { marshal: l.marshal, skill }));
        }
        if let Some(b) = &self.battle {
            v.push(Action::ContinueBattle);
            if b.can_retreat {
                v.push(Action::RetreatBattle);
            }
            v.extend(b.join.iter().map(|j| Action::JoinBattle { marshal: j.marshal }));
        }
        if self.reform.is_some() {
            v.push(Action::Reform);
        }
        if let Some(a) = &self.appease {
            v.extend((1..=a.max).map(|amount| Action::Appease { amount }));
        }
        for sub in &self.subsidies {
            v.extend((1..=sub.max).map(|amount| Action::Subsidy { to: sub.to, amount }));
        }
        v
    }
}

/// Typed mixes of `n` units out of `avail` for occupy and fortify (every split the counts
/// allow, infantry first). Used by `all_actions` to cover the engine's candidate mixes.
pub fn mixes(avail: &Kinds, n: u32) -> Vec<Kinds> {
    let mut out = Vec::new();
    for c in 0..=avail[1].min(n) {
        for a in 0..=avail[2].min(n - c) {
            let i = n - c - a;
            if i <= avail[0] {
                out.push([i, c, a]);
            }
        }
    }
    out
}

#[allow(dead_code)]
fn total(k: &Kinds) -> u32 {
    units::total(k)
}

fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}
