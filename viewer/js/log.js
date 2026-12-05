// Pure parsing + state reconstruction for game logs (docs/log-format.md v1, and v2 naval games).
// No DOM access: this module is imported by the browser viewer and by node tests.
import {
  applyNavalEvent, cloneShips, cargoBySeat, annotateNaval, seaNameOf,
  describeNavalBody, navalExtras, navalActionObjectText, NAVAL_ACTION_KINDS,
} from './naval.js';
import { applyArmyEvent, applyArmyLosses, cloneMarshals, marshalsFrom, syncMarshals } from './armies.js';

export const SUPPORTED_VERSION = 1;
/** Versions read without a warning (2 adds naval events; see naval.js). */
export const SUPPORTED_VERSIONS = [1, 2];

/** Collects warnings, logging each distinct message once to the console. */
function makeWarner(onWarn) {
  const seen = new Map();
  const list = [];
  return {
    list,
    warn(key, msg) {
      const n = (seen.get(key) || 0) + 1;
      seen.set(key, n);
      if (n === 1) {
        list.push(msg);
        if (onWarn) onWarn(msg);
      }
    },
    counts: seen,
  };
}

/**
 * Parse JSONL text into a structured log.
 * Never throws for bad lines; problems are reported in `warnings`.
 * @returns {{header, setup, actions, turnEnds, result, warnings: string[], lineCount: number}}
 */
export function parseLog(text, { onWarn = (m) => console.warn('[log] ' + m), shipIndex = new Map() } = {}) {
  const w = makeWarner(onWarn);
  const out = { header: null, setup: null, actions: [], turnEnds: [], result: null, warnings: w.list, lineCount: 0 };
  // Naval: ships followed while parsing (annotateNaval); appendLines passes the log's own index
  // so ships built in an earlier chunk are known.
  let start = 0;
  let lineNo = 0;
  const len = text.length;
  while (start < len) {
    let end = text.indexOf('\n', start);
    if (end === -1) end = len;
    const raw = text.slice(start, end).trim();
    start = end + 1;
    lineNo++;
    if (!raw) continue;
    out.lineCount++;
    let obj;
    try {
      obj = JSON.parse(raw);
    } catch (e) {
      w.warn('badjson', `line ${lineNo}: invalid JSON (${e.message}); further bad lines not reported individually`);
      continue;
    }
    if (!obj || typeof obj !== 'object' || Array.isArray(obj)) {
      w.warn('notobj', `line ${lineNo}: not a JSON object, ignored`);
      continue;
    }
    switch (obj.type) {
      case 'header':
        if (out.header) w.warn('dupheader', `line ${lineNo}: duplicate header ignored`);
        else out.header = obj;
        if (obj.version !== undefined && !SUPPORTED_VERSIONS.includes(obj.version)) {
          w.warn('version', `log version ${obj.version} differs from supported versions ${SUPPORTED_VERSIONS.join(', ')}; trying anyway`);
        }
        break;
      case 'setup':
        if (out.setup) w.warn('dupsetup', `line ${lineNo}: duplicate setup ignored`);
        else {
          out.setup = obj;
          // Scenario setups start with ships at sea.
          for (const sh of Array.isArray(obj.ships) ? obj.ships : []) {
            shipIndex.set(sh.id, { kind: sh.kind === 'fleet' ? 'fleet' : 'transport', owner: sh.owner, zone: sh.zone, cargo: 0 });
          }
        }
        break;
      case 'action':
        if (!Array.isArray(obj.events)) obj.events = [];
        if (!obj.action || typeof obj.action !== 'object') obj.action = { kind: 'unknown' };
        obj._turnEnd = null;
        annotateNaval(obj, shipIndex);
        out.actions.push(obj);
        break;
      case 'turn_end':
        obj._afterIndex = out.actions.length; // number of actions applied when this line was written
        out.turnEnds.push(obj);
        if (out.actions.length) out.actions[out.actions.length - 1]._turnEnd = obj;
        break;
      case 'result':
        out.result = obj;
        break;
      default:
        w.warn('type:' + obj.type, `unknown line type "${obj.type}" ignored`);
    }
  }
  if (!out.setup) w.warn('nosetup', 'no setup line found; the board cannot be reconstructed');
  if (!out.header) w.warn('noheader', 'no header line found');
  return out;
}

/**
 * Append already-parsed line objects (e.g. from the play server) to a log, giving the same
 * result as parsing the whole log at once. Built on parseLog. Returns the number of actions added.
 */
