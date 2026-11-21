// Run: node --test viewer/test/        (or: node viewer/test/state.test.mjs)
// Optional: LOG=path/to/game.jsonl MAP=path/to/map.json node --test viewer/test/
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import {
  parseLog, Replay, initialState, applyAction, cloneState, totals, seatCount,
  describeAction, makeNamer, indexMap, involvedTerritories,
} from '../js/log.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const LOG_PATH = process.env.LOG ? resolve(process.env.LOG) : resolve(ROOT, 'viewer/samples/sample-game.jsonl');
const MAP_PATH = process.env.MAP ? resolve(process.env.MAP) : resolve(ROOT, 'maps/twin-seas.json');
const text = readFileSync(LOG_PATH, 'utf8');
const map = indexMap(JSON.parse(readFileSync(MAP_PATH, 'utf8')));
const quiet = { onWarn: () => {} };
const log = parseLog(text, quiet);
const nSeats = seatCount(log);

test('parses all line types', () => {
  assert.ok(log.header, 'header');
  assert.ok(log.setup, 'setup');
  assert.ok(log.actions.length > 0, 'actions');
  assert.ok(log.turnEnds.length > 0, 'turn_end lines');
  assert.ok(log.result, 'result');
  assert.deepEqual(log.warnings, []);
  assert.equal(log.setup.owner.length, map.territories.length);
});

test('seq is contiguous from 0', () => {
  log.actions.forEach((a, i) => assert.equal(a.seq, i));
});

test('sequential replay: armies never negative, conquest semantics hold', () => {
  const s = initialState(log);
  for (const a of log.actions) {
    for (const ev of a.events) {
      if (ev.kind === 'conquered') {
        assert.equal(s.armies[ev.to], 0, `seq ${a.seq}: armies[to] is 0 before conquered`);
        assert.equal(s.owner[ev.to], ev.previous_owner, `seq ${a.seq}: previous_owner matches`);
        assert.equal(s.owner[ev.from], ev.player, `seq ${a.seq}: attacker owns from`);
      }
      applyAction(s, { events: [ev] });
      if (ev.kind === 'conquered') assert.equal(s.owner[ev.to], ev.player, `seq ${a.seq}: owner changes on conquered`);
      if (ev.kind === 'placed' || ev.kind === 'moved') {
        const t = ev.territory ?? ev.to;
        assert.equal(s.owner[t], ev.player, `seq ${a.seq}: ${ev.kind} into own territory`);
      }
    }
    for (let t = 0; t < s.armies.length; t++) {
      assert.ok(s.armies[t] >= 0, `seq ${a.seq}: armies[${t}] = ${s.armies[t]} < 0`);
      // After a complete action (including occupy), every territory holds at least one army,
      // except a just-conquered territory awaiting its occupy decision.
      if (s.armies[t] === 0) {
        const conqueredHere = a.events.some((e) => e.kind === 'conquered' && e.to === t);
        assert.ok(conqueredHere, `seq ${a.seq}: territory ${t} empty without pending occupy`);
      }
    }
  }
});

test('totals match every turn_end line', () => {
  const replay = new Replay(log, { interval: 17, ...quiet });
  assert.ok(log.turnEnds.length > 0);
  for (const te of log.turnEnds) {
    const s = replay.stateAt(te._afterIndex);
    const tot = totals(s, nSeats);
    assert.deepEqual(tot.territories, te.territories, `turn ${te.turn}: territories`);
    assert.deepEqual(tot.armies, te.armies, `turn ${te.turn}: armies`);
    assert.deepEqual(s.alive, te.alive, `turn ${te.turn}: alive`);
    if (Array.isArray(te.cards)) assert.deepEqual(s.cards, te.cards, `turn ${te.turn}: card counts`);
  }
});

test('snapshot random access equals sequential replay', () => {
  const replay = new Replay(log, { interval: 25, ...quiet });
  const s = initialState(log);
  const seqStates = [cloneState(s)];
  for (const a of log.actions) { applyAction(s, a); seqStates.push(cloneState(s)); }
  // Random order, including backwards jumps.
  let x = 12345;
  const positions = [0, replay.length, 1, replay.length - 1];
  for (let i = 0; i < 300; i++) { x = (x * 1103515245 + 12345) % 2147483648; positions.push(x % (replay.length + 1)); }
  for (const p of positions) {
    const st = replay.stateAt(p);
    assert.deepEqual(Array.from(st.owner), Array.from(seqStates[p].owner), `owner at ${p}`);
    assert.deepEqual(Array.from(st.armies), Array.from(seqStates[p].armies), `armies at ${p}`);
  }
});

test('final state agrees with result', () => {
  const replay = new Replay(log, quiet);
  const s = replay.stateAt(replay.length);
  assert.equal(s.gameOver, log.result.reason);
  if (log.result.reason === 'conquest') {
    const tot = totals(s, nSeats);
    assert.equal(tot.territories[log.result.winner], map.territories.length);
    assert.equal(log.result.placements[0], log.result.winner);
  }
  assert.equal(new Set(log.result.placements).size, nSeats);
});

test('describeAction produces readable text', () => {
  const namer = makeNamer(map, log.header);
  const blitz = log.actions.find((a) => a.action.kind === 'blitz' && a.events.some((e) => e.kind === 'conquered'));
  assert.ok(blitz);
  const txt = describeAction(blitz, namer);
  assert.match(txt, /^Turn \d+ · .+ blitzes .+ from .+ — lost \d+, killed \d+, conquered/);
  assert.ok(!txt.includes('#'.repeat(2)));
  const first = log.actions[0];
  if (first.turn === 0 && first.action.kind === 'place') {
    assert.match(describeAction(first, namer), /^Setup · .+ places \d+ on /);
  }
  for (const a of log.actions) {
    const t = describeAction(a, namer);
    assert.ok(t.length > 0 && !t.includes('undefined'), t);
    involvedTerritories(a);
  }
});

test('tolerates unknown lines, events, bad JSON and missing decision', () => {
  const lines = text.trim().split('\n');
  const actionIdx = lines.findIndex((l) => l.includes('"type":"action"'));
  const a = JSON.parse(lines[actionIdx]);
  delete a.decision;
  a.events.push({ kind: 'weather', severity: 3 });
  a.extra_field = { x: 1 };
  const mutated = [
    ...lines.slice(0, actionIdx),
    '{"type":"comment","text":"hello"}',
    'this is not json',
    '',
    JSON.stringify(a),
    ...lines.slice(actionIdx + 1),
  ].join('\n');
  const warnings = [];
  const parsed = parseLog(mutated, { onWarn: (m) => warnings.push(m) });
  assert.equal(parsed.actions.length, log.actions.length);
  assert.equal(warnings.length, 2, warnings.join('; '));
  const replayWarnings = [];
  const replay = new Replay(parsed, { onWarn: (m) => replayWarnings.push(m) });
  assert.equal(replayWarnings.length, 1);
  assert.match(replayWarnings[0], /weather/);
  assert.deepEqual(Array.from(replay.stateAt(replay.length).owner), Array.from(new Replay(log, quiet).finalState.owner));
});

test('empty and truncated logs do not throw', () => {
  const empty = parseLog('', quiet);
  assert.equal(empty.actions.length, 0);
  const r = new Replay(empty, quiet);
  assert.equal(r.length, 0);
  r.stateAt(5);
  const truncated = parseLog(text.slice(0, Math.floor(text.length / 2)), quiet);
  const r2 = new Replay(truncated, quiet);
  assert.ok(r2.length > 0);
  assert.equal(truncated.result, null);
});
