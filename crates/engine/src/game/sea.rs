//! Naval play under the Napoleonic rules (phase 4; `docs/europe.md`, section 2, items 3–7):
//! typed cargo, marshals embarking with their armies, ship groups that move and fight
//! together, landings fought as army battles, and the garrison cap on unloading.

use super::{GameState, Phase};
use crate::action::{Action, Event, EventSink};
use crate::battle::Dice;
use crate::map::{SeaId, TerritoryId};
use crate::marshal::{ArmyBattle, LandingParty, MarshalId};
use crate::naval::{ShipId, ShipKind};
use crate::units::{self, Kinds};

impl GameState {
    /// Landings are army battles and marshals may embark: the battle ruleset with unit types.
    pub fn naval_battles(&self) -> bool {
        self.units_on()
    }

    /// Units that may board a transport from `from`, by type: with marshals the free garrison
    /// (one unit stays unless an army holds the territory; none from a territory a garrison
    /// took this turn), else all but one.
    pub fn load_kinds(&self, from: TerritoryId) -> Kinds {
        if self.marshals_on() { self.attack_kinds(from) } else { units::without_keeper(&self.kinds_at(from)) }
    }

    /// `ship`'s group: the owner's ships in its sea with the same `group`, in id order.
    pub fn group_of(&self, ship: ShipId) -> Vec<ShipId> {
        let Some(sh) = self.ship(ship) else { return Vec::new() };
        self.ships.iter().filter(|s| s.owner == sh.owner && s.zone == sh.zone && s.group == sh.group).map(|s| s.id).collect()
    }

    /// Moves `ship`'s group still has together (the smallest moves left).
    pub fn group_moves(&self, ship: ShipId) -> u8 {
        self.group_of(ship).iter().filter_map(|&i| self.ship(i)).map(|s| s.moves_left).min().unwrap_or(0)
    }

    /// The transports carrying marshal `m`'s army.
    pub fn army_ships(&self, m: MarshalId) -> Vec<ShipId> {
        self.ships.iter().filter(|s| s.marshal == Some(m)).map(|s| s.id).collect()
    }

    /// The sea a marshal at sea is in.
    pub fn marshal_zone(&self, m: MarshalId) -> Option<SeaId> {
        self.ships.iter().find(|s| s.marshal == Some(m)).map(|s| s.zone)
    }

    /// Transports of `ship`'s group a marshal may board: empty, not moved, no army aboard.
    pub fn embark_ships(&self, ship: ShipId) -> Vec<ShipId> {
        self.group_of(ship)
            .into_iter()
            .filter(|&i| self.ship(i).is_some_and(|s| s.kind == ShipKind::Transport && !s.moved && s.cargo == 0 && s.marshal.is_none()))
            .collect()
    }

    /// Units army `m` would take aboard `ship`'s group (`Embark`): all that march with it, up to
    /// the empty transports' capacity.
    pub fn embark_units(&self, m: MarshalId, ship: ShipId) -> u32 {
        let cap = self.rules.naval.transport_capacity;
        self.march_attackers(m).min(cap * self.embark_ships(ship).len() as u32)
    }

    /// Ships that would land with `Unload { ship }`: the whole army if `ship` carries one,
    /// else `ship` alone.
    pub fn unload_set(&self, ship: ShipId) -> Vec<ShipId> {
        match self.ship(ship).and_then(|s| s.marshal) {
            Some(m) => self.army_ships(m),
            None => vec![ship],
        }
    }

    /// Ships that would land with `UnloadGroup { ship }`: every loaded transport of the group
    /// that may unload this turn.
    pub fn unload_group_set(&self, ship: ShipId) -> Vec<ShipId> {
        self.group_of(ship)
            .into_iter()
            .filter(|&i| self.ship(i).is_some_and(|s| s.kind == ShipKind::Transport && (s.cargo > 0 || s.marshal.is_some()) && s.loaded_turn != self.turn))
            .collect()
    }