export function appendLines(log, objs, { onWarn = (m) => console.warn('[log] ' + m) } = {}) {
  if (!log._shipIndex) Object.defineProperty(log, '_shipIndex', { value: new Map(), enumerable: false });
  const chunk = parseLog(objs.map((o) => JSON.stringify(o)).join('\n'), {
    onWarn: (m) => { if (!/^no (setup|header) line found/.test(m)) onWarn(m); },
    shipIndex: log._shipIndex,
  });
  const offset = log.actions.length;
  if (chunk.header && !log.header) log.header = chunk.header;
  if (chunk.setup && !log.setup) log.setup = chunk.setup;
  if (chunk.result) log.result = chunk.result;
  log.actions.push(...chunk.actions);
  for (const te of chunk.turnEnds) {
    // A turn_end at the start of the chunk belongs to the last action of an earlier chunk.
    if (te._afterIndex === 0 && offset > 0) log.actions[offset - 1]._turnEnd = te;
    te._afterIndex += offset;
    log.turnEnds.push(te);
  }
  log.lineCount = (log.lineCount || 0) + chunk.lineCount;
  for (const m of chunk.warnings) {
    if (/^no (setup|header) line found/.test(m)) continue;
    if (Array.isArray(log.warnings) && !log.warnings.includes(m)) log.warnings.push(m);
  }
  return chunk.actions.length;
}

/** An empty log, to be filled with appendLines. */
export function emptyLog() {
  return { header: null, setup: null, actions: [], turnEnds: [], result: null, warnings: [], lineCount: 0 };
}

/** Number of seats, inferred from the header or the data. */
export function seatCount(log) {
  if (log.header && Array.isArray(log.header.players) && log.header.players.length) {
    return Math.max(...log.header.players.map((p, i) => (Number.isInteger(p.seat) ? p.seat : i))) + 1;
  }
  let n = 0;
  if (log.setup) for (const o of log.setup.owner || []) if (Number.isInteger(o)) n = Math.max(n, o + 1);
  for (const te of log.turnEnds) if (Array.isArray(te.territories)) n = Math.max(n, te.territories.length);
  return n;
}

/** Initial board state from the setup line. */
export function initialState(log) {
  const setup = log.setup || { owner: [], armies: [] };
  const owner = Int32Array.from(setup.owner || [], (x) => (Number.isInteger(x) ? x : -1));
  const armies = Int32Array.from(setup.armies || [], (x) => Number(x) || 0);
  const nSeats = seatCount(log);
  // Scenario rebel seats (domestic unrest) sleep until a revolt wakes them.
  const nations = Array.isArray(setup.nations) ? setup.nations : [];
  return {
    owner,
    armies,
    alive: Array.from({ length: nSeats }, (_, s) => !nations[s]?.rebels),
    cards: new Array(nSeats).fill(0), // hand sizes, tracked from card events
    unrest: new Array(nSeats).fill(0), // domestic unrest level per seat (scenario rule)
    gameOver: null,
    ships: setupShips(setup.ships), // naval: ship id -> {id, owner, kind, zone, cargo}
    marshals: marshalsFrom(setup.marshals), // marshal ruleset: id -> army (armies.js)
  };
}

/** Ships at the start (scenario setups list them; other setups start with none). */
function setupShips(list) {
  const m = new Map();
  for (const sh of Array.isArray(list) ? list : []) {
    m.set(sh.id, { id: sh.id, owner: sh.owner, kind: sh.kind === 'fleet' ? 'fleet' : 'transport', zone: sh.zone, cargo: 0 });
  }
  return m;
}

/**
 * Domestic unrest from a scenario log's setup line: Map seat -> revolt threshold, or null when
 * the rule is off.
 */
export function unrestThresholds(log) {
  const u = log && log.setup && log.setup.unrest;
  if (!Array.isArray(u) || !u.length) return null;
  return new Map(u.map((x) => [x.player, x.threshold]));
}

/**
 * Victory cities from a scenario log's setup line: Map territory id -> city name, or null
 * when the game has none.
 */
export function victoryCities(log) {
  const v = log && log.setup && log.setup.victory_cities;
  if (!Array.isArray(v) || !v.length) return null;
  return new Map(v.filter((c) => Number.isInteger(c.territory)).map((c) => [c.territory, String(c.city ?? '')]));
}

/** VP held per seat in `state` (cities only; trade-zone VP aren't counted here). */
export function vpCounts(state, cities, nSeats) {
  const out = new Array(nSeats).fill(0);
  for (const id of cities?.keys() || []) {
    const o = state.owner[id];
    if (o >= 0 && o < nSeats) out[o]++;
  }
  return out;
}

/**
 * Scenario nations per seat from the setup line ([{name, colour, minor?}]), or null for logs
 * without a scenario.
 */
export function nationsOf(log) {
  const n = log && log.setup && log.setup.nations;
  return Array.isArray(n) && n.length ? n : null;
}

/** Nation mechanics per seat (phase 5b), tracked from events: subsidies paid and received,
 * reform after defeat unlocked, the reforms made ('standard', 'decay', 'defeat'). */
function politicsOf(state) {
  state.politics ||= { paid: [], received: [], unlocked: [], reformed: [], treaties: [], broken: [] };
  state.politics.treaties ||= [];
  state.politics.broken ||= [];
  return state.politics;
}

