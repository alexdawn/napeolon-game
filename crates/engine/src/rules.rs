//! Rule variants. Everything that differs between "house rules" lives here, so AIs can be
//! tested across variants as well as across maps.

use crate::cards::CardBonus;
use crate::politics::NationRules;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupMode {
    /// Territories are dealt at random with one army each. Players then take turns placing their
    /// remaining starting armies one at a time, and each placement is an agent decision.
    DealAndPlace,
    /// Territories are dealt at random, and the remaining starting armies are also placed at random.
    DealAndRandomPlace,
    /// Whole regions are dealt in random order, each to the player with the fewest territories
    /// so far (ties to the lower seat), and the remaining starting armies are placed at random.
    /// On an archipelago whose island count is a multiple of the players, everyone starts on
    /// islands of their own, so every conquest needs ships.
    DealRegions,
    /// The map's scenario (`RulesConfig::scenario`, `crate::scenario`): fixed territories,
    /// armies, marshals and ships per seat, nation names, minor powers, trade zones and
    /// reforms. The number of players must match the scenario's seats.
    Scenario,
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
    /// The scenario key for `SetupMode::Scenario` (`None`: the map's first scenario). Left
    /// out of serialised configs when unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scenario: Option<String>,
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
    /// Upkeep: when non-zero, each turn's reinforcements lose one army per `upkeep` armies the
    /// player has (on its territories and aboard its transports), down to a minimum of 1. A soft
    /// cap on stacks, so late games don't freeze into ever-growing garrisons. 0 (the default)
    /// is off, and is left out of serialised configs.
    #[serde(skip_serializing_if = "is_zero")]
    pub upkeep: u32,
    /// Ship rules; they only matter on maps with seas. Left out of serialised configs (and so
    /// of log headers) when default.
    #[serde(skip_serializing_if = "NavalRules::is_default")]
    pub naval: NavalRules,
    /// Forage limits and attrition (Napoleonic ruleset, step 1). Off by default, and left out
    /// of serialised configs (and so of log headers) when default.
    #[serde(skip_serializing_if = "ForageRules::is_default")]
    pub forage: ForageRules,
    /// Marshals and armies (Napoleonic ruleset, step 2). Off by default, and left out of
    /// serialised configs when default.
    #[serde(skip_serializing_if = "MarshalRules::is_default")]
    pub marshals: MarshalRules,
    /// Army battles fought in rounds, with joining armies and retreats (Napoleonic ruleset,
    /// step 3; needs marshals). Off by default, and left out of serialised configs when
    /// default.
    #[serde(skip_serializing_if = "BattleRules::is_default")]
    pub battles: BattleRules,
    /// Unit types: infantry, cavalry and artillery with typed combat (Napoleonic ruleset,
    /// step 4; needs marshals and battles). Off by default, and left out of serialised configs
    /// when default.
    #[serde(skip_serializing_if = "UnitRules::is_default")]
    pub units: UnitRules,
    /// Scenario rules (`docs/europe.md`): victory cities, risky or costlier
    /// reforms. They only matter with `SetupMode::Scenario`. Left out of serialised configs
    /// when default.
    #[serde(skip_serializing_if = "ScenarioRules::is_default")]
    pub scenario_rules: ScenarioRules,
    /// Nation mechanics of phase 5b (`crate::politics`): uprisings, Spain's decay, reform after
    /// defeat, historical relationships, subsidies. All off by default, and left out of
    /// serialised configs when default.
    #[serde(skip_serializing_if = "NationRules::is_default")]
    pub nations: NationRules,
    /// Region bonuses count towards income (the classic rule). `false` drops them (the Europe
    /// game's province economy). Left out of serialised configs when on.
    #[serde(skip_serializing_if = "is_true")]
    pub region_bonuses: bool,
    /// Treasury: a player may end its placement and keep the rest of its pool (`Action::Bank`)
    /// for later turns, and a pool that can't be spent is kept rather than lost. Off by
    /// default, and left out of serialised configs when off.
    #[serde(skip_serializing_if = "TreasuryRules::is_default")]
    pub treasury: TreasuryRules,
}