    /// Can `ships` land on `to` (a coast of their sea)? Onto an own territory something must
    /// fit: an army, or garrison room (marshal ruleset).
    pub(super) fn check_landing(&self, ships: &[ShipId], to: TerritoryId) -> Result<(), &'static str> {
        let Some(first) = ships.first().and_then(|&i| self.ship(i)) else { return Err("nothing to unload") };
        if (to as usize) >= self.owner.len() || !self.map.is_coast(to, first.zone) {
            return Err("not a coast of the transport's sea");
        }
        let any_army = ships.iter().any(|&i| self.ship(i).is_some_and(|s| s.marshal.is_some()));
        let cargo: u32 = ships.iter().filter_map(|&i| self.ship(i)).map(|s| s.cargo).sum();
        if cargo == 0 && !any_army {
            return Err("nothing to unload");
        }
        if ships.iter().any(|&i| self.ship(i).is_some_and(|s| s.loaded_turn == self.turn)) {
            return Err("can't unload in the turn of loading");
        }
        if self.attack_blocked(self.current, to) {
            return Err("at peace with its owner (a treaty)");
        }
        if self.owner[to as usize] == self.current && self.marshals_on() && !any_army && self.garrison_room(to) == 0 {
            return Err("no garrison room there (the cargo would stay aboard)");
        }
        Ok(())
    }

    /// Validation of the phase 4 naval actions (`None`: not one of them).
    pub(super) fn check_sea(&self, action: &Action) -> Option<Result<(), &'static str>> {
        let p = self.current;
        let mine = |id: ShipId| self.ship(id).filter(|s| s.owner == p);
        let r = match (self.phase, *action) {
            (Phase::Attack, Action::LoadUnits { ship, from, units: k }) => (|| {
                let sh = mine(ship).ok_or("not your ship")?;
                if sh.kind != ShipKind::Transport {
                    Err("only transports carry armies")
                } else if sh.moved {
                    Err("transport has already moved")
                } else if sh.marshal.is_some() {
                    Err("an army is aboard")
                } else if (from as usize) >= self.owner.len() || self.owner[from as usize] != p || !self.map.is_coast(from, sh.zone) {
                    Err("load from your own territory on the transport's coast")
                } else if units::total(&k) == 0 || sh.cargo + units::total(&k) > self.rules.naval.transport_capacity {
                    Err("bad load count")
                } else if !units::within(&k, &self.load_kinds(from)) {
                    Err("those units can't board (free garrison units; one stays behind)")
                } else {
                    Ok(())
                }
            })(),
            (Phase::Attack, Action::Embark { marshal, ship }) => (|| {
                if !self.naval_battles() {
                    return Err("marshals embark under the battle ruleset with unit types");
                }
                let m = self.marshals.get(marshal as usize).filter(|m| m.owner == p).ok_or("not your marshal")?;
                let t = m.territory.ok_or("marshal is away or at sea")?;
                let sh = mine(ship).ok_or("not your ship")?;
                if m.moves_left == 0 {
                    Err("army has no marches left")
                } else if !self.map.is_coast(t, sh.zone) {
                    Err("the ships must be in a sea the army's territory touches")
                } else if self.embark_ships(ship).is_empty() {
                    Err("no empty transport in that group that hasn't moved")
                } else if self.march_attackers(marshal) == 0 {
                    Err("army has no units to embark (one stays behind to hold its territory)")
                } else {
                    Ok(())
                }
            })(),
            (Phase::Attack, Action::MoveGroup { ship, to }) => (|| {
                let sh = mine(ship).ok_or("not your ship")?;
                let group = self.group_of(ship);
                if self.group_moves(ship) == 0 {
                    Err("a ship of the group has no moves left")
                } else if to as usize >= self.map.num_seas() || !self.map.sea_neighbours(sh.zone).contains(&to) {
                    Err("not an adjacent sea")
                } else if self.enemy_fleets_in(to, p) && !group.iter().any(|&i| self.ship(i).is_some_and(|s| s.kind == ShipKind::Fleet)) {
                    Err("transports can't enter a sea with enemy fleets without a fleet in the group")
                } else {
                    Ok(())
                }
            })(),
            (Phase::Attack, Action::JoinGroup { ship, into }) => (|| {
                let a = mine(ship).ok_or("not your ship")?;
                let b = mine(into).ok_or("not your ship")?;
                if a.zone != b.zone {
                    Err("ships join a group in the same sea")
                } else if a.group == b.group {
                    Err("already in that group")
                } else {
                    Ok(())
                }
            })(),
            (Phase::Attack, Action::SplitShip { ship }) => (|| {
                let sh = mine(ship).ok_or("not your ship")?;
                if self.group_of(ship).len() < 2 {
                    Err("the ship is alone in its group")
                } else if sh.marshal.is_some_and(|m| self.army_ships(m).len() > 1) {
                    Err("an army's transports stay together")
                } else {
                    Ok(())
                }
            })(),
            (Phase::Attack, Action::UnloadGroup { ship, to }) => (|| {
                mine(ship).ok_or("not your ship")?;
                self.check_landing(&self.unload_group_set(ship), to)
            })(),
            (Phase::Reinforce | Phase::PlaceAfterTrade, Action::Bank) => {
                if !self.rules.treasury.enabled {
                    Err("the treasury rule is off")
                } else if self.phase == Phase::Reinforce && self.hands[p as usize].len() >= self.rules.forced_trade_hand {
                    Err("must trade cards first")
                } else if self.pool == 0 {
                    Err("nothing to bank")
                } else {
                    Ok(())
                }
            }
            (_, Action::LoadUnits { .. } | Action::Embark { .. } | Action::MoveGroup { .. } | Action::JoinGroup { .. })
            | (_, Action::SplitShip { .. } | Action::UnloadGroup { .. } | Action::Bank) => Err("action not allowed in this phase"),
            _ => return None,
        };
        Some(r)
    }

    /// Phase 4 legal actions in the attack phase: embarking, group moves, joins and splits,
    /// group landings. (Single-ship loads, moves and unloads are in `push_naval`.)
    pub(super) fn push_sea(&self, out: &mut Vec<Action>) {
        let p = self.current;
        // Own ships sorted into groups (sea, group key, id): O(n log n) however many ships.
        let mut own: Vec<&crate::naval::Ship> = self.ships.iter().filter(|s| s.owner == p).collect();
        if own.is_empty() {
            return;
        }
        own.sort_unstable_by_key(|s| (s.zone, s.group, s.id));
        let army_len = |m: MarshalId| self.ships.iter().filter(|s| s.marshal == Some(m)).count();
        let mut groups: Vec<&[&crate::naval::Ship]> = Vec::new();
        let mut i = 0;
        while i < own.len() {
            let mut j = i + 1;
            while j < own.len() && own[j].zone == own[i].zone && own[j].group == own[i].group {
                j += 1;
            }
            groups.push(&own[i..j]);
            i = j;
        }
        let mut zone_first: Option<(SeaId, ShipId)> = None;
        for g in &groups {
            let (rep, zone) = (g[0].id, g[0].zone);
            if g.len() > 1 {
                let moves = g.iter().map(|s| s.moves_left).min().unwrap_or(0);
                if moves > 0 {
                    let fleet = g.iter().any(|s| s.kind == ShipKind::Fleet);
                    for &z in self.map.sea_neighbours(zone) {
                        if fleet || !self.enemy_fleets_in(z, p) {
                            out.push(Action::MoveGroup { ship: rep, to: z });
                        }
                    }
                }
                let set: Vec<ShipId> = g
                    .iter()
                    .filter(|s| s.kind == ShipKind::Transport && (s.cargo > 0 || s.marshal.is_some()) && s.loaded_turn != self.turn)
                    .map(|s| s.id)
                    .collect();
                if set.len() > 1 {
                    for &t in self.map.sea_coasts(zone) {
                        if self.check_landing(&set, t).is_ok() {
                            out.push(Action::UnloadGroup { ship: rep, to: t });
                        }
                    }
                }
                // One split per group (the last ship that may leave), to keep the list short.
                if let Some(x) = g.iter().rev().find(|s| !s.marshal.is_some_and(|m| army_len(m) > 1)) {
                    out.push(Action::SplitShip { ship: x.id });
                }
            }
            // Each group may join the first group of its sea.
            match zone_first {
                Some((z, first)) if z == zone => out.push(Action::JoinGroup { ship: rep, into: first }),
                _ => zone_first = Some((zone, rep)),
            }
        }
        if self.naval_battles() {
            for m in self.marshals.iter().filter(|m| m.owner == p && m.moves_left > 0) {
                let Some(t) = m.territory else { continue };
                if self.map.coast_seas(t).is_empty() || self.march_attackers(m.id) == 0 {
                    continue;
                }
                for g in &groups {
                    if !self.map.is_coast(t, g[0].zone) {
                        continue;
                    }
                    if let Some(e) = g.iter().find(|s| s.kind == ShipKind::Transport && !s.moved && s.cargo == 0 && s.marshal.is_none()) {
                        out.push(Action::Embark { marshal: m.id, ship: e.id });
                    }
                }
            }
        }
    }

    /// Take `ship` out of its group. If it was the group's key, the others keep a key of their
    /// own (the lowest id among them), so the ship doesn't rejoin them by coming back.
    pub(super) fn detach<S: EventSink>(&mut self, ship: ShipId, sink: &mut S) {
        let sh = self.ship(ship).expect("ship exists").clone();
        let others: Vec<ShipId> = self.group_of(ship).into_iter().filter(|&i| i != ship).collect();
        if others.is_empty() && sh.group == ship {
            return;
        }
        if sh.group == ship {
            let key = others[0];
            for &i in &others {
                self.ship_mut(i).group = key;
                sink.emit(|| Event::ShipGrouped { player: sh.owner, ship: i, group: key });
            }
        }
        self.ship_mut(ship).group = ship;
        sink.emit(|| Event::ShipGrouped { player: sh.owner, ship, group: ship });
    }

    /// Board units `k` from `from` onto `ship`.
    pub(super) fn load_units<S: EventSink>(&mut self, ship: ShipId, from: TerritoryId, k: Kinds, sink: &mut S) {
        let p = self.current;
        self.remove_kinds(from, &k);
        let turn = self.turn;
        let sh = self.ship_mut(ship);
        let mut now = sh.units;
        units::add(&mut now, &k);
        sh.set_units(now);
        sh.loaded_turn = turn;
        let count = units::total(&k);
        let units = self.units_on().then_some(k);
        sink.emit(|| Event::Loaded { player: p, ship, from, count, units });
    }

    /// `Embark`: the marshal's best units that fit go aboard the empty transports of the
    /// group, filling them in turn; the rest stay as garrison.
    pub(super) fn embark<S: EventSink>(&mut self, id: MarshalId, ship: ShipId, sink: &mut S) {
        let p = self.current;
        let from = self.marshals[id as usize].territory.expect("checked");
        let n = self.embark_units(id, ship);
        let mut left = self.commit_kinds(id, n);
        let all = left;
        let cap = self.rules.naval.transport_capacity;
        let mut used = Vec::new();
        for e in self.embark_ships(ship) {
            if units::total(&left) == 0 && !used.is_empty() {
                break;
            }
            // Guns and horses first, so each transport's load is easy to read.
            let k = units::take_in_order(&left, cap, &[units::ART, units::CAV, units::INF]);
            units::sub(&mut left, &k);
            self.load_units(e, from, k, sink);
            self.ship_mut(e).marshal = Some(id);
            used.push(e);
        }
        // The army's units that stay behind become garrison: the marshal's army is what boarded.
        let m = &mut self.marshals[id as usize];
        m.set_kinds(&all);
        m.territory = None;
        m.aboard = true;
        m.moves_left = 0;
        let count = units::total(&all);
        let units = self.units_on().then_some(all);
        sink.emit(|| Event::Embarked { player: p, marshal: id, from, ships: used, count, units });
    }

    /// `MoveGroup`: every ship of the group moves one sea; then its fleets fight as one side.
    pub(super) fn move_group<D: Dice + ?Sized, S: EventSink>(&mut self, ship: ShipId, to: SeaId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let group = self.group_of(ship);
        let mut fleet = false;
        for &i in &group {
            let sh = self.ship_mut(i);
            let from = sh.zone;
            sh.zone = to;
            sh.moves_left -= 1;
            sh.moved = true;
            fleet |= sh.kind == ShipKind::Fleet;
            sink.emit(|| Event::ShipMoved { player: p, ship: i, from, to });
        }
        if fleet {
            if self.enemy_fleets_in(to, p) {
                for &i in &group {
                    self.ship_mut(i).moves_left = 0;
                }
            }
            self.naval_combat(to, dice, sink);
        }
    }

    /// `JoinGroup`: `ship`'s whole group takes the group key of `into`.
    pub(super) fn join_group<S: EventSink>(&mut self, ship: ShipId, into: ShipId, sink: &mut S) {
        let p = self.current;
        let key = self.ship(into).expect("checked").group;
        for i in self.group_of(ship) {
            self.ship_mut(i).group = key;
            sink.emit(|| Event::ShipGrouped { player: p, ship: i, group: key });
        }
    }

    /// Sunk ships carrying armies: the army loses their cargo, and a marshal with no transport
    /// left is lost at sea. Call after removing `sunk` from `ships`.
    pub(super) fn armies_sunk<S: EventSink>(&mut self, sunk: &[(Option<MarshalId>, Kinds, SeaId)], sink: &mut S) {
        for &(m, k, zone) in sunk {
            let Some(m) = m else { continue };
            if !self.marshals[m as usize].aboard {
                continue;
            }
            let mut mk = self.marshals[m as usize].kinds();
            for i in 0..3 {
                mk[i] = mk[i].saturating_sub(k[i]);
            }
            self.marshals[m as usize].set_kinds(&mk);
            if self.army_ships(m).is_empty() {
                let base = self.rules.marshals.return_turns.max(1);
                let mm = &mut self.marshals[m as usize];
                mm.aboard = false;
                mm.set_kinds(&[0; 3]);
                mm.pending = 0;
                mm.moves_left = 0;
                mm.away = base;
                let (player, marshal) = (mm.owner, mm.id);
                sink.emit(|| Event::MarshalLostAtSea { player, marshal, zone });
            }
        }
    }

    /// Land `ships` (all in one sea) on `to`: a move onto an own territory (up to the garrison
    /// cap; armies land whole), else an assault. With the battle ruleset and unit types an
    /// assault is an army battle (`start_landing`); otherwise each ship lands in turn as before.
    pub(super) fn land<D: Dice + ?Sized, S: EventSink>(&mut self, ships: Vec<ShipId>, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        if self.owner[to as usize] == p && self.marshals_on() {
            self.land_friendly(&ships, to, sink);
        } else if self.naval_battles() {
            self.start_landing(ships, to, dice, sink);
        } else {
            for i in ships {
                if self.phase != Phase::Attack {
                    break;
                }
                if self.ship(i).is_some_and(|s| s.cargo > 0) {
                    self.unload(i, to, dice, sink);
                }
            }
        }
    }

    /// Unload onto an own territory: garrison cargo up to the garrison room (the rest stays
    /// aboard), armies whole with their marshals.
    fn land_friendly<S: EventSink>(&mut self, ships: &[ShipId], to: TerritoryId, sink: &mut S) {
        let p = self.current;
        let mut room = self.garrison_room(to);
        let mut landed: Vec<MarshalId> = Vec::new();
        for &i in ships {
            let sh = self.ship(i).expect("ship exists").clone();
            let k = match sh.marshal {
                Some(m) => {
                    if !landed.contains(&m) {
                        landed.push(m);
                    }
                    sh.units
                }
                None => {
                    let k = units::pick_moving(&sh.units, room.min(sh.cargo));
                    room -= units::total(&k);
                    k
                }
            };
            self.add_kinds(to, &k);
            let s = self.ship_mut(i);
            let mut rest = s.units;
            units::sub(&mut rest, &k);
            s.set_units(rest);
            s.marshal = None;
            s.moves_left = 0;
            s.moved = true;
            let count = units::total(&k);
            if count > 0 {
                let units = self.units_on().then_some(k);
                sink.emit(|| Event::Unloaded { player: p, ship: i, to, count, units });
            }
            if units::total(&rest) > 0 {
                let units = self.units_on().then_some(rest);
                let count = units::total(&rest);
                sink.emit(|| Event::CargoChanged { ship: i, count, units });
            }
        }
        for m in landed {
            self.put_ashore(m, to, sink);
        }
    }

    /// A marshal at sea comes ashore on `to` with his army (already counted on `to`).
    fn put_ashore<S: EventSink>(&mut self, m: MarshalId, to: TerritoryId, sink: &mut S) {
        let mm = &mut self.marshals[m as usize];
        mm.aboard = false;
        mm.territory = Some(to);
        mm.moves_left = 0;
        let (player, count, k) = (mm.owner, mm.units, mm.kinds());
        let units = self.units_on().then_some(k);
        sink.emit(|| Event::ArmyLanded { player, marshal: m, to, count, units });
    }

    /// An assault from the sea as an army battle: the cargo leaves its ships as the landing
    /// party; the attacker's land armies within reach may join (`join` phase); then the
    /// battle is fought to the end (the party can't retreat).
    fn start_landing<D: Dice + ?Sized, S: EventSink>(&mut self, ships: Vec<ShipId>, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        let prev = self.owner[to as usize];
        let zone = self.ship(ships[0]).expect("ship exists").zone;
        let mut party = LandingParty { zone, ships: ships.clone(), units: [0; 3], armies: Vec::new() };
        for &i in &ships {
            let s = self.ship_mut(i);
            let (k, m) = (s.units, s.marshal.take());
            s.set_units([0; 3]);
            s.moves_left = 0;
            s.moved = true;
            match m {
                Some(m) => match party.armies.iter_mut().find(|a| a.0 == m) {
                    Some(a) => units::add(&mut a.1, &k),
                    None => party.armies.push((m, k)),
                },
                None => units::add(&mut party.units, &k),
            }
        }
        party.armies.sort_by_key(|a| (std::cmp::Reverse(units::total(&a.1)), a.0));
        let total = party.total();
        let count = units::total(&total);
        let marshals: Vec<MarshalId> = party.armies.iter().map(|a| a.0).collect();
        let units = Some(total);
        sink.emit(|| Event::LandingStarted { player: p, to, zone, ships, marshals, count, units, previous_owner: prev });
        self.battle = Some(ArmyBattle {
            from: to,
            to,
            defender: prev,
            attackers: Vec::new(),
            defenders: Vec::new(),
            attacker_units: Vec::new(),
            defender_units: Vec::new(),
            defending_marshal: None,
            rounds: 0,
            landing: Some(party),
            walls: self.walls(to),
            garrison: None,
        });
        if self.join_candidates().is_empty() {
            self.begin_fighting(dice, sink);
        } else {
            self.phase = Phase::Join;
        }
    }

    /// Landing penalty (`naval.landing_first_round`): the defenders fire a free round at the
    /// landing party before the battle starts.
    pub(super) fn landing_first_round<D: Dice + ?Sized, S: EventSink>(&mut self, dice: &mut D, sink: &mut S) {
        let (a, d) = self.battle_kinds();
        let hits = units::free_round_hits(&d, false, &self.combat(), dice).min(units::total(&a));
        let to = self.battle.as_ref().unwrap().to;
        let loss = units::allocate(&self.attacker_contribs(), hits);
        let lead = self.hit_attackers_typed(&loss, sink);
        let al = units::total(&lead);
        let by_unit = Some(crate::action::UnitLosses { attacker: lead, defender: [0; 3] });
        sink.emit(|| Event::Battle { from: to, to, attacker_losses: al, defender_losses: 0, rolls: 2, by_unit, landing: true });
    }

    /// The attacking side's contributions, in the order losses are allocated over: a landing's
    /// garrison units and armies, then the armies in `attackers`.
    pub(super) fn attacker_contribs(&self) -> Vec<Kinds> {
        let Some(b) = &self.battle else { return Vec::new() };
        let mut v = Vec::new();
        if let Some(l) = &b.landing {
            v.push(l.units);
            v.extend(l.armies.iter().map(|a| a.1));
        }
        if let Some(g) = &b.garrison {
            v.push(*g);
        }
        v.extend(b.attacker_units.iter().copied());
        v
    }

    /// The attacking side by type: the landing party and the armies in `attackers`.
    pub(super) fn attacker_side(b: &ArmyBattle) -> Kinds {
        let mut k = Self::sum_kinds(&b.attacker_units);
        if let Some(l) = &b.landing {
            units::add(&mut k, &l.total());
        }
        if let Some(g) = &b.garrison {
            units::add(&mut k, g);
        }
        k
    }

    /// The landing won: the armies come ashore with their marshals, the garrison units up to
    /// the garrison cap; units with no room join the lead army as far as it has room, and the
    /// rest go back aboard. Returns the units now on `to`.
    pub(super) fn landing_won<S: EventSink>(&mut self, party: &LandingParty, to: TerritoryId, sink: &mut S) {
        let p = self.current;
        let mut on_to = [0u32; 3];
        let mut ashore: Vec<MarshalId> = Vec::new();
        for &(m, k) in &party.armies {
            if units::total(&k) == 0 {
                continue;
            }
            self.marshals[m as usize].set_kinds(&k);
            units::add(&mut on_to, &k);
            ashore.push(m);
        }
        let room = self.rules.marshals.garrison_cap + self.fortress_bonus(to);
        let g = units::pick_moving(&party.units, room);
        units::add(&mut on_to, &g);
        let mut rest = party.units;
        units::sub(&mut rest, &g);
        if let Some(&lead) = ashore.first() {
            // Extra units join the lead army, up to its cap (cavalry and artillery rows too).
            let mut join = [0u32; 3];
            for kind in [units::INF, units::CAV, units::ART] {
                while rest[kind] > 0 && self.army_room(&self.marshals[lead as usize], kind) > 0 {
                    rest[kind] -= 1;
                    join[kind] += 1;
                    let mut mk = self.marshals[lead as usize].kinds();
                    mk[kind] += 1;
                    self.marshals[lead as usize].set_kinds(&mk);
                }
            }
            units::add(&mut on_to, &join);
        }
        self.add_kinds(to, &on_to);
        let landed = units::total(&on_to);
        let units = self.units_on().then_some(on_to);
        sink.emit(|| Event::LandingEnded { player: p, to, conquered: true, landed, units });
        for m in ashore {
            self.put_ashore(m, to, sink);
        }
        // Back aboard: fill the party's ships again.
        let cap = self.rules.naval.transport_capacity;
        for &i in &party.ships {
            if units::total(&rest) == 0 {
                break;
            }
            if self.ship(i).is_none() {
                continue;
            }
            let k = units::take_in_order(&rest, cap, &units::MOVE_ORDER);
            units::sub(&mut rest, &k);
            self.ship_mut(i).set_units(k);
            let count = units::total(&k);
            let units = self.units_on().then_some(k);
            sink.emit(|| Event::CargoChanged { ship: i, count, units });
        }
        let _ = p;
    }

    /// The landing failed: every landed army is gone, and its marshal is lost on the beach.
    pub(super) fn landing_lost<D: Dice + ?Sized, S: EventSink>(&mut self, party: &LandingParty, to: TerritoryId, dice: &mut D, sink: &mut S) {
        let p = self.current;
        sink.emit(|| Event::LandingEnded { player: p, to, conquered: false, landed: 0, units: None });
        for &(m, _) in &party.armies {
            // Lost where they landed (`marshal_lost` on `to`).
            let mm = &mut self.marshals[m as usize];
            mm.aboard = false;
            mm.set_kinds(&[0; 3]);
            mm.territory = Some(to);
            self.lose_in_battle(m, dice, sink);
        }
    }

    /// Sides of a landing of `party` (by type) on `to` if every land army of ours within reach
    /// joined and the defender's standing rule added its armies: (attackers, defenders). For
    /// agents' estimates (the landing penalty, if on, is not included).
    pub fn preview_landing(&self, party: Kinds, to: TerritoryId) -> (Kinds, Kinds) {
        let mut s = self.clone();
        let zone = self.map.coast_seas(to).first().copied().unwrap_or(0);
        s.battle = Some(ArmyBattle {
            from: to,
            to,
            defender: s.owner[to as usize],
            attackers: Vec::new(),
            defenders: Vec::new(),
            attacker_units: Vec::new(),
            defender_units: Vec::new(),
            defending_marshal: None,
            rounds: 0,
            landing: Some(LandingParty { zone, ships: Vec::new(), units: party, armies: Vec::new() }),
            walls: self.walls(to),
            garrison: None,
        });
        let mut a_k = party;
        while let Some(&m) = s.join_candidates().first() {
            let t = s.marshals[m as usize].territory.unwrap();
            let c = s.spare_units(m);
            let k = s.commit_kinds(m, c);
            units::add(&mut a_k, &k);
            s.marshals[m as usize].moves_left = 0;
            let bm = s.battle.as_mut().unwrap();
            bm.attackers.push((m, t, c));
            bm.attacker_units.push(k);
        }
        let mut d_k = s.defence_kinds(to);
        for (m, _, c) in s.defender_joiners() {
            units::add(&mut d_k, &s.commit_kinds(m, c));
        }
        (a_k, d_k)
    }
}
