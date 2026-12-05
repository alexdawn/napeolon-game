// PURE: naval support (docs/log-format.md "Naval games (version 2)", docs/rules-naval.md).
// Ship state for the replay, ship annotations added while parsing, action-log text, trail marks
// and turn-summary parts. No DOM access: imported by log.js, trail.js and the node tests.

export const SHIP_ICON = { fleet: '⚓', transport: '⛵' };
export const NAVAL_ACTION_KINDS = new Set(['build', 'load', 'move_ship', 'unload',
  'load_units', 'embark', 'move_group', 'join_group', 'split_ship', 'unload_group']);
export const NAVAL_EVENT_KINDS = new Set(['ship_built', 'loaded', 'ship_moved', 'naval_battle', 'ship_sunk', 'unloaded', 'landed',
  'cargo_changed', 'landing_started', 'landing_ended', 'ship_grouped']);

/** True if the map has sea zones. */
export function hasSeas(map) {
  return Boolean(map && Array.isArray(map.seas) && map.seas.length);
}

function num(x) {
  const n = Number(x);
  return Number.isFinite(n) ? n : 0;
}
function inRange(state, t) {
  return Number.isInteger(t) && t >= 0 && t < state.armies.length;
}

// ---------------------------------------------------------------- state

/** Ships are kept in `state.ships`: Map ship id -> {id, owner, kind, zone, cargo}. */
export function cloneShips(ships) {
  const out = new Map();
  if (ships) for (const [id, s] of ships) out.set(id, { ...s });
  return out;
}

/**
 * Apply a naval event to a state in place. Returns false if `ev` is not a naval event.
 * Follows the state-change column of the spec (and crates/arena/tests/arena.rs replay_and_check).
 */
export function applyNavalEvent(state, ev, warn) {
  if (!NAVAL_EVENT_KINDS.has(ev.kind)) return false;
  if (!state.ships) state.ships = new Map();
  const ships = state.ships;
  const ship = () => {
    const s = ships.get(ev.ship);
    if (!s && warn) warn('ship:' + ev.kind, `${ev.kind}: unknown ship ${ev.ship} (further unknown ships not reported)`);
    return s;
  };
  switch (ev.kind) {
    case 'ship_built':
      if (ships.has(ev.ship) && warn) warn('shipdup', `ship_built: ship id ${ev.ship} already exists`);
      ships.set(ev.ship, { id: ev.ship, owner: ev.player, kind: ev.ship_kind === 'fleet' ? 'fleet' : 'transport', zone: ev.zone, cargo: 0 });
      break;
    case 'loaded': {
      if (inRange(state, ev.from)) state.armies[ev.from] -= num(ev.count);
      const s = ship();
      if (s) s.cargo += num(ev.count);
      break;
    }
    case 'ship_moved': {
      const s = ship();
      if (s) s.zone = ev.to;
      break;
    }
    case 'naval_battle':
      break; // summary only; each lost ship has its own ship_sunk
    case 'ship_sunk':
      if (!ships.delete(ev.ship) && warn) warn('ship:sunk', `ship_sunk: unknown ship ${ev.ship}`);
      break;
    case 'unloaded': {
      if (inRange(state, ev.to)) state.armies[ev.to] += num(ev.count);
      const s = ship();
      // Under the garrison cap part of the cargo may stay aboard.
      if (s) s.cargo = Math.max(0, s.cargo - num(ev.count));
      break;
    }
    // Phase 4 (naval play under the Napoleonic rules).
    case 'cargo_changed': {
      const s = ship();
      if (s) s.cargo = num(ev.count);
      break;
    }
    case 'ship_grouped': {
      const s = ship();
      if (s) s.group = ev.group;
      break;
    }
    case 'landing_started':
      for (const id of Array.isArray(ev.ships) ? ev.ships : []) { const s = ships.get(id); if (s) s.cargo = 0; }
      break;
    case 'landing_ended':
      if (ev.conquered && inRange(state, ev.to)) state.armies[ev.to] = num(ev.landed);
      break;
    case 'landed': {
      const s = ship();
      if (s) s.cargo = 0;
      if (inRange(state, ev.to)) {
        state.armies[ev.to] -= num(ev.defender_losses);
        if (ev.conquered) {
          state.owner[ev.to] = ev.player;
          state.armies[ev.to] = num(ev.count) - num(ev.attacker_losses);
        }
      }
      break;
    }
    default: break;
  }
  return true;
}