function clonePolitics(p) {
  return {
    paid: p.paid.slice(), received: p.received.slice(), unlocked: p.unlocked.slice(), reformed: p.reformed.map((r) => (r ? r.slice() : r)),
    treaties: (p.treaties || []).map((t) => ({ ...t })), broken: (p.broken || []).slice(),
  };
}

/** Legend text for a seat's nation mechanics, e.g. "£ paid 6 · ⚒ reformed (defeat)" ('' if none). */
export function politicsText(state, s) {
  const p = state && state.politics;
  if (!p) return '';
  const out = [];
  if (p.paid[s]) out.push(`£ paid ${p.paid[s]}`);
  if (p.received[s]) out.push(`£ received ${p.received[s]}`);
  const rf = p.reformed[s] || [];
  if (p.unlocked[s] && !rf.includes('defeat')) out.push('⚒ reform after defeat open');
  if (rf.length) out.push(`⚒ reformed (${rf.join(', ')})`);
  // Diplomacy round: treaties made by offers (in force at the latest round seen) and broken.
  const round = state.round ?? 0;
  const ts = (p.treaties || []).filter((t) => (t.a === s || t.b === s) && t.until >= round);
  if (ts.length) out.push(`⚖ ${ts.map((t) => t.deal).join(', ')}`);
  if ((p.broken || [])[s]) out.push(`✗ broke ${p.broken[s]} treat${p.broken[s] === 1 ? 'y' : 'ies'}`);
  return out.join(' · ');
}

export function cloneState(s) {
  return {
    owner: Int32Array.from(s.owner),
    armies: Int32Array.from(s.armies),
    alive: s.alive.slice(),
    cards: s.cards.slice(),
    unrest: (s.unrest || []).slice(),
    treasury: s.treasury ? s.treasury.slice() : undefined,
    politics: s.politics ? clonePolitics(s.politics) : undefined,
    gameOver: s.gameOver,
    ships: cloneShips(s.ships),
    marshals: cloneMarshals(s.marshals),
  };
}

/**
 * Apply one action's events to a state, in place.
 * Unknown event kinds are ignored (reported via `warn`).
 */
export function applyAction(state, action, warn = defaultWarn) {
  for (const ev of action.events) applyEvent(state, ev, warn);
  // Marshal ruleset: exact army units at each turn end.
  if (action._turnEnd?.marshals) syncMarshals(state, action._turnEnd.marshals);
  return state;
}

const defaultWarned = new Set();
function defaultWarn(key, msg) {
  if (defaultWarned.has(key)) return;
  defaultWarned.add(key);
  console.warn('[log] ' + msg);
}

function inRange(state, t) {
  return Number.isInteger(t) && t >= 0 && t < state.armies.length;
}

function ensureSeat(state, p) {
  if (!Number.isInteger(p) || p < 0) return false;
  while (state.alive.length <= p) { state.alive.push(true); state.cards.push(0); }
  return true;
}

