// Naval games (log format v2): ship state, totals vs turn_end, text, trail marks.
// Run: node --test viewer/test/
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import {
  parseLog, Replay, initialState, applyAction, cloneState, totals, seatCount,
  describeAction, describeActionObject, actionCategory, makeNamer, indexMap, involvedTerritories,
} from '../js/log.js';
import { buildTrail, markLabel, summarizeTurn } from '../js/trail.js';
import { shipsByZone, shipBadgeText, shipLine, cargoBySeat, shipCountsBySeat, hasSeas, annotateNaval } from '../js/naval.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const map = indexMap(JSON.parse(readFileSync(resolve(ROOT, 'maps/twin-seas-naval.json'), 'utf8')));
const quiet = { onWarn: () => {} };
const SAMPLES = readdirSync(resolve(ROOT, 'viewer/samples')).filter((f) => f.startsWith('naval-') && f.endsWith('.jsonl')).sort();
// Each sample is checked against its own map (from the header's map_file).
const logs = SAMPLES.map((f) => {
  const log = parseLog(readFileSync(resolve(ROOT, 'viewer/samples', f), 'utf8'), quiet);
  const smap = indexMap(JSON.parse(readFileSync(resolve(ROOT, log.header.map_file), 'utf8')));
  return { name: f, log, smap };
});
const namer = makeNamer(map, logs[0]?.log.header);
const NAVAL_EVENTS = ['ship_built', 'loaded', 'ship_moved', 'naval_battle', 'ship_sunk', 'unloaded', 'landed'];

test('naval samples exist, are version 2 and parse without warnings', () => {
  assert.ok(SAMPLES.length >= 2, `naval samples: ${SAMPLES.join(', ')}`);
  assert.ok(hasSeas(map));
  for (const { name, log } of logs) {
    assert.equal(log.header.version, 2, name);
    assert.equal(log.header.ruleset, 'naval', name);
    assert.deepEqual(log.warnings, [], name);
    assert.ok(log.result, name);
  }
});

test('samples together cover every naval event and action kind', () => {
  const kinds = new Set(), acts = new Set();
  for (const { log } of logs) for (const a of log.actions) { acts.add(a.action.kind); for (const e of a.events) kinds.add(e.kind); }
  for (const k of NAVAL_EVENTS) assert.ok(kinds.has(k), `event ${k}`);
  for (const k of ['build', 'load', 'move_ship', 'unload']) assert.ok(acts.has(k), `action ${k}`);
});

// Same checks as crates/arena/tests/arena.rs replay_and_check, against the viewer's state.
test('replay tracks ships as the arena reference replay does', () => {
  for (const { name, log } of logs) {
    const s = initialState(log);
    for (const a of log.actions) {
      for (const ev of a.events) {
        const sh = s.ships.get(ev.ship);
        const where = `${name} seq ${a.seq} ${ev.kind}`;
        switch (ev.kind) {
          case 'ship_built': assert.equal(sh, undefined, where); break;
          case 'ship_moved': assert.deepEqual([sh.owner, sh.zone], [ev.player, ev.from], where); break;
          case 'ship_sunk': assert.deepEqual([sh.owner, sh.zone, sh.cargo], [ev.owner, ev.zone, ev.cargo], where); break;
          case 'loaded': assert.equal(sh.kind, 'transport', where); assert.equal(s.owner[ev.from], ev.player, where); break;
          case 'unloaded': assert.equal(sh.cargo, ev.count, where); assert.equal(s.owner[ev.to], ev.player, where); break;
          case 'landed':
            assert.equal(sh.cargo, ev.count, where);
            assert.equal(s.owner[ev.to], ev.previous_owner, where);
            if (ev.conquered) assert.equal(s.armies[ev.to] - ev.defender_losses, 0, where);
            break;
          default: break;
        }
        applyAction(s, { events: [ev] });
        if (ev.kind === 'ship_built') assert.deepEqual(s.ships.get(ev.ship), { id: ev.ship, owner: ev.player, kind: ev.ship_kind, zone: ev.zone, cargo: 0 });
        if (ev.kind === 'landed' && ev.conquered) {
          assert.equal(s.owner[ev.to], ev.player);
          assert.equal(s.armies[ev.to], ev.count - ev.attacker_losses);
        }
        if (ev.kind === 'ship_sunk') assert.ok(!s.ships.has(ev.ship));
      }
      for (let t = 0; t < s.armies.length; t++) assert.ok(s.armies[t] >= 0, `${name} seq ${a.seq}: armies[${t}] < 0`);
      for (const sh of s.ships.values()) {
        assert.ok(sh.cargo >= 0 && sh.cargo <= 2, `${name} seq ${a.seq}: cargo`);
        if (sh.kind === 'fleet') assert.equal(sh.cargo, 0);
        assert.ok(s.alive[sh.owner], `${name} seq ${a.seq}: ships of an eliminated player are removed`);
      }
    }
  }
});