/** Armies aboard ships, per seat (turn_end.armies counts them). */
export function cargoBySeat(state, nSeats) {
  const out = new Array(nSeats).fill(0);
  if (state.ships) for (const s of state.ships.values()) if (s.owner >= 0 && s.owner < nSeats) out[s.owner] += s.cargo;
  return out;
}

/** Fleet and transport counts per seat. */
export function shipCountsBySeat(state, nSeats) {
  const fleets = new Array(nSeats).fill(0), transports = new Array(nSeats).fill(0);
  if (state.ships) {
    for (const s of state.ships.values()) {
      if (!(s.owner >= 0 && s.owner < nSeats)) continue;
      if (s.kind === 'fleet') fleets[s.owner]++; else transports[s.owner]++;
    }
  }
  return { fleets, transports };
}

/**
 * Ships grouped by zone, then owner (sorted by seat):
 * Map zone -> [{owner, fleets, transports, cargo, ships: [ship, ...]}].
 */
export function shipsByZone(state) {
  const zones = new Map();
  if (!state.ships) return zones;
  for (const s of state.ships.values()) {
    let byOwner = zones.get(s.zone);
    if (!byOwner) { byOwner = new Map(); zones.set(s.zone, byOwner); }
    let g = byOwner.get(s.owner);
    if (!g) { g = { owner: s.owner, fleets: 0, transports: 0, cargo: 0, ships: [] }; byOwner.set(s.owner, g); }
    if (s.kind === 'fleet') g.fleets++; else g.transports++;
    g.cargo += s.cargo;
    g.ships.push(s);
  }
  const out = new Map();
  for (const [z, byOwner] of zones) {
    const list = [...byOwner.values()].sort((a, b) => a.owner - b.owner);
    for (const g of list) g.ships.sort((a, b) => (a.kind === b.kind ? a.id - b.id : a.kind === 'fleet' ? -1 : 1));
    out.set(z, list);
  }
  return out;
}

/** Compact badge text for one owner's ships in a zone, e.g. "⚓2 ⛵3(5)". */
export function shipBadgeText(g) {
  const parts = [];
  // Squadrons (`naval.squadrons`): fleets carry the cargo when there are no transports.
  if (g.fleets) parts.push(`${SHIP_ICON.fleet}${g.fleets}${g.cargo && !g.transports ? `(${g.cargo})` : ''}`);
  if (g.transports) parts.push(`${SHIP_ICON.transport}${g.transports}${g.cargo ? `(${g.cargo})` : ''}`);
  return parts.join(' ');
}

/** One line per ship for tooltips, e.g. "⛵ transport #5, 2 armies aboard". */
export function shipLine(s) {
  const cargo = s.kind === 'transport' || s.cargo ? (s.cargo ? `, ${s.cargo} ${s.cargo === 1 ? 'army' : 'armies'} aboard` : ', empty') : '';
  return `${SHIP_ICON[s.kind] ?? ''} ${s.kind} #${s.id}${cargo}`;
}

// ---------------------------------------------------------------- parse-time annotation

/**
 * Follow ships while parsing (kind, owner, zone, cargo) and stamp what a single line can't tell:
 * `line._shipKind` for actions naming a ship, and on events `_shipKind`, plus `_zone` (the ship's
 * sea) on loaded/unloaded/landed. This lets the action log and the trail draw sea arrows without
 * replaying the game. `index` is a Map kept across lines (one per log).
 */
export function annotateNaval(line, index) {
  const a = line.action;
  if (a && Number.isInteger(a.ship) && index.has(a.ship)) line._shipKind = index.get(a.ship).kind;
  for (const e of line.events) {
    if (!e || !NAVAL_EVENT_KINDS.has(e.kind) || e.kind === 'naval_battle') continue;
    if (e.kind === 'ship_built') {
      index.set(e.ship, { kind: e.ship_kind === 'fleet' ? 'fleet' : 'transport', owner: e.player, zone: e.zone, cargo: 0 });
      e._shipKind = index.get(e.ship).kind;
      if (a && a.kind === 'build') line._shipKind = e._shipKind;
      continue;
    }
    const s = index.get(e.ship);
    if (!s) continue;
    e._shipKind = s.kind;
    if (a && a.ship === e.ship) line._shipKind = s.kind;
    switch (e.kind) {
      case 'loaded': e._zone = s.zone; s.cargo += num(e.count); break;
      case 'ship_moved': s.zone = e.to; break;
      case 'unloaded': e._zone = s.zone; s.cargo = Math.max(0, s.cargo - num(e.count)); break;
      case 'landed': e._zone = s.zone; s.cargo = 0; break;
      case 'cargo_changed': s.cargo = num(e.count); break;
      case 'ship_sunk': index.delete(e.ship); break;
      default: break;
    }
  }
}