export function applyEvent(state, ev, warn = defaultWarn) {
  if (!ev || typeof ev !== 'object') return;
  switch (ev.kind) {
    case 'placed':
      if (inRange(state, ev.territory)) state.armies[ev.territory] += num(ev.count);
      break;
    case 'battle':
      // A landing's round (phase 4): the attacker's losses are the landing party's, at sea.
      if (!ev.landing && inRange(state, ev.from)) state.armies[ev.from] -= num(ev.attacker_losses);
      if (inRange(state, ev.to)) state.armies[ev.to] -= num(ev.defender_losses);
      break;
    case 'conquered':
      if (inRange(state, ev.to)) state.owner[ev.to] = ev.player;
      break;
    case 'moved':
      if (inRange(state, ev.from)) state.armies[ev.from] -= num(ev.count);
      if (inRange(state, ev.to)) state.armies[ev.to] += num(ev.count);
      break;
    case 'army_moved':
      if (inRange(state, ev.from)) state.armies[ev.from] -= num(ev.count);
      if (inRange(state, ev.to)) state.armies[ev.to] += num(ev.count);
      applyArmyEvent(state, ev);
      break;
    // Standing access (second diplomacy round): a guest army sent home, or disbanded.
    case 'army_expelled':
      if (inRange(state, ev.from)) state.armies[ev.from] -= num(ev.count);
      if (Number.isInteger(ev.to) && inRange(state, ev.to)) state.armies[ev.to] += num(ev.count);
      applyArmyEvent(state, ev);
      break;
    case 'overstay': {
      // Rules round 3 (`host_unrest`): the level is the host's.
      const who = ev.host_unrest ? ev.host : ev.player;
      if (ensureSeat(state, who)) { state.unrest ||= []; state.unrest[who] = num(ev.level); }
      break;
    }
    // Rules round 3: a guest staying regardless fights for the territory where it stands.
    case 'stayed_regardless': {
      const tot = (k) => (Array.isArray(k) ? k.reduce((x, y) => x + num(y), 0) : 0);
      if (inRange(state, ev.territory)) {
        state.armies[ev.territory] -= tot(ev.attacker_losses) + tot(ev.defender_losses);
        if (ev.won) state.owner[ev.territory] = ev.player;
      }
      applyArmyEvent(state, ev);
      break;
    }
    case 'marshal_rookie':
      applyArmyEvent(state, ev);
      break;
    case 'offer_countered': case 'access_lost':
      break;
    case 'army_battle': case 'marshal_victory': case 'marshal_level': case 'marshal_lost': case 'marshal_placed': case 'army_size':
    case 'embarked': case 'army_landed': case 'marshal_lost_at_sea':
      applyArmyEvent(state, ev);
      break;
    // Treasury: points banked per seat (drawn back into the pool at the seat's next turn).
    case 'banked':
      if (ensureSeat(state, ev.player)) { state.treasury ||= []; state.treasury[ev.player] = num(ev.treasury); }
      break;
    case 'reinforcements_lost': case 'retreat': case 'army_joined':
      break;
    case 'army_losses': case 'pursuit':
      if (inRange(state, ev.territory)) state.armies[ev.territory] -= num(ev.count);
      if (ev.kind === 'army_losses') { const m = state.marshals?.get(ev.marshal); if (m) applyArmyLosses(m, ev); }
      break;
    case 'attrition':
      if (inRange(state, ev.territory)) state.armies[ev.territory] -= num(ev.count);
      break;
    case 'cards_traded':
      if (ensureSeat(state, ev.player)) state.cards[ev.player] = Math.max(0, state.cards[ev.player] - (Array.isArray(ev.cards) ? ev.cards.length : 3));
      break;
    case 'card_drawn':
      if (ensureSeat(state, ev.player)) state.cards[ev.player] += 1;
      break;
    case 'eliminated': {
      if (ensureSeat(state, ev.player)) {
        state.alive[ev.player] = false;
        // cards_taken may be a count or a list of cards (spec is not explicit).
        const taken = Array.isArray(ev.cards_taken) ? ev.cards_taken.length : Number.isFinite(ev.cards_taken) ? ev.cards_taken : state.cards[ev.player];
        if (ensureSeat(state, ev.by)) state.cards[ev.by] += taken;
        state.cards[ev.player] = 0;
      }
      break;
    }
    case 'game_over':
      state.gameOver = ev.reason ?? 'unknown';
      break;
    case 'turn_started':
      if (ev.treasury && ensureSeat(state, ev.player) && state.treasury) state.treasury[ev.player] = 0;
      break;
    case 'trade_income':
      break;
    case 'reformed':
      if (!ev.failed && ensureSeat(state, ev.player)) {
        const p = politicsOf(state);
        (p.reformed[ev.player] ||= []).push(ev.reform || 'standard');
      }
      break;
    // Domestic unrest (scenario rule): the level per seat, and revolts to the rebel seat.
    case 'unrest': case 'appeased':
      if (ensureSeat(state, ev.player)) { state.unrest ||= []; state.unrest[ev.player] = num(ev.level); }
      break;
    case 'revolt':
      if (inRange(state, ev.territory)) { state.owner[ev.territory] = ev.rebels; state.armies[ev.territory] = num(ev.armies); }
      if (ensureSeat(state, ev.rebels)) state.alive[ev.rebels] = true;
      if (ensureSeat(state, ev.player)) { state.unrest ||= []; state.unrest[ev.player] = 0; }
      break;
    // Nation mechanics (phase 5b): uprisings against occupiers, liberation by the sympathy
    // nation, subsidies and reforms after defeat.
    case 'uprising':
      if (inRange(state, ev.territory)) {
        if (ev.taken) { state.owner[ev.territory] = ev.rebels; state.armies[ev.territory] = num(ev.armies); }
        else state.armies[ev.territory] = Math.max(0, state.armies[ev.territory] - num(ev.losses));
      }
      if (ev.taken && ensureSeat(state, ev.rebels)) state.alive[ev.rebels] = true;
      break;
    case 'liberated':
      if (inRange(state, ev.territory)) { state.owner[ev.territory] = ev.player; state.armies[ev.territory] = num(ev.joined); }
      break;
    case 'subsidy':
      if (ensureSeat(state, ev.player)) { const p = politicsOf(state); p.paid[ev.player] = (p.paid[ev.player] || 0) + num(ev.amount); }
      break;
    case 'subsidy_received':
      if (ensureSeat(state, ev.player)) { const p = politicsOf(state); p.received[ev.player] = (p.received[ev.player] || 0) + num(ev.amount); }
      break;
    case 'reform_unlocked':
      if (ensureSeat(state, ev.player)) politicsOf(state).unlocked[ev.player] = true;
      break;
    // Diplomacy round: offers (no board change), treaties signed and broken.
    case 'offer_made':
      break;
    case 'offer_answered':
      if (ev.accepted) politicsOf(state).treaties.push({ a: ev.from, b: ev.player, deal: ev.deal, until: num(ev.until) });
      break;
    case 'treaty_broken': {
      const p = politicsOf(state);
      p.treaties = p.treaties.filter((t) => !((t.a === ev.player && t.b === ev.with) || (t.a === ev.with && t.b === ev.player)));
      if (ensureSeat(state, ev.player)) {
        p.broken[ev.player] = (p.broken[ev.player] || 0) + 1;
        state.unrest ||= [];
        state.unrest[ev.player] = num(ev.level);
      }
      break;
    }
    default:
      if (applyNavalEvent(state, ev, warn)) break;
      warn('event:' + ev.kind, `unknown event kind "${ev.kind}" ignored`);
  }
}