test('totals (cargo counted as armies) match every turn_end line', () => {
  for (const { name, log } of logs) {
    const n = seatCount(log);
    const replay = new Replay(log, { interval: 23, ...quiet });
    let withCargo = 0;
    for (const te of log.turnEnds) {
      const s = replay.stateAt(te._afterIndex);
      const tot = totals(s, n);
      assert.deepEqual(tot.territories, te.territories, `${name} turn ${te.turn}: territories`);
      assert.deepEqual(tot.armies, te.armies, `${name} turn ${te.turn}: armies`);
      assert.deepEqual(s.alive, te.alive, `${name} turn ${te.turn}: alive`);
      assert.deepEqual(s.cards, te.cards, `${name} turn ${te.turn}: cards`);
      if (cargoBySeat(s, n).some((c) => c > 0)) withCargo++;
    }
    assert.ok(withCargo > 0, `${name}: some turn ends with armies at sea`);
  }
});

test('snapshot random access equals sequential replay, ships included', () => {
  const { log } = logs[0];
  const replay = new Replay(log, { interval: 16, ...quiet });
  const s = initialState(log);
  const seq = [cloneState(s)];
  for (const a of log.actions) { applyAction(s, a); seq.push(cloneState(s)); }
  const ships = (st) => [...st.ships.values()].sort((a, b) => a.id - b.id);
  let x = 7;
  const positions = [replay.length, 0, 5, replay.length - 1];
  for (let i = 0; i < 200; i++) { x = (x * 1103515245 + 12345) % 2147483648; positions.push(x % (replay.length + 1)); }
  for (const p of positions) {
    const st = replay.stateAt(p);
    assert.deepEqual(Array.from(st.armies), Array.from(seq[p].armies), `armies at ${p}`);
    assert.deepEqual(ships(st), ships(seq[p]), `ships at ${p}`);
  }
  // Snapshots are independent copies.
  replay.stateAt(replay.length);
  assert.notEqual(replay.snapshots[0].ships, replay._cache.state.ships);
});

test('parse-time annotation gives ship kinds and zones', () => {
  for (const { log, smap } of logs) {
    for (const a of log.actions) {
      if (Number.isInteger(a.action.ship)) assert.ok(['fleet', 'transport'].includes(a._shipKind), `seq ${a.seq}`);
      for (const e of a.events) {
        if (['loaded', 'unloaded', 'landed'].includes(e.kind)) {
          assert.ok(Number.isInteger(e._zone), `seq ${a.seq} ${e.kind} zone`);
          assert.ok(smap.coasts.some(([t, z]) => z === e._zone && t === (e.from ?? e.to)), `seq ${a.seq}: ${e.kind} across a coast`);
        }
        if (e.kind === 'ship_sunk') assert.ok(e._shipKind, `seq ${a.seq} sunk kind`);
      }
    }
  }
});

