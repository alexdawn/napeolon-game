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