function num(x) {
  const n = Number(x);
  return Number.isFinite(n) ? n : 0;
}

/**
 * A replay over a parsed log with periodic snapshots for fast random access.
 * Position p in [0, actions.length] means "state after the first p actions" (0 = setup).
 */
export class Replay {
  constructor(log, { interval = 50, onWarn } = {}) {
    this.log = log;
    this.interval = Math.max(1, interval | 0);
    const w = makeWarner(onWarn ?? ((m) => console.warn('[log] ' + m)));
    this.warnings = w.list;
    this._warn = w.warn;
    this.snapshots = [];
    const s = initialState(log);
    this.snapshots.push(cloneState(s));
    const acts = log.actions;
    for (let i = 0; i < acts.length; i++) {
      applyAction(s, acts[i], this._warn);
      if ((i + 1) % this.interval === 0) this.snapshots.push(cloneState(s));
    }
    this.finalState = s;
    this._cache = { pos: 0, state: cloneState(this.snapshots[0]) };
  }

  get length() { return this.log.actions.length; }

  /**
   * Append parsed log lines (as the play server sends them) and extend the snapshots, giving
   * the same states as rebuilding the replay from the whole log. The log must already have its
   * setup line. Returns the number of actions added.
   */
  append(objs) {
    const before = this.length;
    appendLines(this.log, objs, { onWarn: (m) => this._warn('append:' + m, m) });
    const s = this.finalState;
    const acts = this.log.actions;
    for (let i = before; i < acts.length; i++) {
      applyAction(s, acts[i], this._warn);
      if ((i + 1) % this.interval === 0) this.snapshots.push(cloneState(s));
    }
    return acts.length - before;
  }

  /** State after `pos` actions. Returned object must be treated as read-only. */
  stateAt(pos) {
    pos = Math.max(0, Math.min(this.length, pos | 0));
    const c = this._cache;
    const snapIdx = Math.floor(pos / this.interval);
    const snapPos = snapIdx * this.interval;
    // Step forward from the cache if it is closer than the nearest snapshot.
    if (!(c.pos <= pos && c.pos >= snapPos)) {
      c.state = cloneState(this.snapshots[snapIdx]);
      c.pos = snapPos;
    }
    while (c.pos < pos) {
      applyAction(c.state, this.log.actions[c.pos], this._warn);
      c.pos++;
    }
    return c.state;
  }
}

/** Per-seat totals from a state. */
export function totals(state, nSeats) {
  const territories = new Array(nSeats).fill(0);
  const armies = new Array(nSeats).fill(0);
  for (let t = 0; t < state.owner.length; t++) {
    const o = state.owner[t];
    if (o >= 0 && o < nSeats) { territories[o]++; armies[o] += state.armies[t]; }
  }
  // Armies aboard ships count, as in turn_end.
  cargoBySeat(state, nSeats).forEach((c, s) => { armies[s] += c; });
  return { territories, armies };
}

// ---------- human-readable text ----------

export function makeNamer(map, header, setup = null) {
  const nations = setup && Array.isArray(setup.nations) ? setup.nations : null;
  const terr = (t) => {
    if (t === null || t === undefined) return '?';
    const m = map ? (map._byId ? map._byId.get(t) : (map.territories || []).find((x) => x.id === t)) : null;
    return m ? m.name : `#${t}`;
  };
  const player = (p) => {
    if (p === null || p === undefined) return '?';
    if (nations && nations[p] && nations[p].name) return nations[p].name;
    const pl = header && Array.isArray(header.players) ? header.players.find((x) => x.seat === p) ?? header.players[p] : null;
    return pl && pl.name ? pl.name : `Seat ${p}`;
  };
  const sea = (z) => seaNameOf(map, z);
  // Garrison battles (`battles.garrison`): a garrison attack opens a battle in rounds.
  const garrisonBattles = !!(header && header.rules && header.rules.battles && header.rules.battles.garrison);
  return { terr, player, sea, garrisonBattles };
}

