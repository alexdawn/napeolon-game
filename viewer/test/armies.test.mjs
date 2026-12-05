// Marshal ruleset: army state, positions vs turn_end snapshots, trail marches, text.
// Run: node --test viewer/test/
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { parseLog, Replay, initialState, applyAction, indexMap, makeNamer } from '../js/log.js';
import { buildTrail, markLabel, summarizeTurn } from '../js/trail.js';
import { armiesByTerritory, armyBadgeText, armyLine, syncMarshals, trainOf } from '../js/armies.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const quiet = { onWarn: () => {} };
const log = parseLog(readFileSync(resolve(ROOT, 'viewer/samples/marshals-twin-seas-s3.jsonl'), 'utf8'), quiet);
const map = indexMap(JSON.parse(readFileSync(resolve(ROOT, 'maps/twin-seas.json'), 'utf8')));

test('marshal sample parses without warnings and replays without warnings', () => {
  assert.deepEqual(log.warnings, []);
  assert.ok(log.setup.marshals.length === 12);
  const r = new Replay(log, quiet);
  assert.deepEqual(r.warnings, []);
});

test('army positions from events match every turn_end snapshot; totals match', () => {
  const s = initialState(log);
  let checked = 0;
  for (const a of log.actions) {
    // Apply events without the turn_end resync, compare, then resync.
    applyAction(s, { ...a, _turnEnd: null });
    const te = a._turnEnd;
    if (!te) continue;
    for (const m of te.marshals) {
      assert.equal(s.marshals.get(m.id).territory, m.territory, `marshal ${m.id} at turn ${te.turn}`);
      if (m.territory != null) assert.equal(s.owner[m.territory], m.owner);
    }
    const perSeat = new Array(te.armies.length).fill(0);
    s.owner.forEach((o, t) => { if (o >= 0) perSeat[o] += s.armies[t]; });
    assert.deepEqual(perSeat, te.armies, `totals at turn ${te.turn}`);
    syncMarshals(s, te.marshals);
    for (const [t, list] of armiesByTerritory(s)) {
      assert.ok(list.reduce((n, m) => n + m.units, 0) <= s.armies[t], 'army units within the territory total');
    }
    checked++;
  }
  assert.ok(checked > 10);
});

test('marches are drawn as trail arrows and summarised', () => {
  const marches = [];
  let summary = '';
  const namer = makeNamer(map, log.header);
  for (let i = 0; i < log.actions.length; i++) {
    const marks = buildTrail(log.actions, { turnStart: i, from: i, to: i + 1, current: i });
    for (const m of marks) if (m.type === 'march') marches.push(m);
    if (log.actions[i].action.kind === 'march_army') summary ||= summarizeTurn(log.actions, i, i + 1, namer);
  }
  assert.ok(marches.length > 0);
  assert.match(markLabel(marches[0]), /^⚔→\d+$/);
  assert.match(summary, /march/);
});

test('badge and tooltip text', () => {
  const a = { id: 3, owner: 1, territory: 5, units: 12, movement: 2, supply: 1, wins: 2, pending: 1 };
  const b = { ...a, id: 4, units: 5 };
  assert.equal(armyBadgeText([a, b]), '⚔12+5');
  assert.equal(trainOf(a, log.header), 6);
  assert.equal(armyLine(a, 6), 'Army 3: 12 units · movement 2 · supply 1 (train +6) · 2 wins · 1 level to spend');
});

// Unit types (step 4): army compositions follow army_moved/army_losses and match turn_end.
test('unit-type sample: army compositions match snapshots and badges show them', async () => {
  const { armyBadgeText: badge, armyComposition } = await import('../js/armies.js');
  const { describeActionObject } = await import('../js/log.js');
  const ulog = parseLog(readFileSync(resolve(ROOT, 'viewer/samples/units-twin-seas-s5.jsonl'), 'utf8'), quiet);
  assert.deepEqual(ulog.warnings, []);
  const r = new Replay(ulog, quiet);
  assert.deepEqual(r.warnings, []);
  const s = initialState(ulog);
  let typed = 0;
  for (const a of ulog.actions) {
    applyAction(s, { ...a, _turnEnd: null });
    // An army's composition after a typed army_moved is the event's.
    const moves = (a.events || []).filter((e) => e.kind === 'army_moved' && Array.isArray(e.units));
    const last = new Map(moves.map((e) => [e.marshal, e]));
    for (const [id, e] of last) {
      const m = s.marshals.get(id);
      if (m.territory === e.to) assert.deepEqual([m.cavalry, m.artillery], [e.units[1], e.units[2]]);
    }
    const te = a._turnEnd;
    if (!te) continue;
    syncMarshals(s, te.marshals);
    for (const list of armiesByTerritory(s).values()) if (list.some((m) => armyComposition(m))) typed++;
  }
  assert.ok(typed > 0, 'some armies have cavalry or artillery');
  assert.match(badge([{ units: 12, cavalry: 2, artillery: 2 }]), /^⚔12: 8i 2c 2a$/);
  assert.equal(badge([{ units: 12 }, { units: 5 }]), '⚔12+5');
  assert.equal(badge([{ units: 12, artillery: 3 }, { units: 5 }]), '⚔12: 9i 3a + 5');
  const namer = makeNamer(map, ulog.header);
  assert.match(describeActionObject({ kind: 'raise', territory: 0, unit: 'artillery', count: 3 }, namer), /^raise 3 artillery on /);
  assert.match(describeActionObject({ kind: 'fortify_units', from: 0, to: 1, units: [1, 2, 0] }, namer), /^fortify 1i 2c from /);
});

test('rules round 3 events: staying regardless, host unrest, rookies, victories without a level', () => {
  const s = {
    owner: Int32Array.from([0, 1, 1]), armies: Int32Array.from([3, 9, 4]), alive: [true, true], cards: [0, 0], unrest: [0, 0],
    marshals: new Map([[5, { id: 5, owner: 0, territory: 1, units: 6, cavalry: 1, artillery: 0, movement: 2, supply: 1, wins: 3, pending: 0 }]]),
  };
  applyAction(s, { action: { kind: 'access_end', marshal: 5, stay: true }, events: [
    { kind: 'treaty_broken', player: 0, with: 1, kinds: [], unrest: 3, level: 3 },
    { kind: 'stayed_regardless', player: 0, host: 1, marshal: 5, territory: 1, attacker_losses: [2, 0, 0], defender_losses: [3, 0, 0], won: true },
  ], _turnEnd: null });
  assert.equal(s.owner[1], 0);
  assert.equal(s.armies[1], 4);
  assert.equal(s.marshals.get(5).units, 4);
  applyAction(s, { action: { kind: 'end_turn' }, events: [
    { kind: 'overstay', player: 0, host: 1, marshal: 5, territory: 2, unrest: 1, level: 2, host_unrest: true },
    { kind: 'marshal_victory', player: 0, marshal: 5, no_level: true },
    { kind: 'marshal_rookie', player: 0, marshal: 5, name: 'Ney' },
  ], _turnEnd: null });
  assert.equal(s.unrest[1], 2);
  assert.equal(s.unrest[0], 3);
  const m = s.marshals.get(5);
  assert.deepEqual([m.movement, m.supply, m.wins, m.pending, m.name], [1, 0, 0, 0, 'Ney']);
});
