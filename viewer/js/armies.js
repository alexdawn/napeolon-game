// PURE: marshal armies (docs/log-format.md, marshal ruleset; docs/rules-napoleonic.md step 2).
// Army state for the replay, event handling, badge/tooltip text, trail marks and turn-summary
// parts. No DOM access: imported by log.js, trail.js, the map layer and the node tests.
//
// Armies follow their events (marshal_placed, army_moved, marshal_lost, marshal_level,
// marshal_victory). Mustering and battle losses change an army's units without an event of
// their own, so at every turn end the state is resynchronised from the turn_end `marshals`
// snapshot (positions between turn ends come from events, unit counts may lag).

export const ARMY_ICON = '⚔';
export const ARMY_EVENT_KINDS = new Set(['army_moved', 'army_battle', 'marshal_victory', 'marshal_level', 'marshal_lost', 'marshal_placed', 'army_size', 'embarked', 'army_landed', 'marshal_lost_at_sea', 'army_expelled', 'marshal_rookie', 'stayed_regardless']);

function num(x) {
  const n = Number(x);
  return Number.isFinite(n) ? n : 0;
}

function fromSnapshot(m) {
  return {
    id: m.id, owner: m.owner, territory: m.territory ?? null, units: num(m.units),
    // Unit types (step 4): cavalry and artillery among the units (absent: 0; the rest infantry).
    cavalry: num(m.cavalry), artillery: num(m.artillery),
    movement: num(m.movement) || 1, supply: num(m.supply), wins: num(m.wins), pending: num(m.pending),
  };
}

/** Marshals from a setup or turn_end line's `marshals` list: Map id -> army. */
export function marshalsFrom(list) {
  const out = new Map();
  if (Array.isArray(list)) for (const m of list) if (m && Number.isInteger(m.id)) out.set(m.id, fromSnapshot(m));
  return out;
}

export function cloneMarshals(ms) {
  const out = new Map();
  if (ms) for (const [id, m] of ms) out.set(id, { ...m });
  return out;
}

/**
 * Apply an army event to `state.marshals` in place (totals are handled by log.js). Returns
 * false if `ev` is not an army event.
 */
export function applyArmyEvent(state, ev) {
  if (!ARMY_EVENT_KINDS.has(ev.kind)) return false;
  if (!state.marshals) state.marshals = new Map();
  const m = state.marshals.get(ev.marshal);
  switch (ev.kind) {
    case 'army_moved':
      if (m) {
        m.territory = ev.to; m.units = num(ev.count);
        // Unit types: the army's composition after the move; untyped logs keep infantry only.
        if (Array.isArray(ev.units)) { m.cavalry = num(ev.units[1]); m.artillery = num(ev.units[2]); }
        else { m.cavalry = Math.min(m.cavalry || 0, m.units); m.artillery = Math.min(m.artillery || 0, m.units - m.cavalry); }
      }
      break;
    // Standing access: a guest army sent home (or disbanded, `to` absent).
    case 'army_expelled':
      if (m) {
        if (Number.isInteger(ev.to)) m.territory = ev.to;
        else { m.territory = null; m.units = 0; m.cavalry = 0; m.artillery = 0; }
      }
      break;
    case 'marshal_placed':
      if (m) { m.territory = ev.territory; m.units = num(ev.units); m.cavalry = 0; m.artillery = 0; }
      else state.marshals.set(ev.marshal, { id: ev.marshal, owner: ev.player, territory: ev.territory, units: num(ev.units), cavalry: 0, artillery: 0, movement: 1, supply: 0, wins: 0, pending: 0 });
      break;
    case 'army_size':
      // An army's size after musters, losses, attrition or boarding (logs from 2026-11-28 on).
      if (m) {
        m.units = num(ev.units);
        if (Array.isArray(ev.kinds)) { m.cavalry = num(ev.kinds[1]); m.artillery = num(ev.kinds[2]); }
        else { m.cavalry = Math.min(m.cavalry || 0, m.units); m.artillery = Math.min(m.artillery || 0, m.units - m.cavalry); }
      }
      break;
    case 'marshal_lost': case 'marshal_lost_at_sea':
      if (m) { m.territory = null; m.aboard = false; m.units = 0; m.cavalry = 0; m.artillery = 0; m.pending = 0; }
      break;
    // Naval play (phase 4): a marshal boards his army, and lands with it.
    case 'embarked':
      if (m) {
        m.territory = null; m.aboard = true; m.units = num(ev.count);
        if (Array.isArray(ev.units)) { m.cavalry = num(ev.units[1]); m.artillery = num(ev.units[2]); }
      }
      break;
    case 'army_landed':
      if (m) {
        m.territory = ev.to; m.aboard = false; m.units = num(ev.count);
        if (Array.isArray(ev.units)) { m.cavalry = num(ev.units[1]); m.artillery = num(ev.units[2]); }
      }
      break;
    case 'marshal_level':
      if (m) { if (ev.skill === 'movement') m.movement = num(ev.level); else m.supply = num(ev.level); m.pending = Math.max(0, m.pending - 1); }
      break;
    case 'marshal_victory':
      // `no_level` (rules round 3: levels take several wins): a win without a level.
      if (m) { m.wins += 1; if (!ev.no_level) m.pending += 1; }
      break;
    case 'army_battle':
      break;
    // Rules round 3: a rookie replaces a killed marshal (no levels; `marshal_placed` follows).
    case 'marshal_rookie':
      if (m) { m.movement = 1; m.supply = 0; m.wins = 0; m.pending = 0; m.name = ev.name; }
      break;
    // A guest staying regardless: the army's losses (it keeps its place if it won).
    case 'stayed_regardless':
      if (m) {
        const lost = Array.isArray(ev.attacker_losses) ? ev.attacker_losses.map(num) : [0, 0, 0];
        m.units = Math.max(0, m.units - lost[0] - lost[1] - lost[2]);
        m.cavalry = Math.max(0, (m.cavalry || 0) - lost[1]); m.artillery = Math.max(0, (m.artillery || 0) - lost[2]);
      }
      break;
  }
  return true;
}