const VERBS = {
  place: 'places', trade_cards: 'trades cards', attack: 'attacks', blitz: 'blitzes', end_attack: 'ends attacks',
  occupy: 'occupies', fortify: 'fortifies', end_turn: 'ends turn',
  raise: 'raises', occupy_units: 'occupies', fortify_units: 'fortifies', reform: 'reforms',
  appease: 'appeases unrest', subsidy: 'pays a subsidy',
  offer: 'makes an offer', respond: 'answers an offer', break_treaty: 'breaks a treaty', march_through: 'marches through',
  counter: 'counters an offer', access_end: 'decides on an army whose access ended',
};

const DEALS = { peace: 'non-aggression', access: 'military access', trade: 'trade' };

/** Diplomacy round: "trade treaty for 5 rounds (+3 points)". */
function dealText(a) {
  return `${DEALS[a.deal] ?? a.deal ?? '?'} treaty for ${a.rounds ?? '?'} rounds${a.payment ? ` (+${a.payment} points)` : ''}`;
}

/** Unit types: a composition [infantry, cavalry, artillery] as "8i 2c 2a". */
export function kindsText(k) {
  if (!Array.isArray(k)) return '?';
  const parts = [[k[0], 'i'], [k[1], 'c'], [k[2], 'a']].filter(([n]) => Number(n) > 0).map(([n, l]) => `${n}${l}`);
  return parts.length ? parts.join(' ') : '0';
}

/** Text for an action object alone (no player/turn prefix), e.g. "blitz Redbank from Greyford". */
export function describeActionObject(a, namer) {
  if (!a || typeof a !== 'object') return '?';
  const { terr } = namer;
  switch (a.kind) {
    case 'place': return `place ${a.count ?? '?'} on ${terr(a.territory)}`;
    case 'trade_cards': return `trade cards${Array.isArray(a.cards) ? ` [${a.cards.join(', ')}]` : ''}`;
    case 'attack': return `attack ${terr(a.to)} from ${terr(a.from)}${a.dice ? ` (${a.dice} dice)` : ''}`;
    case 'blitz': return `blitz ${terr(a.to)} from ${terr(a.from)}`;
    case 'end_attack': return 'end attack';
    case 'occupy': return `occupy with ${a.count ?? '?'}`;
    case 'fortify': return `fortify ${a.count ?? '?'} from ${terr(a.from)} to ${terr(a.to)}`;
    case 'end_turn': return 'end turn';
    case 'raise': return `raise ${a.count ?? '?'} ${a.unit ?? '?'} on ${terr(a.territory)}`;
    case 'occupy_units': return `occupy with ${kindsText(a.units)}`;
    case 'fortify_units': return `fortify ${kindsText(a.units)} from ${terr(a.from)} to ${terr(a.to)}`;
    case 'reform': return 'reform';
    case 'appease': return `appease unrest (${a.amount ?? '?'})`;
    case 'subsidy': return `subsidy of ${a.amount ?? '?'} to ${namer.player(a.to)}`;
    case 'offer': return `offer ${namer.player(a.to)} a ${dealText(a)}`;
    case 'respond': return `${a.accept ? 'accept' : 'reject'} ${namer.player(a.from)}'s offer`;
    case 'break_treaty': return `break the treaties with ${namer.player(a.with)}`;
    case 'march_through': return `march army ${a.marshal ?? '?'} through ${terr(a.via)} to ${terr(a.to)}`;
    case 'counter': return `counter ${namer.player(a.from)}'s offer: a ${dealText(a)}`;
    case 'access_end': return `army ${a.marshal ?? '?'} ${a.stay ? 'stays regardless' : 'leaves'}`;
    default: return navalActionObjectText(a, namer) ?? String(a.kind ?? '?');
  }
}

/**
 * Full sentence for an action line, e.g.
 * "Turn 12 · greedy#0 blitzes Redbank from Greyford — lost 2, killed 3, conquered"
 */
