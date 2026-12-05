//! Actions (agent decisions) and events (their consequences, written to logs).

use crate::cards::Card;
use crate::map::{SeaId, TerritoryId};
use crate::marshal::{Fate, MarshalId, Skill};
use crate::naval::{ShipId, ShipKind};
use crate::politics::{ReformKind, TreatyKind, UnlockReason};
use crate::units::{Kinds, UnitKind};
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
    // Marshal ruleset.
    /// March an army one territory: a move into an own territory, an attack (to the end, all
    /// the army's units) into an enemy one.
    MarchArmy { marshal: MarshalId, to: TerritoryId },
    /// Spend a level won in battle on one of the marshal's skills.
    LevelUp { marshal: MarshalId, skill: Skill },
    // Battle ruleset (army battles fought in rounds).
    /// Battle ruleset, `join` phase: commit an army within reach to the declared battle.
    JoinBattle { marshal: MarshalId },
    /// Fight another round of the current army battle (in the `join` phase: start it).
    ContinueBattle,
    /// Retreat from the current army battle (taking a free round of hits and pursuit).
    RetreatBattle,
    // Unit types (step 4).
    /// Buy `count` units of a type from the reinforcement pool (cavalry and artillery cost
    /// `units.cavalry_cost` / `units.artillery_cost` each, infantry 1), mustered like `place`.
    Raise { territory: TerritoryId, unit: UnitKind, count: u32 },
    /// Occupy a conquered territory with this mix `[infantry, cavalry, artillery]` of the
    /// attacking garrison (`occupy` with a count moves the default mix, infantry first).
    OccupyUnits { units: Kinds },
    /// Fortify with this mix of garrison units (`fortify` with a count: infantry first).
    FortifyUnits { from: TerritoryId, to: TerritoryId, units: Kinds },
    // Scenarios.
    /// Spend the scenario's reform cost from the reinforcement pool to remove the seat's
    /// income penalty for good (from its next turn's income).
    Reform,
    /// Domestic unrest (`scenario_rules.unrest`): spend `amount` points from the reinforcement
    /// pool to lower the seat's unrest by as much.
    Appease { amount: u32 },
    /// Subsidies (`nations.subsidies`): a subsidiser pays `amount` points from its pool to
    /// major power `to`, which receives them at the start of its next turn.
    Subsidy { to: PlayerId, amount: u32 },
    // Naval play under the Napoleonic rules (phase 4).
    /// Load this mix `[infantry, cavalry, artillery]` of garrison units onto a transport
    /// (`load` with a count: infantry first).
    LoadUnits { ship: ShipId, from: TerritoryId, units: Kinds },
    /// Battle ruleset: a marshal boards his army onto the empty transports of `ship`'s group
    /// in a sea his territory touches, as many units as they carry (his march for the turn).
    Embark { marshal: MarshalId, ship: ShipId },
    /// Move `ship`'s group (`GameState::group_of`) one sea: shared moves (the smallest moves
    /// left), and its fleets fight as one side. A group with a fleet may enter a sea holding
    /// enemy fleets; its transports are sunk if its fleets lose.
    MoveGroup { ship: ShipId, to: SeaId },
    /// Put `ship`'s whole group into the group of `into` (same owner and sea). Free.
    JoinGroup { ship: ShipId, into: ShipId },
    /// Take `ship` out of its group (not a transport of an army spread over several). Free.
    SplitShip { ship: ShipId },
    /// Land every loaded transport of `ship`'s group (that may unload) on a coast at once.
    UnloadGroup { ship: ShipId, to: TerritoryId },
    /// Treasury (`treasury.enabled`): end placement and keep the rest of the pool for later.
    Bank,
    // Diplomacy round.
    /// Offers (`nations.diplomacy`): propose a treaty of kind `deal` for `rounds` rounds to
    /// major power `to`, with `payment` points from the pool as a sweetener (held until the
    /// answer: paid to `to` if it accepts, back to the proposer otherwise; either way received
    /// at the receiver's next turn). The game enters `Phase::Respond`: `to` answers at once
    /// (it is the acting seat, `GameState::actor`), then the proposer's turn goes on.
    Offer { to: PlayerId, deal: TreatyKind, rounds: u32, payment: u32 },
    /// `Phase::Respond`: the responder (not the current player) answers the pending offer
    /// made by `from` (`nations.diplomacy`).
    Respond { from: PlayerId, accept: bool },
    /// Breakable treaties (`nations.breakable`): end every treaty with `with` now, at a cost
    /// in unrest and in the other powers' friendliness. Attacks on `with` are legal after it.
    BreakTreaty { with: PlayerId },
    /// Military access (`nations.diplomacy`): march army `marshal` through `via`, a territory
    /// of a power that granted access, to `to` (a neighbour of `via`): a move if `to` is
    /// one's own, an attack otherwise. Uses two marches; the army doesn't stop in `via`.
    MarchThrough { marshal: MarshalId, via: TerritoryId, to: TerritoryId },
    // Rules round 3.
    /// Counter offers (`nations.counter_offers`), `Phase::Respond`: the responder answers the
    /// offer of `from` with its own terms (`deal`, `rounds`, `payment` from `from`'s pool to
    /// the responder). `from` then answers the counter (`Respond` with `from` = the
    /// responder). One counter per offer.
    Counter { from: PlayerId, deal: TreatyKind, rounds: u32, payment: u32 },
    /// Access ends (`nations.access_end_choice`), `Phase::AccessEnd`: the guest army
    /// `marshal` that lost its access leaves for the nearest own territory (`stay: false`),
    /// or stays regardless (`stay: true`): a breach of treaty that turns it on the host there.
    AccessEnd { marshal: MarshalId, stay: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceSource {
    Pool,
    CardBonus,
}

/// Unit types: a battle round's losses by type, `[infantry, cavalry, artillery]` for each side
/// (the same units as the event's `attacker_losses` and `defender_losses`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitLosses {
    pub attacker: Kinds,
    pub defender: Kinds,
}