/// Treasury options (`RulesConfig::treasury`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TreasuryRules {
    pub enabled: bool,
    /// Most points a treasury holds after banking (0: no cap); the rest is lost.
    #[serde(skip_serializing_if = "is_zero")]
    pub cap: u32,
}

impl TreasuryRules {
    pub fn is_default(&self) -> bool {
        *self == TreasuryRules::default()
    }
}

fn is_true(b: &bool) -> bool {
    *b
}

/// Scenario options (`docs/europe.md`, sections 1 and 3). Every default leaves the game as
/// before (phase 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScenarioRules {
    /// Victory cities by named game length (`GameLength`): short and middle games end in
    /// sudden death at their VP; total domination has no sudden death (conquest or the round
    /// limit). With any length the round limit places by VP first. `None`: no victory cities
    /// (unless `victory_vp` is set).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<GameLength>,
    /// Victory cities with an explicit sudden-death threshold: a major power holding at least
    /// this many VP at the end of a round wins (`EndReason::Victory`). 0 is off; when set it
    /// overrides `length`'s threshold (experiments and older logs).
    pub victory_vp: u32,
    /// Each trade zone a player gains income from counts as this many VP (0: none).
    pub trade_vp: u32,
    /// A `reform` succeeds with this chance; on a failure the points are spent and the
    /// penalty stays (the reform can be tried again).
    pub reform_success: f64,
    /// Reform costs are multiplied by this (rounded).
    pub reform_cost_factor: f64,
    /// Domestic unrest (`ScenarioDef` nations' `unrest`, Britain in 1805): unrest rises each
    /// turn, the nation pays to lower it (`Action::Appease`), and at the threshold a home
    /// territory revolts to a rebel minor seat.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unrest: bool,
    /// Province income (`docs/europe.md`, "Economy"): instead of territories ÷ 3, a player
    /// earns the base value of every province it holds (`ScenarioDef::province_values`), plus
    /// a home bonus of its own home provinces still held ÷ `home_income_per` (rounded up), plus
    /// trade, minus a reform penalty. Minor powers earn the same way. Usually paired with
    /// `region_bonuses: false`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub province_income: bool,
    /// City-only recruiting: units (and ships) are placed only in cities the player holds
    /// (victory cities and the scenario's `cities`); outside the player's home (its starting
    /// territories) they cost double.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub city_recruiting: bool,
    /// With `city_recruiting`: every home province is a recruiting site too (at the home
    /// price), so only conquests are limited to their cities (at double cost).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub home_recruiting: bool,
    /// With `city_recruiting`: the cost multiplier for units placed outside home (2).
    #[serde(skip_serializing_if = "is_two")]
    pub away_cost: u32,
    /// Minor powers turtle (`minor` agent): they stack on their capital and threatened home
    /// provinces and fortify within home instead of standing still.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub minor_turtle: bool,
    /// A minor power's capital is a fortress while the minor holds it: its garrison cap and
    /// its forage limit are this much higher (0: off). Lets a minor turtle there.
    #[serde(skip_serializing_if = "is_zero_u32")]
    pub minor_fortress: u32,
    /// Fortresses and mountain strongholds (`ScenarioDef::fortresses`, balance round): their
    /// walls fight as extra defending infantry in every battle for the territory. Needs unit
    /// types (typed combat); without them it has no effect.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fortresses: bool,
    /// Scaled province income (balance round): with `province_income`, provinces pay in points
    /// (`ScenarioDef::province_points`, unlisted `province_points_default`, plus `home_points`
    /// per home province held) and this many points make one unit of income; the remainder is
    /// carried to the next turn (`GameState::income_carry`). 0 or 1: off (whole-unit values).
    #[serde(skip_serializing_if = "is_zero_u32")]
    pub income_scale: u32,
}

/// Named game lengths (`ScenarioRules::length`): victory cities with sudden death at a VP
/// threshold, or none (total domination).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameLength {
    Short,
    Middle,
    /// No sudden death: only elimination or the round limit (by VP, then territories, armies).
    Total,
}

