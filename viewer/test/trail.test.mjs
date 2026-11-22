// Run: node --test viewer/test/     (LOG=... to check another log)
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { parseLog, makeNamer, indexMap } from '../js/log.js';
import { turnGroups, buildTrail, formatSteps, stepsLabel, markLabel, summarizeTurn } from '../js/trail.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const LOG_PATH = process.env.LOG ? resolve(process.env.LOG) : resolve(ROOT, 'viewer/samples/sample-game.jsonl');
const MAP_PATH = process.env.MAP ? resolve(process.env.MAP) : resolve(ROOT, 'maps/twin-seas.json');
const log = parseLog(readFileSync(LOG_PATH, 'utf8'), { onWarn: () => {} });
const map = indexMap(JSON.parse(readFileSync(MAP_PATH, 'utf8')));
const namer = makeNamer(map, log.header);

// --- tiny helpers to hand-build actions ---
let seq = 0;
const act = (turn, player, action, events) => ({ type: 'action', seq: seq++, turn, round: 1, player, phase: 'x', action, events });
const place = (turn, p, t, n) => act(turn, p, { kind: 'place', territory: t, count: n }, [{ kind: 'placed', player: p, territory: t, count: n, source: 'pool' }]);
const battle = (f, t, al, dl) => ({ kind: 'battle', from: f, to: t, attacker_losses: al, defender_losses: dl, rolls: 1 });

test('formatSteps compresses runs', () => {
  assert.equal(formatSteps([1]), '1');
  assert.equal(formatSteps([1, 2]), '1, 2');
  assert.equal(formatSteps([1, 2, 3, 5, 7, 8, 9]), '1–3, 5, 7–9');
  assert.equal(formatSteps([]), '');
  assert.equal(stepsLabel([1, 3]), '1, 3');
  assert.equal(stepsLabel([2, 4, 5, 12, 15, 17, 19]), '2…19');
  assert.equal(stepsLabel([10, 11, 12, 13]), '10–13');
});

test('soft fade keeps finished-turn steps visible', () => {
  const acts = [place(2, 0, 1, 1), place(2, 0, 2, 1), place(2, 0, 3, 1)];
  const soft = buildTrail(acts, { turnStart: 0, from: 0, to: 3, current: 2, fade: 'soft' });
  assert.ok(soft.every((m) => m.emphasis >= 0.6));
});

test('turnGroups: setup is one group, then one group per turn with a single player', () => {
  const g = turnGroups(log.actions);
  assert.equal(g.starts[0], 0);
  for (let k = 0; k < g.starts.length; k++) {
    const [s, e] = g.range(k);
    assert.ok(e > s);
    const turns = new Set(log.actions.slice(s, e).map((a) => a.turn));
    assert.equal(turns.size, 1, `group ${k} spans one turn`);
    if (log.actions[s].turn !== 0) assert.equal(new Set(log.actions.slice(s, e).map((a) => a.player)).size, 1);
    for (let i = s; i < e; i++) assert.equal(g.groupOf[i], k);
  }
  assert.equal(g.range(g.starts.length - 1)[1], log.actions.length);
});

test('placements on one territory combine into one mark', () => {
  const acts = [place(5, 0, 3, 3), place(5, 0, 4, 1), place(5, 0, 3, 2)];
  const marks = buildTrail(acts, { turnStart: 0, from: 0, to: 3, current: 2 });
  const m3 = marks.find((m) => m.territory === 3);
  assert.equal(m3.total, 5);
  assert.deepEqual(m3.steps, [1, 3]);
  assert.equal(markLabel(m3), '+5');
  assert.equal(m3.state, 'current');
  const m4 = marks.find((m) => m.territory === 4);
  assert.equal(m4.state, 'past');
  assert.ok(m4.emphasis < 1 && m4.emphasis > 0);
});

test('repeated attacks on one target become one arrow with outcome and occupation merged', () => {
  const acts = [
    act(7, 1, { kind: 'attack', from: 1, to: 2, dice: 3 }, [battle(1, 2, 1, 1)]),
    act(7, 1, { kind: 'attack', from: 1, to: 2, dice: 3 }, [battle(1, 2, 2, 0)]),
    act(7, 1, { kind: 'attack', from: 1, to: 2, dice: 3 }, [battle(1, 2, 0, 2), { kind: 'conquered', player: 1, from: 1, to: 2, previous_owner: 0 }]),
    act(7, 1, { kind: 'occupy', count: 4 }, [{ kind: 'moved', player: 1, from: 1, to: 2, count: 4 }]),
    act(7, 1, { kind: 'attack', from: 5, to: 6, dice: 2 }, [battle(5, 6, 0, 1)]),
    act(7, 1, { kind: 'blitz', from: 6, to: 5 }, [battle(6, 5, 3, 1)]),
    act(7, 1, { kind: 'fortify', from: 1, to: 2, count: 2 }, [{ kind: 'moved', player: 1, from: 1, to: 2, count: 2 }]),
  ];
  const marks = buildTrail(acts, { turnStart: 0, from: 0, to: acts.length, current: 4 });
  const a12 = marks.find((m) => m.type === 'attack' && m.from === 1);
  assert.equal(a12.count, 3);
  assert.equal(a12.outcome, 'conquered');
  assert.equal(a12.moved, 4);
  assert.deepEqual(a12.steps, [1, 2, 3, 4]);
  assert.equal(a12.attackerLosses, 3);
  assert.equal(a12.defenderLosses, 3);
  assert.equal(markLabel(a12), '×3 ✓ →4');
  assert.equal(a12.state, 'past');
  const a56 = marks.find((m) => m.type === 'attack' && m.from === 5);
  assert.equal(a56.outcome, 'partial');
  assert.equal(a56.state, 'current');
  const a65 = marks.find((m) => m.type === 'attack' && m.from === 6);
  assert.equal(a65.outcome, 'repelled');
  assert.equal(a65.state, 'future');
  const f = marks.find((m) => m.type === 'fortify');
  assert.equal(f.total, 2);
  assert.equal(f.slot, 1, 'fortify on the same pair as the attack is offset');
  assert.equal(a12.slot, 0);
  assert.equal(a65.slot, 0, 'reverse direction is offset by curving the other way');
});