/** Replace the army state with a turn_end snapshot (exact units). */
export function syncMarshals(state, snapshot) {
  if (Array.isArray(snapshot)) state.marshals = marshalsFrom(snapshot);
}

/** Armies standing on territories: Map territory -> [army, ...] (by id). */
export function armiesByTerritory(state) {
  const out = new Map();
  for (const m of state.marshals?.values() ?? []) {
    if (m.territory == null) continue;
    if (!out.has(m.territory)) out.set(m.territory, []);
    out.get(m.territory).push(m);
  }
  for (const list of out.values()) list.sort((a, b) => a.id - b.id);
  return out;
}

/** Unit types: an army's composition, e.g. "8i 2c 2a" (types with none left out), or null for
 * an army of infantry only (and in games without unit types). */
export function armyComposition(m) {
  const c = num(m.cavalry), a = num(m.artillery);
  if (!c && !a) return null;
  const i = Math.max(0, num(m.units) - c - a);
  return [[i, 'i'], [c, 'c'], [a, 'a']].filter(([n]) => n > 0).map(([n, l]) => `${n}${l}`).join(' ');
}

/** Badge text for the armies on one territory, e.g. "⚔12" or "⚔12+5"; with unit types
 * "⚔12: 8i 2c 2a" (several armies: "⚔12: 8i 2c 2a + 5"). */
export function armyBadgeText(list) {
  const parts = list.map((m) => {
    const k = armyComposition(m);
    return k ? `${m.units}: ${k}` : `${m.units}`;
  });
  return ARMY_ICON + parts.join(list.some((m) => armyComposition(m)) ? ' + ' : '+');
}

/** Army losses by type (unit types: `army_losses.by_unit`). */
export function applyArmyLosses(m, ev) {
  m.units = Math.max(0, m.units - num(ev.count));
  if (Array.isArray(ev.by_unit)) {
    m.cavalry = Math.max(0, num(m.cavalry) - num(ev.by_unit[1]));
    m.artillery = Math.max(0, num(m.artillery) - num(ev.by_unit[2]));
  }
}

/** Tooltip line for one army. */
export function armyLine(m, train = null) {
  const t = train != null ? ` (train +${train})` : '';
  const lost = m.territory == null ? ' · away' : '';
  const k = armyComposition(m);
  return `Army ${m.id}: ${m.units} units${k ? ` (${k})` : ''} · movement ${m.movement} · supply ${m.supply}${t} · ${m.wins} win${m.wins === 1 ? '' : 's'}${m.pending ? ` · ${m.pending} level${m.pending === 1 ? '' : 's'} to spend` : ''}${lost}`;
}

/** Forage train of an army under the header's marshal rules (defaults as the engine's). */
export function trainOf(m, header) {
  const r = header?.rules?.marshals ?? {};
  return num(r.train_base ?? 4) + num(r.train_step ?? 2) * m.supply;
}

/** Trail marks for army events (march arrows). Returns true if handled. */
export function armyTrailEvent(e, line, get, touch) {
  if (e.kind !== 'army_moved') return ARMY_EVENT_KINDS.has(e.kind);
  if (!Number.isInteger(e.from) || !Number.isInteger(e.to)) return true;
  const m = get(`march:${e.from}>${e.to}`, { type: 'march', player: e.player ?? line.player, from: e.from, to: e.to, total: 0, armies: new Set() });
  touch(m);
  m.total += num(e.count);
  m.armies.add(e.marshal);
  return true;
}

/** Map label for an army mark, or null if not an army mark. */
export function armyMarkLabel(m) {
  return m.type === 'march' ? `${ARMY_ICON}→${m.total}` : null;
}

/** Turn-summary parts for army actions in [start, end). */
export function armySummaryParts(actions, start, end) {
  let marches = 0, battles = 0, won = 0, lost = 0, levels = 0;
  for (let i = start; i < end && i < actions.length; i++) {
    const line = actions[i];
    if (line.action?.kind === 'march_army') marches++;
    for (const e of line.events || []) {
      if (e.kind === 'army_battle' && e.attacker != null) { battles++; if (e.attacker_won) won++; }
      if (e.kind === 'marshal_lost' && e.player === line.player) lost++;
      if (e.kind === 'marshal_level') levels++;
    }
  }
  const parts = [];
  if (marches) parts.push(`${marches} march${marches === 1 ? '' : 'es'}${battles ? ` (${battles} army attack${battles === 1 ? '' : 's'}, ${won} won)` : ''}`);
  if (lost) parts.push(`${lost} marshal${lost === 1 ? '' : 's'} lost`);
  if (levels) parts.push(`${levels} level${levels === 1 ? '' : 's'} spent`);
  return parts;
}