// ---------------------------------------------------------------- text

export function seaNameOf(map, id) {
  if (id === null || id === undefined) return '?';
  const z = map && Array.isArray(map.seas) ? (map._seaById ? map._seaById.get(id) : map.seas.find((s) => s.id === id)) : null;
  return z ? z.name ?? `Sea ${id}` : `Sea ${id}`;
}

const plural = (n, one, many = one + 's') => `${n} ${n === 1 ? one : many}`;
const unitsText = (k) => Array.isArray(k) ? (k.map((n, i) => (num(n) ? `${n}${'ica'[i]}` : '')).filter(Boolean).join(' ') || '0') : '?';
const shipRef = (kind, id) => `${kind ?? 'ship'} #${id ?? '?'}`;

/** Text for a naval action object (decision candidates), or null if not naval. */
export function navalActionObjectText(a, namer) {
  const sea = namer.sea || ((z) => `Sea ${z}`);
  switch (a.kind) {
    case 'build': return `build ${a.ship_kind ?? 'ship'} in ${sea(a.zone)}`;
    case 'load': return `load ${a.count ?? '?'} from ${namer.terr(a.from)} onto ship #${a.ship ?? '?'}`;
    case 'move_ship': return `sail ship #${a.ship ?? '?'} to ${sea(a.to)}`;
    case 'unload': return `unload ship #${a.ship ?? '?'} onto ${namer.terr(a.to)}`;
    case 'load_units': return `load ${unitsText(a.units)} from ${namer.terr(a.from)} onto ship #${a.ship ?? '?'}`;
    case 'embark': return `embark army ${a.marshal ?? '?'} onto ship #${a.ship ?? '?'}'s group`;
    case 'move_group': return `sail ship #${a.ship ?? '?'}'s group to ${sea(a.to)}`;
    case 'join_group': return `ship #${a.ship ?? '?'}'s group joins ship #${a.into ?? '?'}'s`;
    case 'split_ship': return `ship #${a.ship ?? '?'} leaves its group`;
    case 'unload_group': return `land ship #${a.ship ?? '?'}'s group on ${namer.terr(a.to)}`;
    default: return null;
  }
}

/** Sentence body (after the turn prefix) for a naval action line, or null if not naval. */
export function describeNavalBody(line, namer) {
  const a = line.action || {};
  if (!NAVAL_ACTION_KINDS.has(a.kind)) return null;
  const { terr, player } = namer;
  const sea = namer.sea || ((z) => `Sea ${z}`);
  const who = player(line.player);
  const evs = line.events || [];
  const kind = line._shipKind;
  switch (a.kind) {
    case 'build': {
      const k = a.ship_kind ?? kind ?? 'ship';
      return `${who} builds a ${k} ${SHIP_ICON[k] ?? ''} in ${sea(a.zone)}`.replace('  ', ' ');
    }
    case 'load': {
      const ev = evs.find((e) => e.kind === 'loaded');
      const n = ev ? ev.count : a.count;
      return `${who} loads ${plural(n ?? 0, 'army', 'armies')} from ${terr(a.from)} onto ${shipRef(kind ?? 'transport', a.ship)}${ev && ev._zone != null ? ` in ${sea(ev._zone)}` : ''}`;
    }
    case 'move_ship': {
      const ev = evs.find((e) => e.kind === 'ship_moved');
      return `${who} sails ${shipRef(kind, a.ship)} ${ev ? `from ${sea(ev.from)} ` : ''}to ${sea(a.to)}`;
    }
    case 'load_units': case 'embark': case 'move_group': case 'join_group': case 'split_ship':
      return `${who} ${navalActionObjectText(a, namer)}`;
    case 'unload_group': case 'unload': {
      const started = evs.find((e) => e.kind === 'landing_started');
      if (started) {
        const end = evs.find((e) => e.kind === 'landing_ended');
        return `${who} lands ${plural(started.count ?? 0, 'unit')} on ${terr(a.to)} from ${sea(started.zone)}${end ? (end.conquered ? `, conquered (${end.landed} move in)` : ', repelled') : ''}`;
      }
      if (a.kind === 'unload_group') {
        const n = evs.filter((e) => e.kind === 'unloaded').reduce((x, e) => x + num(e.count), 0);
        return `${who} unloads ${plural(n, 'unit')} onto ${terr(a.to)} from ship #${a.ship}'s group`;
      }
      const land = evs.find((e) => e.kind === 'landed');
      if (land) return `${who} lands ${plural(land.count ?? 0, 'army', 'armies')} on ${terr(a.to)} from ${shipRef(kind ?? 'transport', a.ship)}${land._zone != null ? ` in ${sea(land._zone)}` : ''}`;
      const un = evs.find((e) => e.kind === 'unloaded');
      return `${who} unloads ${un ? plural(un.count ?? 0, 'army', 'armies') + ' ' : ''}onto ${terr(a.to)} from ${shipRef(kind ?? 'transport', a.ship)}`;
    }
    default: return null;
  }
}

