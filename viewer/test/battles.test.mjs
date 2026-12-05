// Battle-rules round (docs/europe.md, "Battle rules"): garrison battles in the viewer.
// Run: node --test viewer/test/
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { makeNamer, indexMap, describeAction } from '../js/log.js';
import { buildTrail } from '../js/trail.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const map = indexMap(JSON.parse(readFileSync(resolve(ROOT, 'maps/twin-seas.json'), 'utf8')));
const header = (garrison) => ({ players: [{ seat: 0, name: 'A' }, { seat: 1, name: 'B' }], rules: { battles: { enabled: true, garrison } } });
let seq = 0;
const act = (player, action, events, phase = 'attack') => ({ type: 'action', seq: seq++, turn: 3, round: 1, player, phase, action, events });
const battle = (f, t, al, dl) => ({ kind: 'battle', from: f, to: t, attacker_losses: al, defender_losses: dl, rolls: 2 });

test('a garrison attack reads as a battle when garrison battles are on', () => {
  const line = act(0, { kind: 'blitz', from: 0, to: 1 }, [battle(0, 1, 1, 2)]);
  assert.match(describeAction(line, makeNamer(map, header(true))), /A attacks .* from .* with the garrison/);
  assert.match(describeAction(line, makeNamer(map, header(false))), /A blitzes /);
});

test('later rounds of a garrison battle add to its arrow', () => {
  const acts = [
    act(0, { kind: 'blitz', from: 0, to: 1 }, [battle(0, 1, 1, 2)]),
    act(0, { kind: 'continue_battle' }, [battle(0, 1, 2, 1)], 'battle'),
    act(0, { kind: 'continue_battle' }, [battle(0, 1, 0, 3), { kind: 'conquered', player: 0, from: 0, to: 1, previous_owner: 1 }], 'battle'),
  ];
  const marks = buildTrail(acts, { turnStart: 0, from: 0, to: acts.length, current: 2 });
  const m = marks.find((x) => x.type === 'attack');
  assert.equal(m.attackerLosses, 3);
  assert.equal(m.defenderLosses, 6);
  assert.equal(m.outcome, 'conquered');
  assert.deepEqual(m.steps, [1, 2, 3]);
});

test('squadrons: a fleet shows its cargo', async () => {
  const { shipBadgeText, shipLine } = await import('../js/naval.js');
  assert.equal(shipBadgeText({ fleets: 2, transports: 0, cargo: 5 }), '⚓2(5)');
  assert.equal(shipBadgeText({ fleets: 1, transports: 2, cargo: 5 }), '⚓1 ⛵2(5)');
  assert.match(shipLine({ kind: 'fleet', id: 3, cargo: 2 }), /fleet #3, 2 armies aboard/);
  assert.equal(shipLine({ kind: 'fleet', id: 3, cargo: 0 }), '⚓ fleet #3');
});