impl GameLength {
    pub const ALL: [GameLength; 3] = [GameLength::Short, GameLength::Middle, GameLength::Total];

    /// The sudden-death threshold (of 16 cities in 1805), or `None` for total domination.
    pub fn sudden_death_vp(self) -> Option<u32> {
        match self {
            GameLength::Short => Some(7),
            GameLength::Middle => Some(9),
            GameLength::Total => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            GameLength::Short => "short",
            GameLength::Middle => "middle",
            GameLength::Total => "total",
        }
    }
}

impl Default for ScenarioRules {
    fn default() -> Self {
        ScenarioRules {
            length: None,
            victory_vp: 0,
            trade_vp: 0,
            reform_success: 1.0,
            reform_cost_factor: 1.0,
            unrest: false,
            province_income: false,
            city_recruiting: false,
            home_recruiting: false,
            away_cost: 2,
            minor_turtle: false,
            minor_fortress: 0,
            fortresses: false,
            income_scale: 0,
        }
    }
}

impl ScenarioRules {
    pub fn is_default(&self) -> bool {
        *self == ScenarioRules::default()
    }

    /// Are victory cities in play (a length, or an explicit threshold)?
    pub fn cities_on(&self) -> bool {
        self.victory_vp > 0 || self.length.is_some()
    }

    /// The sudden-death threshold, if any: `victory_vp` when set, else the length's.
    pub fn sudden_death_vp(&self) -> Option<u32> {
        if self.victory_vp > 0 {
            Some(self.victory_vp)
        } else {
            self.length.and_then(GameLength::sudden_death_vp)
        }
    }
}

/// Unit types (`docs/rules-napoleonic.md`, "Unit types: implemented (step 4)").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UnitRules {
    pub enabled: bool,
    /// Reinforcement points per cavalry and per artillery (`raise`); infantry costs 1.
    pub cavalry_cost: u32,
    pub artillery_cost: u32,
    /// Most cavalry and most artillery in one army (a row of 6 each, within `army_cap`).
    pub cavalry_row: u32,
    pub artillery_row: u32,
    /// Pursuit of a retreating enemy: each of the winner's cavalry rolls `pursuit_dice` dice,
    /// each hitting on `pursuit_value` or less.
    pub pursuit_dice: u32,
    pub pursuit_value: u32,
    /// Cavalry screen: each of the retreating side's cavalry rolls one die and, on
    /// `cavalry_screen` or less, cancels one hit of the free round and pursuit (0: no screen,
    /// 6: every cavalry cancels a hit).
    pub cavalry_screen: u32,
    /// Attack value of an infantry with no artillery beside it (1; the battle round's
    /// experiment 1 tries 2, `docs/europe.md`, "Battle rules").
    pub infantry_attack: u32,
    /// Attack value of an infantry paired with a living artillery (2), one per gun.
    pub supported_attack: u32,
    /// Marshal die: in each melee phase of an army battle the attacking lead marshal rolls
    /// one die at cavalry's attack value (3) and a defending marshal one at its defence value
    /// (2). Not a unit: no pursuit, no screen, never a casualty.
    pub marshal_die: bool,
}

impl Default for UnitRules {
    fn default() -> Self {
        UnitRules {
            enabled: false,
            cavalry_cost: 2,
            artillery_cost: 3,
            cavalry_row: 6,
            artillery_row: 6,
            pursuit_dice: 2,
            pursuit_value: 3,
            cavalry_screen: 0,
            infantry_attack: 1,
            supported_attack: 2,
            marshal_die: false,
        }
    }
}

impl UnitRules {
    pub fn is_default(&self) -> bool {
        *self == UnitRules::default()
    }
}