test('forced move inside a blitz merges into the attack arrow', () => {
  const acts = [act(3, 0, { kind: 'blitz', from: 8, to: 9 }, [battle(8, 9, 1, 2), { kind: 'conquered', player: 0, from: 8, to: 9, previous_owner: 2 }, { kind: 'moved', player: 0, from: 8, to: 9, count: 1 }])];
  const [m] = buildTrail(acts, { turnStart: 0, from: 0, to: 1, current: 0 });
  assert.equal(m.type, 'attack');
  assert.equal(m.moved, 1);
  assert.equal(m.outcome, 'conquered');
});

test('emphasis: current strongest, older fainter, monotone with recency', () => {
  const acts = [place(2, 0, 1, 1), place(2, 0, 2, 1), place(2, 0, 3, 1), place(2, 0, 4, 1)];
  const marks = buildTrail(acts, { turnStart: 0, from: 0, to: 4, current: 3 });
  const e = [1, 2, 3, 4].map((t) => marks.find((m) => m.territory === t).emphasis);
  assert.equal(e[3], 1);
  assert.ok(e[0] < e[1] && e[1] < e[2] && e[2] < e[3], e.join());
});

test('whole-turn trails on the log are consistent with the events', () => {
  const g = turnGroups(log.actions);
  for (let k = 0; k < g.starts.length; k++) {
    const [s, e] = g.range(k);
    const marks = buildTrail(log.actions, { turnStart: s, from: s, to: e, current: e - 1 });
    let placed = 0, attacks = 0, conquests = 0;
    for (let i = s; i < e; i++) {
      const a = log.actions[i];
      if (a.action.kind === 'attack' || a.action.kind === 'blitz') attacks++;
      for (const ev of a.events) {
        if (ev.kind === 'placed') placed += ev.count;
        if (ev.kind === 'conquered') conquests++;
      }
    }
    const sum = (type, f) => marks.filter((m) => m.type === type).reduce((x, m) => x + f(m), 0);
    assert.equal(sum('place', (m) => m.total), placed, `turn group ${k}: placements`);
    assert.equal(sum('attack', (m) => m.count), attacks, `turn group ${k}: attacks`);
    assert.equal(sum('attack', (m) => (m.conquered ? 1 : 0)), conquests, `turn group ${k}: conquests`);
    for (const m of marks) {
      assert.ok(m.steps.every((n) => n >= 1 && n <= e - s));
      assert.ok(m.emphasis > 0 && m.emphasis <= 1);
      assert.notEqual(m.state, 'future'); // current is the last action
    }
    // Every action with a placed/attack/moved effect appears in some mark.
    const covered = new Set(marks.flatMap((m) => m.idxs));
    for (let i = s; i < e; i++) {
      const a = log.actions[i];
      const mapped = ['attack', 'blitz'].includes(a.action.kind) || a.events.some((ev) => ev.kind === 'placed' || ev.kind === 'moved');
      if (mapped) assert.ok(covered.has(i), `action ${i} drawn`);
    }
    assert.ok(summarizeTurn(log.actions, s, e, namer).length > 0);
  }
});

test('summarizeTurn reads naturally', () => {
  const acts = [
    place(9, 0, 4, 3), place(9, 0, 5, 2),
    act(9, 0, { kind: 'blitz', from: 5, to: 7 }, [battle(5, 7, 2, 3), { kind: 'conquered', player: 0, from: 5, to: 7, previous_owner: 1 }]),
    act(9, 0, { kind: 'occupy', count: 2 }, [{ kind: 'moved', player: 0, from: 5, to: 7, count: 2 }]),
    act(9, 0, { kind: 'end_attack' }, []),
    act(9, 0, { kind: 'fortify', from: 8, to: 12, count: 6 }, [{ kind: 'moved', player: 0, from: 8, to: 12, count: 6 }]),
  ];
  // Uses the twin-seas names whatever LOG/MAP point at.
  const twin = makeNamer(indexMap(JSON.parse(readFileSync(resolve(ROOT, 'maps/twin-seas.json'), 'utf8'))), { players: [{ seat: 0, name: 'greedy#0' }] });
  assert.equal(summarizeTurn(acts, 0, acts.length, twin),
    'Placed 5 (Saltmere +3, Greyford +2); 1 blitz, 1 conquest (lost 2, killed 3); fortified 6 Kingsreach→Highmoor');
});