/** One naval event as a sentence (decision panel event list), or null if not naval. */
export function navalEventText(e, namer) {
  const { terr, player } = namer;
  const sea = namer.sea || ((z) => `Sea ${z}`);
  const ship = shipRef(e._shipKind, e.ship);
  switch (e.kind) {
    case 'ship_built': return `${player(e.player)} built ${e.ship_kind} #${e.ship} in ${sea(e.zone)}`;
    case 'loaded': return `${player(e.player)} loaded ${e.count} from ${terr(e.from)} onto ${ship}${e._zone != null ? ` in ${sea(e._zone)}` : ''}`;
    case 'ship_moved': return `${player(e.player)} moved ${ship} ${sea(e.from)} → ${sea(e.to)}`;
    case 'naval_battle': return `Sea battle in ${sea(e.zone)}, ${player(e.attacker)} vs ${player(e.defender)}: attacker lost ${e.attacker_losses}, defender lost ${e.defender_losses} (fleets) in ${plural(e.rounds ?? 0, 'round')}`;
    case 'ship_sunk': return `${player(e.owner)}'s ${ship} sunk in ${sea(e.zone)}${e.cargo ? ` with ${plural(e.cargo, 'army', 'armies')} aboard` : ''}`;
    case 'unloaded': return `${player(e.player)} unloaded ${e.count} from ${ship} onto ${terr(e.to)}`;
    case 'cargo_changed': return `${ship} now carries ${plural(num(e.count), 'unit')}`;
    case 'ship_grouped': return `${ship} is in group #${e.group}`;
    case 'landing_started': return `${player(e.player)} lands ${plural(num(e.count), 'unit')}${e.units ? ` (${unitsText(e.units)})` : ''} on ${terr(e.to)} from ${sea(e.zone)}`;
    case 'landing_ended': return e.conquered ? `the landing on ${terr(e.to)} succeeded: ${plural(num(e.landed), 'unit')} ashore` : `the landing on ${terr(e.to)} was repelled`;
    case 'landed': return `${player(e.player)} landed ${e.count} from ${ship} on ${terr(e.to)} (held by ${player(e.previous_owner)}): attacker lost ${e.attacker_losses}, defender lost ${e.defender_losses}${e.rolls != null ? ` in ${plural(e.rolls, 'roll')}` : ''}${e.conquered ? `, conquered, ${num(e.count) - num(e.attacker_losses)} move in` : ', repelled'}`;
    default: return null;
  }
}