/// Battle rules (`docs/rules-napoleonic.md`, "Battles").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BattleRules {
    pub enabled: bool,
    /// Armies within marching reach of the battle may join it (marching to the guns): the
    /// attacker chooses (`join` phase), the defender's join by `defender_join_p`.
    pub join: bool,
    /// The defender's armies within reach join, largest first, while its chance of holding
    /// is below this (a standing rule: the defender doesn't act in the attacker's turn).
    pub defender_join_p: f64,
    /// Dice rolls per round; the attacker decides to continue or retreat after each round.
    pub rolls_per_round: u32,
    /// The defending armies retreat when their chance of holding drops below this.
    pub defender_retreat_p: f64,
    /// A retreating side first takes a free round: up to 3 dice, each hitting on this or more.
    pub free_hit: u8,
    /// Pursuit: dice for this share of the winner's army units (rounded up), each hitting on
    /// `pursuit_hit` or more. Stands in for cavalry until unit types exist (step 4).
    pub pursuit_share: f64,
    pub pursuit_hit: u8,
    /// A marshal whose army is destroyed is killed on a d6 roll of this or less (and returns
    /// after twice `marshals.return_turns`), otherwise captured (returns after
    /// `return_turns`).
    pub killed_on: u8,
    /// Garrison battles (needs unit types): a garrison attack (`blitz`, or `attack` as the
    /// same) opens an army battle instead of a skirmish: the attacker's armies within reach may
    /// join, the defender joins and retreats by the standing rules, and after each round the
    /// attacker presses on or retreats (a free round and pursuit). A garrison that attacked and
    /// didn't take its target can't attack or move again that turn.
    pub garrison: bool,
}

impl Default for BattleRules {
    fn default() -> Self {
        BattleRules {
            enabled: false,
            join: true,
            defender_join_p: 0.6,
            rolls_per_round: 3,
            defender_retreat_p: 0.2,
            free_hit: 4,
            pursuit_share: 0.25,
            pursuit_hit: 5,
            killed_on: 2,
            garrison: false,
        }
    }
}

impl BattleRules {
    pub fn is_default(&self) -> bool {
        *self == BattleRules::default()
    }
}

/// Marshal rules (`docs/rules-napoleonic.md`, "Forces" and "Experience").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MarshalRules {
    pub enabled: bool,
    /// Marshals per player.
    pub per_player: u8,
    /// Units an army may hold (3 rows of 6).
    pub army_cap: u32,
    /// Garrison units a territory may hold (units not in an army).
    pub garrison_cap: u32,
    /// Forage train of a marshal at supply level 0, and its growth per level.
    pub train_base: u32,
    pub train_step: u32,
    /// Highest supply level (train_base + train_step * supply_max), and highest movement.
    pub supply_max: u8,
    pub movement_max: u8,
    /// Owner's turns before a lost marshal returns (with an empty army) at the owner's
    /// largest territory.
    pub return_turns: u8,
    /// Extra melee dice per marshal level (unit types): the attacking lead army's marshal and
    /// the defending marshal each add `battle_dice * level` dice hitting on 2 (infantry
    /// value), where level is the skill levels gained, `movement - 1 + supply + pending`.
    /// 0 is off.
    #[serde(skip_serializing_if = "is_zero_u32")]
    pub battle_dice: u32,
    /// A marshal killed in battle never returns (a captured one still does).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dead_stay_dead: bool,
    /// Rookie marshals (rules round 3): a killed marshal is replaced `rookie_turns` of the
    /// owner's turns later by a new commander (the next of the nation's rookie names in the
    /// scenario) with no levels. Takes precedence over `dead_stay_dead`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rookies: bool,
    #[serde(skip_serializing_if = "is_two_u8")]
    pub rookie_turns: u8,
    /// Victories per level (rules round 3; 1 = every win is a level).
    #[serde(skip_serializing_if = "is_one_u32")]
    pub level_wins: u32,
    /// Levels won take effect after the turn (rules round 3): they can be spent from the next
    /// turn of the marshal's owner, never in the turn of the victory.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub level_after_turn: bool,
}

fn is_two_u8(x: &u8) -> bool {
    *x == 2
}

fn is_one_u32(x: &u32) -> bool {
    *x == 1
}

fn is_two(x: &u32) -> bool {
    *x == 2
}

fn is_zero_u32(x: &u32) -> bool {
    *x == 0
}