export function describeAction(line, namer) {
  const { terr, player } = namer;
  const a = line.action || {};
  const who = player(line.player);
  const prefix = line.turn === 0 ? 'Setup' : `Turn ${line.turn ?? '?'}`;
  let body;
  const evs = line.events || [];
  switch (a.kind) {
    case 'place': body = `${who} places ${a.count ?? '?'} on ${terr(a.territory)}`; break;
    case 'trade_cards': {
      const tr = evs.find((e) => e.kind === 'cards_traded');
      body = `${who} trades cards${tr && tr.armies != null ? ` for ${tr.armies} armies` : ''}`;
      break;
    }
    case 'attack':
    case 'blitz':
      if (namer.garrisonBattles) body = `${who} attacks ${terr(a.to)} from ${terr(a.from)} with the garrison`;
      else if (a.kind === 'attack') body = `${who} attacks ${terr(a.to)} from ${terr(a.from)}${a.dice ? ` with ${a.dice} dice` : ''}`;
      else body = `${who} blitzes ${terr(a.to)} from ${terr(a.from)}`;
      break;
    case 'occupy': {
      const mv = evs.find((e) => e.kind === 'moved');
      body = `${who} moves ${a.count ?? '?'} into ${mv ? terr(mv.to) : 'conquered territory'}`;
      break;
    }
    case 'fortify': body = `${who} fortifies ${terr(a.to)} with ${a.count ?? '?'} from ${terr(a.from)}`; break;
    case 'raise': body = `${who} raises ${a.count ?? '?'} ${a.unit ?? '?'} on ${terr(a.territory)}`; break;
    case 'occupy_units': {
      const mv = evs.find((e) => e.kind === 'moved');
      body = `${who} moves ${kindsText(a.units)} into ${mv ? terr(mv.to) : 'conquered territory'}`;
      break;
    }
    case 'fortify_units': body = `${who} fortifies ${terr(a.to)} with ${kindsText(a.units)} from ${terr(a.from)}`; break;
    case 'reform': {
      const r = evs.find((e) => e.kind === 'reformed');
      const what = r && r.reform === 'defeat' ? 'reform after defeat' : r && r.reform === 'decay' ? 'reform against decay' : 'reform';
      body = r && r.failed
        ? `${who} tries a ${what} for ${r.cost} points, but it fails`
        : r && r.reform === 'defeat'
          ? `${who} makes its reform after defeat for ${r.cost} points: +${r.militia ?? 0} militia and more income`
          : `${who} reforms${r ? ` for ${r.cost} points` : ''}, ending its income penalty`;
      break;
    }
    case 'subsidy': body = `${who} pays a subsidy of ${a.amount ?? '?'} to ${player(a.to)}`; break;
    case 'offer': body = `${who} offers ${player(a.to)} a ${dealText(a)}`; break;
    case 'respond': {
      const e = evs.find((x) => x.kind === 'offer_answered');
      body = `${who} ${a.accept ? 'accepts' : 'rejects'} ${player(a.from)}'s ${e && e.counter ? 'counter' : 'offer'}${e && e.accepted ? ` (${DEALS[e.deal] ?? e.deal} until round ${e.until})` : ''}`;
      break;
    }
    case 'counter': body = `${who} counters ${player(a.from)}'s offer: a ${dealText(a)}`; break;
    case 'access_end': {
      const e = evs.find((x) => x.kind === 'stayed_regardless');
      const tot = (k) => (Array.isArray(k) ? k.reduce((x, y) => x + Number(y || 0), 0) : 0);
      body = a.stay && e
        ? `${who}'s army ${a.marshal ?? '?'} stays in ${terr(e.territory)} regardless, breaking with ${player(e.host)} (lost ${tot(e.attacker_losses)}, killed ${tot(e.defender_losses)})${e.won ? ` and takes ${terr(e.territory)}` : '; the army is destroyed'}`
        : `${who}'s army ${a.marshal ?? '?'} ${a.stay ? 'stays regardless' : 'respects the end of access and leaves'}`;
      break;
    }
    case 'break_treaty': {
      const e = evs.find((x) => x.kind === 'treaty_broken');
      body = `${who} breaks its treaties with ${player(a.with)}${e ? ` (unrest +${e.unrest}, now ${e.level})` : ''}`;
      break;
    }
    case 'march_through': body = `${who} marches army ${a.marshal ?? '?'} through ${terr(a.via)} to ${terr(a.to)}`; break;
    case 'appease': {
      const e = evs.find((x) => x.kind === 'appeased');
      body = `${who} pays ${a.amount ?? '?'} to calm domestic unrest${e ? ` (now ${e.level})` : ''}`;
      break;
    }
    default: body = describeNavalBody(line, namer) ?? `${who} ${VERBS[a.kind] ?? String(a.kind ?? 'does something')}`;
  }
  const naval = navalExtras(line, namer);
  const isNaval = NAVAL_ACTION_KINDS.has(a.kind);
  const extras = isNaval ? naval : [];
  for (const e of evs) {
    switch (e.kind) {
      case 'battle': extras.push(`lost ${e.attacker_losses ?? 0}, killed ${e.defender_losses ?? 0}`); break;
      case 'conquered': if (!['occupy', 'occupy_units'].includes(a.kind)) extras.push('conquered'); break;
      case 'eliminated': extras.push(`eliminated ${player(e.player)}`); break;
      case 'placed': if (e.source === 'card_bonus') extras.push(`+${e.count} card bonus on ${terr(e.territory)}`); break;
      case 'moved': if (a.kind === 'attack' || a.kind === 'blitz') extras.push(`moved ${e.count ?? '?'} in`); break;
      case 'card_drawn': extras.push('drew a card'); break;
      case 'unrest': extras.push(`unrest ${e.level ?? '?'} (+${e.rise ?? '?'}${e.leader ? ', income leader' : ''}${e.home ? ', home lost' : ''}${e.invaded ? ', invaders ashore' : ''}${e.passive ? ', idle against its rival' : ''})`); break;
      case 'uprising': extras.push(e.taken
        ? `uprising in ${terr(e.territory)}: ${player(e.rebels)} take it (garrison of ${e.losses ?? '?'} lost)`
        : `uprising in ${terr(e.territory)}: ${player(e.rebels)} kill ${e.losses ?? '?'} of the garrison`); break;
      case 'liberated': extras.push(`${player(e.rebels)} in ${terr(e.territory)} welcome ${player(e.player)}: ${e.joined ?? '?'} join, ${e.disbanded ?? '?'} go home`); break;
      case 'subsidy_received': extras.push(`subsidy of ${e.amount ?? '?'} received`); break;
      case 'reform_unlocked': extras.push(`reform after defeat unlocked (${e.reason === 'capital' ? 'capital lost' : 'army broken'})`); break;
      case 'revolt': extras.push(`revolt in ${terr(e.territory)}: ${player(e.rebels)} take it (garrison of ${e.lost ?? '?'} lost)`); break;
      case 'army_expelled': extras.push(Number.isInteger(e.to)
        ? `${player(e.player)}'s army ${e.marshal ?? '?'} leaves ${terr(e.from)} for ${terr(e.to)} (access over)`
        : `${player(e.player)}'s army ${e.marshal ?? '?'} in ${terr(e.from)} disbands (access over)`); break;
      case 'overstay': extras.push(`${player(e.player)} overstays in ${terr(e.territory)}: ${e.host_unrest ? `${player(e.host)}'s ` : ''}unrest +${e.unrest ?? 0} to ${e.level ?? '?'}${e.beta ? `, ${player(e.host)} less friendly` : ''}`); break;
      case 'offer_countered': extras.push(`${player(e.player)} counters: a ${dealText(e)}`); break;
      case 'access_lost': extras.push(`${player(e.player)}'s access to ${player(e.host)} ended: army ${e.marshal ?? '?'} in ${terr(e.territory)} must leave or stay`); break;
      case 'marshal_rookie': extras.push(`${e.name ?? 'a new marshal'} takes command for ${player(e.player)} (a rookie)`); break;
      case 'game_over': extras.push(`game over (${e.reason ?? '?'})`); break;
      default: break;
    }
  }
  if (!isNaval) extras.push(...naval);
  return `${prefix} · ${body}${extras.length ? ' — ' + extras.join(', ') : ''}`;
}

/** Coarse category used for filtering the action list. */
export function actionCategory(line) {
  const k = line.action && line.action.kind;
  if (k === 'place' || k === 'raise') return 'place';
  if (k === 'attack' || k === 'blitz') return 'attack';
  if (k === 'occupy' || k === 'occupy_units') return 'occupy';
  if (k === 'fortify' || k === 'fortify_units') return 'fortify';
  if (k === 'trade_cards') return 'cards';
  if (NAVAL_ACTION_KINDS.has(k)) return 'naval';
  return 'other'; // end_attack, end_turn, unknown
}

/** Territories involved in an action, for highlighting. */
export function involvedTerritories(line) {
  const a = line.action || {};
  const out = { from: null, to: null, placed: [], conquered: [] };
  // Naval: move_ship's `to` and build's `zone` are seas, not territories.
  if (Number.isInteger(a.from) && a.kind !== 'move_ship') out.from = a.from;
  if (Number.isInteger(a.to) && a.kind !== 'move_ship' && a.kind !== 'subsidy' && a.kind !== 'offer') out.to = a.to;
  if ((a.kind === 'place' || a.kind === 'raise') && Number.isInteger(a.territory)) out.placed.push(a.territory);
  for (const e of line.events || []) {
    if (e.kind === 'placed' && Number.isInteger(e.territory) && !out.placed.includes(e.territory)) out.placed.push(e.territory);
    if ((e.kind === 'conquered' || (e.kind === 'landed' && e.conquered)) && Number.isInteger(e.to)) out.conquered.push(e.to);
    if ((e.kind === 'revolt' || (e.kind === 'uprising' && e.taken) || e.kind === 'liberated') && Number.isInteger(e.territory)) out.conquered.push(e.territory);
    if (e.kind === 'moved' && out.from === null) { out.from = e.from; out.to = e.to; }
  }
  return out;
}

/** Index map from territory id to territory object (ids need not equal array indices). */
export function indexMap(map) {
  map._byId = new Map((map.territories || []).map((t) => [t.id, t]));
  map._regionById = new Map((map.regions || []).map((r) => [r.id, r]));
  map._seaById = new Map((map.seas || []).map((z) => [z.id, z]));
  return map;
}