/// Army battles with unit types: one combat phase of a `battle` round (`Event::Battle::phases`),
/// for showing the dice. Readers may ignore it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattlePhase {
    pub phase: CombatPhase,
    pub attacker: PhaseFire,
    pub defender: PhaseFire,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombatPhase {
    /// The opening salvo before round 1 (artillery).
    Salvo,
    /// Artillery.
    Ranged,
    /// Infantry, cavalry and the marshals' bonus dice.
    Melee,
}

/// One side's fire and losses in a combat phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseFire {
    /// Dice rolled by firing type `[infantry, cavalry, artillery, marshal]` (marshal: the
    /// side's marshal die under `units.marshal_die`, plus the bonus dice for its marshal's
    /// level).
    pub dice: [u32; 4],
    /// Of those, the dice that hit (before the cap that keeps a defender's last unit when both
    /// sides would be wiped out).
    pub hits: [u32; 4],
    /// The side's losses in the phase by type, over all its armies and the target's units.
    pub lost: Kinds,
    /// Defender: hits the walls took (not units).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub walls: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Placed {
        player: PlayerId,
        territory: TerritoryId,
        count: u32,
        source: PlaceSource,
        /// Unit types: the type raised (absent: infantry).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<UnitKind>,
    },
    Battle {
        from: TerritoryId,
        to: TerritoryId,
        attacker_losses: u32,
        defender_losses: u32,
        rolls: u32,
        /// Unit types: the losses by type.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_unit: Option<UnitLosses>,
        /// A round of a landing (`landing_started`): the attacker's losses are the landing
        /// party's, at sea (`from` is `to`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        landing: bool,
        /// Army battles with unit types: the round's combat phases with each side's dice, hits
        /// and losses (logs from 2026-12-05 on; empty elsewhere).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        phases: Vec<BattlePhase>,
    },
    Conquered { player: PlayerId, from: TerritoryId, to: TerritoryId, previous_owner: PlayerId },
    Moved {
        player: PlayerId,
        from: TerritoryId,
        to: TerritoryId,
        count: u32,
        /// Unit types: the units moved by type.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
    CardsTraded { player: PlayerId, cards: Vec<Card>, armies: u32 },
    CardDrawn { player: PlayerId, card: Card },
    Eliminated { player: PlayerId, by: PlayerId, cards_taken: u32 },
    TurnStarted {
        player: PlayerId,
        turn: u32,
        round: u32,
        reinforcements: u32,
        /// Treasury: points drawn from the treasury (part of `reinforcements`).
        #[serde(default, skip_serializing_if = "is_zero")]
        treasury: u32,
    },
    GameOver { reason: EndReason },
    // Naval ruleset.
    ShipBuilt { player: PlayerId, ship: ShipId, ship_kind: ShipKind, zone: SeaId },
    Loaded {
        player: PlayerId,
        ship: ShipId,
        from: TerritoryId,
        count: u32,
        /// Unit types: the units that left `from` by type (cargo itself is untyped).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
    ShipMoved { player: PlayerId, ship: ShipId, from: SeaId, to: SeaId },
    /// Summary of a battle fought to the end; each lost ship also gets a `ShipSunk`.
    NavalBattle { zone: SeaId, attacker: PlayerId, defender: PlayerId, attacker_losses: u32, defender_losses: u32, rounds: u32 },
    ShipSunk { ship: ShipId, owner: PlayerId, zone: SeaId, cargo: u32 },
    /// Marshal ruleset: an army moved `count` units (`armies[from] -= count; armies[to] +=
    /// count`), into an own territory or into one it just conquered.
    ArmyMoved {
        player: PlayerId,
        marshal: MarshalId,
        from: TerritoryId,
        to: TerritoryId,
        count: u32,
        /// Unit types: the army's units by type after the move.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
    /// After a `battle` in which an army took part: the attacking and defending marshals (if
    /// any) and whether the attacker took the territory. Informational.
    ArmyBattle { attacker: Option<MarshalId>, defender: Option<MarshalId>, attacker_won: bool },
    /// A marshal won a battle and gains a level to spend (from the next turn with
    /// `marshals.level_after_turn`), unless `no_level`: the victory gave none (fewer than
    /// `marshals.level_wins` since the last, or every skill at its maximum).
    MarshalVictory {
        player: PlayerId,
        marshal: MarshalId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_level: bool,
    },
    /// A level spent on a skill (its new level).
    MarshalLevel { player: PlayerId, marshal: MarshalId, skill: Skill, level: u8 },
    /// A marshal was lost (army destroyed, or its territory taken); its units there are gone
    /// with the territory or the battle.
    MarshalLost {
        player: PlayerId,
        marshal: MarshalId,
        territory: TerritoryId,
        /// Battle ruleset: captured or killed (on a roll) when its army was destroyed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fate: Option<Fate>,
    },
    /// Battle ruleset: an army joined the battle at `to`, committing `count` units from its
    /// own territory `from` (informational; the units stay there unless they advance).
    ArmyJoined { player: PlayerId, marshal: MarshalId, from: TerritoryId, to: TerritoryId, count: u32 },
    /// Battle ruleset: losses of an army that joined a battle from its own territory
    /// (`armies[territory] -= count`).
    ArmyLosses {
        player: PlayerId,
        marshal: MarshalId,
        territory: TerritoryId,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_unit: Option<Kinds>,
    },
    /// Battle ruleset: losses of a retreating side (free round plus pursuit;
    /// `armies[territory] -= count`). `pursuit` of them came from the pursuit dice.
    Pursuit {
        player: PlayerId,
        territory: TerritoryId,
        count: u32,
        pursuit: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_unit: Option<Kinds>,
    },
    /// Battle ruleset: a side retreated from the battle at `territory`; defending armies there
    /// withdraw to `to` (with `army_moved`), attackers stay where they attacked from.
    Retreat { player: PlayerId, territory: TerritoryId, attacker: bool, to: Option<TerritoryId> },
    /// Marshal ruleset: after an action, an army on the map whose size changed (mustered
    /// units, losses, attrition, boarding, joins and splits) now has `units` units (`kinds`
    /// by type with unit types). Replays set the army to this; armies that only moved get
    /// `army_moved` instead.
    ArmySize {
        player: PlayerId,
        marshal: MarshalId,
        units: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kinds: Option<Kinds>,
    },
    /// A lost marshal returned, with an empty army (also used for the initial placement).
    MarshalPlaced { player: PlayerId, marshal: MarshalId, territory: TerritoryId, units: u32 },
    /// Reinforcements that could not be mustered anywhere (no garrison or army room).
    ReinforcementsLost { player: PlayerId, count: u32 },
    /// Forage ruleset: armies lost at the end of the owner's turn for exceeding the limit.
    Attrition {
        player: PlayerId,
        territory: TerritoryId,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_unit: Option<Kinds>,
    },
    /// Armies unloaded into a friendly territory (`count` of the ship's cargo; the rest, if
    /// any, stays aboard).
    Unloaded {
        player: PlayerId,
        ship: ShipId,
        to: TerritoryId,
        count: u32,
        /// Unit types: the units unloaded by type.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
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
    /// Scenario: a reform was bought (`Action::Reform`).
    /// `failed`: a risky reform (`scenario_rules.reform_success`) that didn't take; the points
    /// are spent and the penalty stays.
    Reformed {
        player: PlayerId,
        cost: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        failed: bool,
        /// Nation mechanics: which reform, when not the scenario's own (decay, defeat).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reform: Option<ReformKind>,
        /// A reform after defeat: militia added to the pool at once.
        #[serde(default, skip_serializing_if = "is_zero")]
        militia: u32,
    },
    /// Scenario: at the start of `player`'s turn, it controls trade zone `zone` and gains
    /// `amount` (already part of the turn's `reinforcements`).
    TradeIncome { player: PlayerId, zone: SeaId, amount: u32 },
    /// Domestic unrest: at the start of `player`'s turn (after `turn_started`) its unrest rose
    /// by `rise` to `level`
    /// (`leader`: the extra rise for having the highest income).
    Unrest {
        player: PlayerId,
        rise: u32,
        level: u32,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        leader: bool,
        /// Generic uprisings: the rise for not holding all home territories.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        home: bool,
        /// Generic uprisings: the rise for the rebels' sympathy nation holding home territory.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        invaded: bool,
        /// Unrest for passivity (`nations.passive_unrest`): the rise for doing nothing against
        /// the rival in the last turn while it led.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        passive: bool,
    },
    /// Domestic unrest: `player` paid `amount` (`Action::Appease`); unrest is now `level`.
    Appeased { player: PlayerId, amount: u32, level: u32 },
    /// Domestic unrest reached the threshold: `territory` of `player` revolted. The `rebels`
    /// seat takes it with `armies` armies (all infantry), `player`'s garrison of `lost`
    /// armies there is gone, and unrest drops to 0. (An `eliminated` event follows if it was
    /// `player`'s last territory.)
    Revolt { player: PlayerId, rebels: PlayerId, territory: TerritoryId, armies: u32, lost: u32 },
    /// Uprising (`nations.uprisings`), at the end of `player`'s turn: its `territory` rose for
    /// the `rebels` seat with `armies` partisans. `taken`: the rebels hold it with `armies`
    /// (the garrison of `losses` is gone); otherwise the garrison lost `losses` units
    /// (`armies[territory] -= losses`; `by_unit` with unit types). An `eliminated` event
    /// follows if it was `player`'s last territory.
    Uprising {
        player: PlayerId,
        rebels: PlayerId,
        territory: TerritoryId,
        armies: u32,
        losses: u32,
        taken: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_unit: Option<Kinds>,
    },
    /// Uprisings: `player` walked into `territory` held by `rebels` who side with it. No fight:
    /// the territory passes to `player` with `joined` partisans as its garrison
    /// (`armies[territory] = joined`, all infantry); `disbanded` go home. The action then goes
    /// on as a move into an own territory (a march or an unload); an attack ends here.
    Liberated { player: PlayerId, territory: TerritoryId, rebels: PlayerId, joined: u32, disbanded: u32 },
    /// Subsidies: `player` paid `amount` to `to` (received at `to`'s next turn).
    Subsidy { player: PlayerId, to: PlayerId, amount: u32 },
    /// Subsidies: at the start of its turn (after `turn_started`), `player` received `amount`
    /// (added to the pool on top of the `reinforcements` of `turn_started`).
    SubsidyReceived { player: PlayerId, amount: u32 },
    /// Reform after defeat: unlocked at the start of `player`'s turn (`reason`: its capital
    /// lost, or its armies down to a share of their start).
    ReformUnlocked { player: PlayerId, reason: UnlockReason },
    /// A marshal boarded his army (`count` units, `units` by type) from `from` onto `ships`
    /// (each also gets a `loaded`). He is at sea until the army lands (`army_landed`) or its
    /// last transport is sunk (`marshal_lost`).
    Embarked {
        player: PlayerId,
        marshal: MarshalId,
        from: TerritoryId,
        ships: Vec<ShipId>,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
    /// A marshal at sea lost his army's last transport (`zone`); he returns like a captured
    /// marshal.
    MarshalLostAtSea { player: PlayerId, marshal: MarshalId, zone: SeaId },
    /// `ship` is now in group `group` (join or split; groups are informational for replays).
    ShipGrouped { player: PlayerId, ship: ShipId, group: ShipId },
    /// Unit types: the cargo of `ship` after a change other than `loaded` (a partial unload,
    /// survivors going back aboard), `count` units (`units` by type).
    CargoChanged {
        ship: ShipId,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
    /// Battle ruleset: a landing on `to` from `zone` begins. The cargo of `ships` (now empty)
    /// lands: `count` units (`units` by type), with the armies of `marshals`. The battle
    /// follows as usual (`battle` events with `landing`: the attacker's losses are the
    /// party's, not on a territory); `landing_ended` closes it.
    LandingStarted {
        player: PlayerId,
        to: TerritoryId,
        zone: SeaId,
        ships: Vec<ShipId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        marshals: Vec<MarshalId>,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
        previous_owner: PlayerId,
    },
    /// Battle ruleset: the landing on `to` is over. If `conquered` (after `conquered`), `to`
    /// holds the `landed` units that moved in (`armies[to] = landed`); landed armies get
    /// `army_landed`, and survivors that had no room went back aboard (`cargo_changed`).
    LandingEnded {
        player: PlayerId,
        to: TerritoryId,
        conquered: bool,
        landed: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
    /// A marshal's army came ashore on `to` with `count` units (part of `to`'s total, which
    /// `unloaded` or `landing_ended` already set).
    ArmyLanded {
        player: PlayerId,
        marshal: MarshalId,
        to: TerritoryId,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
    /// Offers: `player` offered `to` a treaty (`deal`, `rounds`) with `payment` points; the
    /// game is now in `respond`, with `to` acting.
    OfferMade { player: PlayerId, to: PlayerId, deal: TreatyKind, rounds: u32, payment: u32 },
    /// Offers: `player` answered the offer of `from` (back to `from`'s turn). `accepted`: the
    /// treaty holds through round `until`, and `payment` left `from`'s pool for `player`,
    /// received at its next turn (`subsidy_received`).
    OfferAnswered {
        player: PlayerId,
        from: PlayerId,
        deal: TreatyKind,
        accepted: bool,
        #[serde(default, skip_serializing_if = "is_zero")]
        until: u32,
        #[serde(default, skip_serializing_if = "is_zero")]
        payment: u32,
        /// Counter offers: `player` (the original proposer) answered `from`'s counter.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        counter: bool,
    },
    /// Counter offers: `player` answered the offer of `to` with other terms (`deal`,
    /// `rounds`, `payment` from `to`'s pool); the game stays in `respond`, with `to` acting.
    OfferCountered { player: PlayerId, to: PlayerId, deal: TreatyKind, rounds: u32, payment: u32 },
    /// Access ends with a choice (`nations.access_end_choice`): guest army `marshal` of
    /// `player` in `territory` of `host` lost its access. The game is in `access_end` with
    /// `player` acting: it leaves (`army_expelled`) or stays regardless (`stayed_regardless`).
    AccessLost { player: PlayerId, host: PlayerId, marshal: MarshalId, territory: TerritoryId },
    /// `player`'s army `marshal` stayed in `territory` of `host` regardless: treaties with
    /// `host` end (`treaty_broken` comes first, with the unrest), and the army fought the
    /// host's units there to the end: losses `attacker_losses` (the army) and
    /// `defender_losses` (the territory's other units), by type (`armies[territory]` falls by
    /// both totals). `won`: the territory passes to `player`, holding the army's survivors
    /// (lost host marshals get `marshal_lost`); otherwise the army is gone (`marshal_lost`).
    StayedRegardless {
        player: PlayerId,
        host: PlayerId,
        marshal: MarshalId,
        territory: TerritoryId,
        attacker_losses: Kinds,
        defender_losses: Kinds,
        won: bool,
    },
    /// Rookie marshals (`marshals.rookies`): killed marshal `marshal` of `player` is replaced
    /// by a new commander, `name`, with no levels (a `marshal_placed` follows when he takes
    /// the field).
    MarshalRookie { player: PlayerId, marshal: MarshalId, name: String },
    /// Breakable treaties: `player` broke its treaties with `with` (`kinds`). Its unrest rose
    /// by `unrest` to `level`; every other major power's friendliness toward it falls.
    TreatyBroken { player: PlayerId, with: PlayerId, kinds: Vec<TreatyKind>, unrest: u32, level: u32 },
    /// Standing access: guest army `marshal` of `player` had to leave `from` (access over, or
    /// its nation eliminated) and went to `to`, the nearest territory of its own, with `count`
    /// units (`armies[from] -= count; armies[to] += count`); with `to` absent the army is
    /// disbanded (`armies[from] -= count`; a `marshal_lost` follows unless the nation is out).
    ArmyExpelled {
        player: PlayerId,
        marshal: MarshalId,
        from: TerritoryId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<TerritoryId>,
        count: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        units: Option<Kinds>,
    },
    /// Standing access, at the end of `player`'s turn: its guest army `marshal` overstays in
    /// `territory` of `host` (at or over the forage limit, no enemy near). `player`'s unrest rose
    /// by `unrest` to `level`; `beta` is the friendliness `host` lost toward it (0 when the
    /// army is just at the limit). Nothing changes on the board.
    Overstay {
        player: PlayerId,
        host: PlayerId,
        marshal: MarshalId,
        territory: TerritoryId,
        unrest: u32,
        level: u32,
        #[serde(default, skip_serializing_if = "is_zero_f")]
        beta: f64,
        /// `nations.overstay_host_unrest`: `unrest` and `level` are the host's (its people
        /// resent the foreign army), not `player`'s.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        host_unrest: bool,
    },
    /// Treasury: `player` ended placement keeping `amount` (its treasury is now `treasury`;
    /// `lost` points above the cap are gone).
    Banked {
        player: PlayerId,
        amount: u32,
        treasury: u32,
        #[serde(default, skip_serializing_if = "is_zero")]
        lost: u32,
    },
}

fn is_zero_f(x: &f64) -> bool {
    *x == 0.0
}

fn is_zero(x: &u32) -> bool {
    *x == 0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Conquest,
    TurnLimit,
    /// Victory cities: a major power held `scenario_rules.victory_vp` VP at the end of a round.
    Victory,
}

/// Receives events from `GameState::apply`. Use `()` to discard them, which compiles to
/// nothing in search inner loops, or a `Vec<Event>` to collect them.
pub trait EventSink {
    fn emit(&mut self, e: impl FnOnce() -> Event);
    /// Does this sink keep events? (`()` doesn't, so work done only to report can be skipped.)
    fn enabled(&self) -> bool {
        true
    }
}

impl EventSink for () {
    #[inline(always)]
    fn emit(&mut self, _e: impl FnOnce() -> Event) {}
    #[inline(always)]
    fn enabled(&self) -> bool {
        false
    }
}

impl EventSink for Vec<Event> {
    #[inline]
    fn emit(&mut self, e: impl FnOnce() -> Event) {
        self.push(e());
    }
}