impl Default for MarshalRules {
    fn default() -> Self {
        MarshalRules {
            enabled: false,
            per_player: 3,
            army_cap: 18,
            garrison_cap: 6,
            train_base: 4,
            train_step: 2,
            supply_max: 3,
            movement_max: 4,
            return_turns: 3,
            battle_dice: 0,
            dead_stay_dead: false,
            rookies: false,
            rookie_turns: 2,
            level_wins: 1,
            level_after_turn: false,
        }
    }
}

impl MarshalRules {
    pub fn is_default(&self) -> bool {
        *self == MarshalRules::default()
    }
}

/// Forage limits (`docs/rules-napoleonic.md`, "Supply: forage limits"). Each territory feeds its
/// map `forage` value, or by default `base + floor(bonus_scale * region bonus / region size)`
/// armies (a territory in a rich region, big bonus for its size, feeds more). A territory over
/// its limit loses `ceil(excess / divisor)` armies, never going below 1, when
/// `attrition_timing` says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ForageRules {
    pub enabled: bool,
    /// Armies any territory feeds.
    pub base: u32,
    /// Weight on the territory's share of its region bonus.
    pub bonus_scale: f64,
    /// Excess armies per army lost to attrition (rounded up).
    pub divisor: u32,
    /// Winter every this many rounds (0 = never): limits are multiplied by `winter_factor`
    /// (rounded down, at least 1) during that round.
    pub winter_every: u32,
    pub winter_factor: f64,
    /// When attrition is applied.
    pub attrition_timing: AttritionTiming,
}

/// When forage attrition is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttritionTiming {
    /// At the start of the owner's turn, before income: stacks held through the opponents'
    /// turns pay, while placing and attacking in the same turn is free (concentrate to fight).
    StartOfTurn,
    /// At the end of the owner's turn, after attacking and fortifying.
    EndOfTurn,
    /// After the last seat's turn, for every player at once (a supply phase). Seat-unfair:
    /// the last seat's fresh placements pay at once, the first seat's had a whole round to
    /// be used.
    EndOfRound,
}

impl Default for ForageRules {
    fn default() -> Self {
        ForageRules {
            enabled: false,
            base: 3,
            bonus_scale: 2.0,
            divisor: 4,
            winter_every: 0,
            winter_factor: 0.5,
            attrition_timing: AttritionTiming::StartOfTurn,
        }
    }
}

impl ForageRules {
    pub fn is_default(&self) -> bool {
        *self == ForageRules::default()
    }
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
    /// Battle ruleset: a landing's defenders fire a free first round (every unit at its
    /// defence value) before the battle starts (the landing penalty of the Napoleonic draft).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub landing_first_round: bool,
    /// One naval unit type (`docs/europe.md`, "Battle rules"): fleets (squadrons) carry up to
    /// `squadron_capacity` units each and fight at full strength while loaded; their cargo is
    /// lost if they sink. Transports can't be built, and a scenario's starting transports are
    /// left out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub squadrons: bool,
    /// Units a squadron carries (`squadrons`).
    pub squadron_capacity: u32,
}

impl Default for NavalRules {
    fn default() -> Self {
        NavalRules {
            fleet_cost: 3,
            transport_cost: 1,
            transport_capacity: 2,
            ship_moves: 2,
            fleet_hit: 4,
            landing_first_round: false,
            squadrons: false,
            squadron_capacity: 3,
        }
    }
}

impl NavalRules {
    pub fn is_default(&self) -> bool {
        *self == NavalRules::default()
    }
}

#[cfg(test)]
mod standard_tests {
    use super::*;

    #[test]
    fn standard_rules_use_fixed_cards() {
        assert_eq!(RulesConfig::default().card_bonus, CardBonus::Escalating);
        assert_eq!(RulesConfig::standard().card_bonus, CardBonus::Fixed);
        let r = RulesConfig::from_json_standard(&serde_json::json!({"fortify": "adjacent"})).unwrap();
        assert_eq!(r, RulesConfig { fortify: FortifyMode::Adjacent, ..RulesConfig::standard() });
        let e = RulesConfig::from_json_standard(&serde_json::json!({"card_bonus": "escalating"})).unwrap();
        assert_eq!(e, RulesConfig::default());
    }
}

