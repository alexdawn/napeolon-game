// Replay.append (incremental, as in live play) must give the same states as a full rebuild.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { parseLog, Replay, appendLines, emptyLog } from '../js/log.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const text = readFileSync(resolve(ROOT, 'viewer/samples/sample-game.jsonl'), 'utf8');
const quiet = { onWarn: () => {} };
const objs = text.split('\n').filter((l) => l.trim()).map((l) => JSON.parse(l));

function sameState(a, b, msg) {
  assert.deepEqual(Array.from(a.owner), Array.from(b.owner), msg);
  assert.deepEqual(Array.from(a.armies), Array.from(b.armies), msg);
  assert.deepEqual(a.alive, b.alive, msg);
  assert.deepEqual(a.cards, b.cards, msg);
  assert.equal(a.gameOver, b.gameOver, msg);
}

test('appendLines builds the same log as parseLog', () => {
  const full = parseLog(text, quiet);
  const log = emptyLog();
  appendLines(log, objs.slice(0, 2), quiet);
  appendLines(log, objs.slice(2), quiet);
  assert.equal(log.actions.length, full.actions.length);
  assert.equal(log.turnEnds.length, full.turnEnds.length);
  assert.deepEqual(log.result, full.result);
  log.turnEnds.forEach((te, i) => assert.equal(te._afterIndex, full.turnEnds[i]._afterIndex));
  assert.deepEqual(log.warnings, []);
});

test('Replay.append in uneven chunks matches a full rebuild at every position', () => {
  const full = new Replay(parseLog(text, quiet), { interval: 7, ...quiet });
  const log = emptyLog();
  appendLines(log, objs.slice(0, 2), quiet); // header + setup
  const live = new Replay(log, { interval: 7, ...quiet });
  assert.equal(live.length, 0);
  let i = 2, k = 1;
  while (i < objs.length) {
    const n = (k++ * 5) % 23 + 1;
    live.append(objs.slice(i, i + n));
    i += n;
    // Check the newest state and a random earlier one along the way.
    sameState(live.stateAt(live.length), full.stateAt(live.length), `after ${live.length}`);
    const p = Math.floor(live.length / 3);
    sameState(live.stateAt(p), full.stateAt(p), `at ${p}`);
  }
  assert.equal(live.length, full.length);
  assert.equal(live.snapshots.length, full.snapshots.length);
  for (let p = 0; p <= full.length; p++) sameState(live.stateAt(p), full.stateAt(p), `pos ${p}`);
  sameState(live.finalState, full.finalState, 'final');
});

test('naval log: chunked appends keep ship annotations and ship state', () => {
  const ntext = readFileSync(resolve(ROOT, 'viewer/samples/naval-archipelago-greedy-s4.jsonl'), 'utf8');
  const nobjs = ntext.split('\n').filter((l) => l.trim()).map((l) => JSON.parse(l));
  const full = parseLog(ntext, quiet);
  const log = emptyLog();
  appendLines(log, nobjs.slice(0, 2), quiet);
  const live = new Replay(log, { interval: 9, ...quiet });
  const fullReplay = new Replay(full, { interval: 9, ...quiet });
  for (let i = 2; i < nobjs.length; i += 3) live.append(nobjs.slice(i, i + 3));
  assert.equal(log.actions.length, full.actions.length);
  // Annotations made while parsing (ship kinds, the sea of loads and landings) are the same.
  const ann = (l) => JSON.stringify([l._shipKind, l.events.map((e) => [e._shipKind, e._zone])]);
  full.actions.forEach((a, i) => assert.equal(ann(log.actions[i]), ann(a), `action ${i}`));
  for (let p = 0; p <= full.actions.length; p += 17) {
    const a = live.stateAt(p), b = fullReplay.stateAt(p);
    sameState(a, b, `pos ${p}`);
    assert.deepEqual([...a.ships.values()], [...b.ships.values()], `ships at ${p}`);
  }
});