test('naval actions read well in the action log', () => {
  const seen = new Map();
  for (const { log, smap } of logs) {
    const nm = makeNamer(smap, log.header);
    for (const a of log.actions) {
      const t = describeAction(a, nm);
      assert.ok(!/undefined|\?|Sea \d|#\d+ ·|NaN/.test(t.replace(/(ship|transport|fleet) #\d+/g, '')), t);
      for (const e of a.events) if (NAVAL_EVENTS.includes(e.kind) && !seen.has(e.kind)) seen.set(e.kind, t);
      if (['build', 'load', 'move_ship', 'unload'].includes(a.action.kind)) {
        assert.equal(actionCategory(a), 'naval');
        assert.ok(!describeActionObject(a.action, nm).includes(a.action.kind === 'move_ship' ? 'move_ship' : '§'));
      }
      const inv = involvedTerritories(a);
      if (a.action.kind === 'move_ship') assert.equal(inv.to, null);
    }
  }
  assert.match(seen.get('ship_built'), /builds a (fleet|transport) .* in [A-Z][a-z]+ [A-Z]/);
  assert.match(seen.get('loaded'), /loads \d+ arm(y|ies) from .+ onto transport #\d+ in /);
  assert.match(seen.get('ship_moved'), /sails (fleet|transport) #\d+ from .+ to /);
  assert.match(seen.get('naval_battle'), /sea battle in .+ vs .+: lost \d+ fleets?, sank \d+ fleets?/);
  assert.match(seen.get('ship_sunk'), /(sank .+'s|lost own|removed) .*\d+ (fleet|transport|ship)s?|sea battle/);
  assert.match(seen.get('unloaded'), /unloads \d+ arm(y|ies) onto .+ from transport #\d+/);
  assert.match(seen.get('landed'), /lands \d+ arm(y|ies) on .+ from transport #\d+ in .+ — (lost \d+, killed \d+, conquered|repelled)/);
  assert.equal(describeActionObject({ kind: 'build', zone: 2, ship_kind: 'fleet' }, namer), 'build fleet in Southern Sea');
  assert.equal(describeActionObject({ kind: 'move_ship', ship: 4, to: 5 }, namer), 'sail ship #4 to Northern Gulf');
});

// --- hand-built naval turn for the trail ---
let seq = 0;
const act = (player, action, events) => ({ type: 'action', seq: seq++, turn: 9, round: 3, player, phase: 'attack', action, events });
function handTurn() {
  const lines = [
    act(0, { kind: 'build', zone: 1, ship_kind: 'transport' }, [{ kind: 'ship_built', player: 0, ship: 0, ship_kind: 'transport', zone: 1 }]),
    act(0, { kind: 'build', zone: 1, ship_kind: 'fleet' }, [
      { kind: 'ship_built', player: 0, ship: 1, ship_kind: 'fleet', zone: 1 },
      { kind: 'ship_sunk', ship: 9, owner: 1, zone: 1, cargo: 2 },
    ]),
    act(0, { kind: 'load', ship: 0, from: 14, count: 2 }, [{ kind: 'loaded', player: 0, ship: 0, from: 14, count: 2 }]),
    act(0, { kind: 'move_ship', ship: 0, to: 2 }, [{ kind: 'ship_moved', player: 0, ship: 0, from: 1, to: 2 }]),
    act(0, { kind: 'move_ship', ship: 1, to: 2 }, [
      { kind: 'ship_moved', player: 0, ship: 1, from: 1, to: 2 },
      { kind: 'naval_battle', zone: 2, attacker: 0, defender: 2, attacker_losses: 0, defender_losses: 1, rounds: 2 },
      { kind: 'ship_sunk', ship: 7, owner: 2, zone: 2, cargo: 0 },
    ]),
    act(0, { kind: 'unload', ship: 0, to: 13 }, [{ kind: 'landed', player: 0, ship: 0, to: 13, count: 2, attacker_losses: 1, defender_losses: 1, rolls: 2, conquered: true, previous_owner: 2 }]),
  ];
  const index = new Map([[9, { kind: 'transport', owner: 1, zone: 1, cargo: 2 }], [7, { kind: 'fleet', owner: 2, zone: 2, cargo: 0 }]]);
  for (const l of lines) annotateNaval(l, index);
  return lines;
}

test('trail: naval marks with sea endpoints, labels and summary', () => {
  const acts = handTurn();
  const marks = buildTrail(acts, { turnStart: 0, from: 0, to: acts.length, current: acts.length - 1 });
  const by = (k) => marks.find((m) => m.key === k);
  const build = by('build:1');
  assert.deepEqual([build.type, build.zone, build.transports, build.fleets, build.sunk], ['build', 1, 1, 1, 1]);
  assert.equal(markLabel(build), '+⚓1 ⛵1 ✗1');
  const load = by('load:14>1');
  assert.deepEqual([load.from, load.to, load.toSea, load.fromSea, load.total], [14, 1, true, undefined, 2]);
  const sail = by('sail:1>2');
  assert.deepEqual([sail.fromSea, sail.toSea, sail.fleets, sail.transports, sail.steps], [true, true, 1, 1, [4, 5]]);
  assert.equal(markLabel(sail), '⚓1 ⛵1');
  const battle = by('sea_battle:2');
  assert.deepEqual([battle.zone, battle.battles, battle.attackerLosses, battle.defenderLosses, battle.sunk], [2, 1, 0, 1, 1]);
  assert.equal(markLabel(battle), '⚔ 0:1');
  const land = by('landing:2>13');
  assert.deepEqual([land.fromSea, land.to, land.outcome, land.moved, land.state], [true, 13, 'conquered', 1, 'current']);
  assert.equal(markLabel(land), '✓ →1');
  // Different endpoint kinds never share a slot key.
  assert.ok(marks.every((m) => Number.isInteger(m.slot)));
  const sum = summarizeTurn(acts, 0, acts.length, namer);
  assert.match(sum, /built 1 fleet, 1 transport; loaded 2; 2 ship moves; 1 sea battle; 2 ships sunk; 1 landing \(1 won\)/);
});

test('trail: repelled landing and friendly unload', () => {
  const lines = [
    act(1, { kind: 'unload', ship: 3, to: 21 }, [{ kind: 'landed', player: 1, ship: 3, to: 21, count: 2, attacker_losses: 2, defender_losses: 0, rolls: 1, conquered: false, previous_owner: 3 }]),
    act(1, { kind: 'unload', ship: 4, to: 24 }, [{ kind: 'unloaded', player: 1, ship: 4, to: 24, count: 2 }]),
  ];
  const index = new Map([[3, { kind: 'transport', owner: 1, zone: 4, cargo: 2 }], [4, { kind: 'transport', owner: 1, zone: 3, cargo: 2 }]]);
  for (const l of lines) annotateNaval(l, index);
  const marks = buildTrail(lines, { turnStart: 0, from: 0, to: 2, current: 1 });
  const land = marks.find((m) => m.type === 'landing');
  assert.deepEqual([land.from, land.to, land.outcome], [4, 21, 'repelled']);
  const un = marks.find((m) => m.type === 'unload');
  assert.deepEqual([un.from, un.fromSea, un.to, un.total], [3, true, 24, 2]);
  assert.equal(markLabel(un), '→2');
  assert.match(describeAction(lines[0], namer), /lands 2 armies on Sandreach .* in Eastern Sound — repelled: lost 2, killed 0/);
});

test('ship grouping, badges and per-seat counts', () => {
  const s = { owner: new Int32Array(3), armies: new Int32Array(3), ships: new Map([
    [1, { id: 1, owner: 2, kind: 'transport', zone: 0, cargo: 2 }],
    [2, { id: 2, owner: 0, kind: 'fleet', zone: 0, cargo: 0 }],
    [3, { id: 3, owner: 2, kind: 'fleet', zone: 0, cargo: 0 }],
    [4, { id: 4, owner: 2, kind: 'transport', zone: 0, cargo: 1 }],
    [5, { id: 5, owner: 0, kind: 'transport', zone: 3, cargo: 0 }],
  ]) };
  const z = shipsByZone(s);
  assert.deepEqual(z.get(0).map((g) => g.owner), [0, 2]);
  const g2 = z.get(0)[1];
  assert.deepEqual([g2.fleets, g2.transports, g2.cargo, g2.ships.map((x) => x.id)], [1, 2, 3, [3, 1, 4]]);
  assert.equal(shipBadgeText(g2), '⚓1 ⛵2(3)');
  assert.equal(shipBadgeText(z.get(3)[0]), '⛵1');
  assert.equal(shipLine(s.ships.get(1)), '⛵ transport #1, 2 armies aboard');
  assert.equal(shipLine(s.ships.get(5)), '⛵ transport #5, empty');
  assert.equal(shipLine(s.ships.get(2)), '⚓ fleet #2');
  assert.deepEqual(cargoBySeat(s, 3), [0, 0, 3]);
  assert.deepEqual(shipCountsBySeat(s, 3), { fleets: [1, 0, 1], transports: [1, 0, 2] });
});

test('unknown ships warn once and do not throw', () => {
  const log = parseLog([
    JSON.stringify({ type: 'header', version: 2, ruleset: 'naval', players: [{ seat: 0 }, { seat: 1 }] }),
    JSON.stringify({ type: 'setup', owner: [0, 1], armies: [3, 3] }),
    JSON.stringify({ type: 'action', seq: 0, turn: 1, player: 0, action: { kind: 'load', ship: 5, from: 0, count: 2 }, events: [{ kind: 'loaded', player: 0, ship: 5, from: 0, count: 2 }] }),
    JSON.stringify({ type: 'action', seq: 1, turn: 1, player: 0, action: { kind: 'move_ship', ship: 5, to: 1 }, events: [{ kind: 'ship_moved', player: 0, ship: 5, from: 0, to: 1 }] }),
  ].join('\n'), quiet);
  assert.deepEqual(log.warnings, []);
  const w = [];
  const r = new Replay(log, { onWarn: (m) => w.push(m) });
  assert.equal(r.finalState.armies[0], 1);
  assert.equal(w.length, 2);
  assert.ok(w.every((m) => /unknown ship 5/.test(m)));
});

test('every naval event has a sentence for the decision panel', async () => {
  const { navalEventText } = await import('../js/naval.js');
  for (const { log, smap } of logs) {
    const nm = makeNamer(smap, log.header);
    for (const a of log.actions) for (const e of a.events) {
      if (!NAVAL_EVENTS.includes(e.kind)) { assert.equal(navalEventText(e, nm), null); continue; }
      const t = navalEventText(e, nm);
      assert.ok(t && !/undefined|NaN|Sea \d/.test(t), t);
    }
  }
});