fn is_zero(x: &u32) -> bool {
    *x == 0
}

impl Default for RulesConfig {
    fn default() -> Self {
        RulesConfig {
            setup: SetupMode::DealAndRandomPlace,
            scenario: None,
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
            upkeep: 0,
            naval: NavalRules::default(),
            forage: ForageRules::default(),
            marshals: MarshalRules::default(),
            battles: BattleRules::default(),
            units: UnitRules::default(),
            scenario_rules: ScenarioRules::default(),
            nations: NationRules::default(),
            region_bonuses: true,
            treasury: TreasuryRules::default(),
        }
    }
}

/// Named rule presets (`RulesConfig::preset`).
pub const PRESETS: &[&str] =
    &["napoleonic-europe", "napoleonic-europe-short", "napoleonic-europe-middle", "napoleonic-europe-total"];

impl RulesConfig {
    /// The standard rules where games are set up (the arena CLI, the play server): the default
    /// with fixed card bonuses. `Default` stays escalating, so stored rules, golden logs and
    /// tests keep their meaning; escalating is still available as `card_bonus: "escalating"`.
    pub fn standard() -> Self {
        RulesConfig { card_bonus: CardBonus::Fixed, ..Default::default() }
    }

    /// Rules from a JSON object, with missing fields from `standard()` (so fixed cards unless
    /// `card_bonus` is given). Other fields default as in `Default`, which is the same.
    pub fn from_json_standard(v: &serde_json::Value) -> Result<Self, serde_json::Error> {
        let mut v = v.clone();
        if let Some(o) = v.as_object_mut() {
            o.entry("card_bonus").or_insert_with(|| serde_json::json!(CardBonus::Fixed));
        }
        serde_json::from_value(v)
    }

