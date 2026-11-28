// Scenario logs (Europe 1805): nation names and colours from the setup line, starting ships,
// minor powers. Run: node --test viewer/test/
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { parseLog, Replay, initialState, makeNamer, nationsOf, indexMap, describeAction, seatCount, victoryCities, vpCounts, unrestThresholds, applyEvent, cloneState } from '../js/log.js';
import { resultText, eventText } from '../js/panels.js';
import { seatColor, setSeatColours } from '../js/colors.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const text = readFileSync(resolve(ROOT, 'viewer/samples/europe-1805-s5.jsonl'), 'utf8');
const map = indexMap(JSON.parse(readFileSync(resolve(ROOT, 'maps/europe-naval.json'), 'utf8')));

test('scenario log: nations, minors, ships and a clean replay', () => {
  const warnings = [];
  const log = parseLog(text, { onWarn: (m) => warnings.push(m) });
  assert.deepEqual(warnings, []);
  const nations = nationsOf(log);
  assert.equal(nations.length, 16);
  assert.equal(seatCount(log), 16);
  assert.equal(nations[0].name, 'France');
  assert.ok(nations.slice(7).every((n) => n.minor), 'minor powers come last');
  assert.ok(log.header.players.slice(7).every((p) => p.minor === true && p.agent === 'minor'));
  const namer = makeNamer(map, log.header, log.setup);
  assert.equal(namer.player(1), 'Britain');
  assert.equal(namer.player(7), 'Sweden');
  // Old-style naming without the setup line still works.
  assert.match(makeNamer(map, log.header).player(0), /^greedy#0$/);
  const s0 = initialState(log);
  assert.equal(s0.ships.size, log.setup.ships.length);
  assert.ok(s0.ships.size >= 10);
  const replayWarnings = [];
  const r = new Replay(log, { interval: 64, onWarn: (m) => replayWarnings.push(m) });
  assert.deepEqual(replayWarnings, []);
  assert.ok(r.length > 0);
  // Placements list the major powers only.
  assert.equal(log.result.placements.length, 7);
  const reform = log.actions.find((a) => a.action.kind === 'reform');
  if (reform) assert.match(describeAction(reform, namer), /reform/);
});

test('seat colours follow the scenario, and reset for old logs', () => {
  const log = parseLog(text, { onWarn: () => {} });
  setSeatColours(nationsOf(log).map((n) => n.colour));
  assert.equal(seatColor(0), '#2c4f9e');
  assert.equal(seatColor(-1), 'var(--seat-none)');
  setSeatColours(null);
  assert.equal(seatColor(0), 'var(--seat-0)');
});

test('victory cities: 16 cities from the setup line, VP per seat, result text', () => {
  const log = parseLog(text, { onWarn: () => {} });
  const cities = victoryCities(log);
  assert.equal(cities.size, 16);
  assert.equal(cities.get(17), 'Paris');
  const vp = vpCounts(initialState(log), cities, seatCount(log));
  assert.deepEqual(vp.slice(0, 7), [3, 1, 1, 2, 2, 2, 1]);
  assert.equal(vp.reduce((a, b) => a + b, 0), 16);
  assert.equal(log.setup.trade_zones.length, 4);
  assert.equal(victoryCities({ setup: {} }), null);
  const namer = makeNamer(map, log.header, log.setup);
  assert.equal(resultText({ reason: 'victory', winner: 0, turns: 90, rounds: 9 }, namer).reason, 'Victory cities');
});

test('domestic unrest: thresholds, levels, a revolt to the rebel seat, text', () => {
  const log = parseLog(text, { onWarn: () => {} });
  const nations = nationsOf(log);
  const britain = nations.findIndex((n) => n.name === 'Britain');
  const rebels = nations.findIndex((n) => n.rebels);
  assert.equal(nations[rebels].name, 'Radicals');
  assert.deepEqual([...unrestThresholds(log)], [[britain, 6]]);
  assert.equal(unrestThresholds({ setup: {} }), null);
  const s0 = initialState(log);
  assert.equal(s0.alive[rebels], false, 'the rebel seat sleeps until a revolt');
  assert.equal(s0.unrest[britain], 0);
  // The sample's greedy Britain pays to keep unrest below the threshold.
  const levels = log.actions.flatMap((a) => a.events).filter((e) => e.kind === 'unrest' || e.kind === 'appeased');
  assert.ok(levels.some((e) => e.kind === 'unrest') && levels.some((e) => e.kind === 'appeased'));
  assert.ok(!log.actions.some((a) => a.events.some((e) => e.kind === 'revolt')));
  // A revolt (synthetic): Ireland goes to the rebels with 3 armies.
  const ireland = [...map.territories].find((t) => t.name === 'Ireland').id;
  const s = cloneState(s0);
  applyEvent(s, { kind: 'unrest', player: britain, rise: 2, level: 6, leader: true });
  assert.equal(s.unrest[britain], 6);
  const rv = { kind: 'revolt', player: britain, rebels, territory: ireland, armies: 3, lost: 1 };
  applyEvent(s, rv);
  assert.equal(s.owner[ireland], rebels);
  assert.equal(s.armies[ireland], 3);
  assert.equal(s.alive[rebels], true);
  assert.equal(s.unrest[britain], 0);
  const namer = makeNamer(map, log.header, log.setup);
  const line = { turn: 9, player: britain, action: { kind: 'end_turn' }, events: [{ kind: 'unrest', player: britain, rise: 2, level: 6, leader: true }, rv] };
  const d = describeAction(line, namer);
  assert.match(d, /unrest 6 \(\+2, income leader\)/);
  assert.match(d, /revolt in Ireland: Radicals take it \(garrison of 1 lost\)/);
  assert.match(eventText(rv, namer), /Revolt in Ireland: Radicals take it from Britain with 3 armies/);
  const pay = { turn: 9, player: britain, action: { kind: 'appease', amount: 2 }, events: [{ kind: 'appeased', player: britain, amount: 2, level: 3 }] };
  assert.equal(describeAction(pay, namer), 'Turn 9 · Britain pays 2 to calm domestic unrest (now 3)');
});