/** Extra clauses for the naval events of a line (battles, sinkings, landing results). */
export function navalExtras(line, namer) {
  const { player } = namer;
  const sea = namer.sea || ((z) => `Sea ${z}`);
  const out = [];
  const sunk = new Map(); // owner -> {fleets, transports, cargo}
  for (const e of line.events || []) {
    switch (e.kind) {
      case 'naval_battle':
        out.push(`sea battle in ${sea(e.zone)} vs ${player(e.defender)}: lost ${plural(e.attacker_losses ?? 0, 'fleet')}, sank ${plural(e.defender_losses ?? 0, 'fleet')}${e.rounds ? ` in ${plural(e.rounds, 'round')}` : ''}`);
        break;
      case 'ship_sunk': {
        let s = sunk.get(e.owner);
        if (!s) { s = { fleets: 0, transports: 0, ships: 0, cargo: 0 }; sunk.set(e.owner, s); }
        s.ships++;
        if (e._shipKind === 'fleet') s.fleets++; else if (e._shipKind === 'transport') s.transports++;
        s.cargo += num(e.cargo);
        break;
      }
      case 'landing_ended':
        out.push(e.conquered ? `landing succeeded (${num(e.landed)} ashore)` : 'landing repelled');
        break;
      case 'landed':
        if (e.conquered) out.push(`lost ${e.attacker_losses ?? 0}, killed ${e.defender_losses ?? 0}, conquered (${num(e.count) - num(e.attacker_losses)} move in)`);
        else out.push(`repelled: lost ${e.attacker_losses ?? 0}, killed ${e.defender_losses ?? 0}`);
        break;
      default: break;
    }
  }
  const evs = line.events || [];
  const battle = evs.some((e) => e.kind === 'naval_battle'); // fleet losses are already in the battle clause
  for (const [owner, s] of sunk) {
    const removed = evs.some((e) => e.kind === 'eliminated' && e.player === owner);
    const what = [];
    if (s.fleets && (!battle || removed)) what.push(plural(s.fleets, 'fleet'));
    if (s.transports) what.push(plural(s.transports, 'transport'));
    if (!s.fleets && !s.transports) what.push(plural(s.ships, 'ship'));
    if (!what.length) continue;
    const drowned = s.cargo ? ` (${plural(s.cargo, 'army', 'armies')} drowned)` : '';
    if (removed) out.push(`${player(owner)}'s ${what.join(' + ')} removed${drowned}`);
    else if (owner === line.player) out.push(`lost own ${what.join(' + ')}${drowned}`);
    else out.push(`sank ${player(owner)}'s ${what.join(' + ')}${drowned}`);
  }
  return out;
}

// ---------------------------------------------------------------- trail

/**
 * Trail marks for one naval event, called from trail.js buildTrail. `get(key, init)` and
 * `touch(mark)` are buildTrail's helpers (touch adds the current action/step).
 *
 * Mark types (sea ids in `zone`, or `from`/`to` with `fromSea`/`toSea` set):
 *  - build:      {zone, fleets, transports, sunk}      point mark at a sea
 *  - sea_battle: {zone, battles, attackerLosses, defenderLosses, sunk}   point mark at a sea
 *  - sail:       {from, to (seas), ships: Set, fleets, transports}       sea -> sea arrow
 *  - load:       {from (territory), to (sea), total}                     coast -> sea arrow
 *  - unload:     {from (sea), to (territory), total}                     sea -> coast arrow
 *  - landing:    attack-like {from (sea), to, count, attackerLosses, defenderLosses, conquered, moved}
 */