    /// A named preset, expanded to an ordinary config (which logs record in full).
    /// `napoleonic-europe`: the 1805 scenario on `europe-naval` (`docs/europe.md`, section 2)
    /// with fixed cards, forage, marshals, battles and unit types, transports of 3, and the
    /// 30-round limit, victory cities with the middle game length, risky reform (90%) and
    /// permanent marshal death (since rules round 3: rookies replace killed marshals); and
    /// since round 5a the province economy: no region bonuses, province income with the home
    /// bonus, no cards, minors turtling in fortress capitals (+3). City-only recruiting stays
    /// an option (`docs/europe.md`, "Economy"). Since phase 4 the treasury is on (no cap): an
    /// unspent pool can be banked for later turns. Since the
    /// balance round: fortresses, scaled province income (5 points a unit), and every nation
    /// mechanic of phase 5b plus treaties (`docs/europe.md`, "Balance round"); since the
    /// diplomacy rounds offers, breakable treaties, general subsidies, passive unrest and
    /// standing access (`docs/europe.md`, "Diplomacy", "Standing access"); since the battle
    /// rules round garrison battles (`battles.garrison`, `docs/europe.md`, "Battle rules");
    /// since rules round 3 counter offers, overstay unrest for the host, staying regardless
    /// when access ends, and slower level-ups after the turn (`docs/europe.md`, "Rules round 3");
    /// since preset round 4 infantry attack 2 and the marshal die (`docs/europe.md`, "Preset
    /// round 4"; the Ottomans' reform penalty left the scenario data then).
    /// `napoleonic-europe-short`, `-middle` (the same as the plain name) and `-total` pick the
    /// game length (`GameLength`).
    pub fn preset(name: &str) -> Option<RulesConfig> {
        let length = match name {
            "napoleonic-europe" | "napoleonic-europe-middle" => GameLength::Middle,
            "napoleonic-europe-short" => GameLength::Short,
            "napoleonic-europe-total" => GameLength::Total,
            _ => return None,
        };
        Some(RulesConfig {
            setup: SetupMode::Scenario,
            scenario: Some("1805".into()),
            card_bonus: CardBonus::None,
            region_bonuses: false,
            max_rounds: 30,
            naval: NavalRules { transport_capacity: 3, ..Default::default() },
            forage: ForageRules { enabled: true, ..Default::default() },
            // Rules round 3: killed marshals return as rookies after 2 turns (instead of
            // staying dead), levels take 2 victories and count from after the turn.
            marshals: MarshalRules { enabled: true, rookies: true, rookie_turns: 2, level_wins: 2, level_after_turn: true, ..Default::default() },
            // Battle rules round: garrison attacks are army battles (`docs/europe.md`,
            // "Battle rules").
            battles: BattleRules { enabled: true, garrison: true, ..Default::default() },
            // Preset round 4 (user): infantry attacks at 2 with or without an artillery beside
            // it (no support bonus: the battle round measured none), and the marshal die (the
            // attacking lead marshal rolls at 3, a defending one at 2) (`docs/europe.md`,
            // "Preset round 4").
            units: UnitRules { enabled: true, infantry_attack: 2, supported_attack: 2, marshal_die: true, ..Default::default() },
            scenario_rules: ScenarioRules {
                length: Some(length),
                reform_success: 0.9,
                province_income: true,
                minor_turtle: true,
                minor_fortress: 3,
                fortresses: true,
                income_scale: 5,
                ..Default::default()
            },
            treasury: TreasuryRules { enabled: true, cap: 0 },
            nations: crate::politics::NationRules {
                uprisings: true,
                join_fraction: 0.25,
                decay: true,
                defeat_reform: true,
                relations: crate::politics::Relations::Historical,
                subsidies: true,
                treaties: true,
                // Diplomacy round: general subsidies, Britain's unrest for leaving France alone,
                // breakable treaties, offers of peace and access. Trade treaties are off
                // (`trade_income` 0): with +1 or +2 a turn they stalled the game and starved the
                // Ottomans, whom no one trusts (`docs/notes.md`, "Europe 1805: diplomacy round").
                subsidies_general: true,
                passive_unrest: true,
                breakable: true,
                diplomacy: true,
                trade_income: 0,
                // Second diplomacy round: armies may stand in a partner's land (guests);
                // overstaying unthreatened costs unrest 1 and 0.05 of the host's friendliness
                // a turn (`docs/europe.md`, "Standing access").
                access_stay: true,
                guest_unrest: 1,
                guest_beta: 0.05,
                // Rules round 3: counter offers; overstaying angers the host's people (its
                // unrest); when access ends a guest may stay regardless (a breach).
                counter_offers: true,
                overstay_host_unrest: true,
                access_end_choice: true,
                ..Default::default()
            },
            ..Default::default()
        })
    }

    /// Parse a `--rules` argument: a preset name, or a JSON object of `RulesConfig` fields
    /// (missing fields from `standard()`, so fixed cards unless `card_bonus` is given). A JSON
    /// object may also name a `"preset"` to start from.
    pub fn parse_arg(s: &str) -> Result<RulesConfig, String> {
        let s = s.trim();
        if !s.starts_with('{') {
            return RulesConfig::preset(s).ok_or_else(|| format!("unknown rules preset '{s}', known: {PRESETS:?}"));
        }
        let mut v: serde_json::Value = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if let Some(name) = v.as_object_mut().and_then(|o| o.remove("preset")) {
            let name = name.as_str().ok_or("preset must be a string")?;
            let base = RulesConfig::preset(name).ok_or_else(|| format!("unknown rules preset '{name}'"))?;
            let mut b = serde_json::to_value(base).unwrap();
            merge(&mut b, v);
            return serde_json::from_value(b).map_err(|e| e.to_string());
        }
        RulesConfig::from_json_standard(&v).map_err(|e| e.to_string())
    }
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

/// Merge JSON objects recursively (`b` wins).
fn merge(a: &mut serde_json::Value, b: serde_json::Value) {
    match (a, b) {
        (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
            for (k, v) in b {
                merge(a.entry(k).or_insert(serde_json::Value::Null), v);
            }
        }
        (a, b) => *a = b,
    }
}