export function navalTrailEvent(e, line, get, touch) {
  const p = e.player ?? line.player;
  switch (e.kind) {
    case 'ship_built': {
      const m = get(`build:${e.zone}`, { type: 'build', player: p, zone: e.zone, fleets: 0, transports: 0, sunk: 0 });
      touch(m);
      if (e.ship_kind === 'fleet') m.fleets++; else m.transports++;
      return true;
    }
    case 'ship_moved': {
      const m = get(`sail:${e.from}>${e.to}`, { type: 'sail', player: p, from: e.from, to: e.to, fromSea: true, toSea: true, ships: new Set(), fleets: 0, transports: 0 });
      touch(m);
      if (!m.ships.has(e.ship)) {
        m.ships.add(e.ship);
        if (e._shipKind === 'fleet') m.fleets++; else m.transports++;
      }
      return true;
    }
    case 'loaded': {
      if (e._zone == null) return true;
      const m = get(`load:${e.from}>${e._zone}`, { type: 'load', player: p, from: e.from, to: e._zone, toSea: true, total: 0 });
      touch(m);
      m.total += num(e.count);
      return true;
    }
    case 'unloaded': {
      if (e._zone == null) return true;
      const m = get(`unload:${e._zone}>${e.to}`, { type: 'unload', player: p, from: e._zone, to: e.to, fromSea: true, total: 0 });
      touch(m);
      m.total += num(e.count);
      return true;
    }
    case 'landed': {
      if (e._zone == null) return true;
      const m = get(`landing:${e._zone}>${e.to}`, {
        type: 'landing', player: p, from: e._zone, to: e.to, fromSea: true, count: 0,
        attackerLosses: 0, defenderLosses: 0, conquered: false, blitz: true, moved: 0,
      });
      touch(m);
      m.count++;
      m.attackerLosses += num(e.attacker_losses);
      m.defenderLosses += num(e.defender_losses);
      if (e.conquered) { m.conquered = true; m.moved += num(e.count) - num(e.attacker_losses); }
      return true;
    }
    case 'naval_battle': {
      const m = get(`sea_battle:${e.zone}`, { type: 'sea_battle', player: e.attacker ?? p, zone: e.zone, battles: 0, attackerLosses: 0, defenderLosses: 0, sunk: 0 });
      touch(m);
      m.battles++;
      m.attackerLosses += num(e.attacker_losses);
      m.defenderLosses += num(e.defender_losses);
      return true;
    }
    case 'ship_sunk': {
      // Sunk by a build in the same sea (unescorted transports), else shown at the sea as a battle/sinking.
      if (line.action?.kind === 'build' && line.action.zone === e.zone) {
        const b = get(`build:${e.zone}`, { type: 'build', player: p, zone: e.zone, fleets: 0, transports: 0, sunk: 0 });
        touch(b);
        b.sunk++;
        return true;
      }
      const m = get(`sea_battle:${e.zone}`, { type: 'sea_battle', player: line.player, zone: e.zone, battles: 0, attackerLosses: 0, defenderLosses: 0, sunk: 0 });
      touch(m);
      m.sunk++;
      return true;
    }
    default: return false;
  }
}

/** Short map label for a naval mark, or null if not naval. */
export function navalMarkLabel(m) {
  const ships = (f, t) => [f ? `${SHIP_ICON.fleet}${f}` : '', t ? `${SHIP_ICON.transport}${t}` : ''].filter(Boolean).join(' ');
  switch (m.type) {
    case 'build': return `+${ships(m.fleets, m.transports)}${m.sunk ? ` ✗${m.sunk}` : ''}`;
    case 'sail': return ships(m.fleets, m.transports);
    case 'load': return `${SHIP_ICON.transport}+${m.total}`;
    case 'unload': return `→${m.total}`;
    case 'sea_battle': return m.battles ? `⚔ ${m.attackerLosses}:${m.defenderLosses}${m.sunk > m.attackerLosses + m.defenderLosses ? ` ✗${m.sunk}` : ''}` : `✗${m.sunk}`;
    default: return null;
  }
}

/** Naval parts of a turn summary, e.g. ["built 1 fleet, 2 transports", "4 ship moves", ...]. */
export function navalSummaryParts(actions, start, end) {
  let fleets = 0, transports = 0, loaded = 0, moves = 0, landings = 0, landWins = 0, unloaded = 0, battles = 0, sunk = 0;
  for (let i = start; i < end && i < actions.length; i++) {
    for (const e of actions[i].events || []) {
      switch (e.kind) {
        case 'ship_built': if (e.ship_kind === 'fleet') fleets++; else transports++; break;
        case 'loaded': loaded += num(e.count); break;
        case 'ship_moved': moves++; break;
        case 'landed': landings++; if (e.conquered) landWins++; break;
        case 'unloaded': unloaded += num(e.count); break;
        case 'naval_battle': battles++; break;
        case 'ship_sunk': sunk++; break;
        default: break;
      }
    }
  }
  const parts = [];
  const built = [fleets ? plural(fleets, 'fleet') : '', transports ? plural(transports, 'transport') : ''].filter(Boolean);
  if (built.length) parts.push(`built ${built.join(', ')}`);
  if (loaded) parts.push(`loaded ${loaded}`);
  if (moves) parts.push(plural(moves, 'ship move'));
  if (battles) parts.push(plural(battles, 'sea battle'));
  if (sunk) parts.push(`${plural(sunk, 'ship')} sunk`);
  if (landings) parts.push(`${plural(landings, 'landing')} (${landWins} won)`);
  if (unloaded) parts.push(`unloaded ${unloaded}`);
  return parts;
}
