// Attitude helpers (viewer/js/attitudes.js) on a logged attitude game.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { parseLog } from '../js/log.js';
import { attitudeLabel, attitudesAt, latestIncidents, reasonText, seatRole, hasAttitudes } from '../js/attitudes.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const log = parseLog(readFileSync(resolve(ROOT, 'viewer/samples/attitudes-twin-seas-s4.jsonl'), 'utf8'), { onWarn: () => {} });
const sample = parseLog(readFileSync(resolve(ROOT, 'viewer/samples/sample-game.jsonl'), 'utf8'), { onWarn: () => {} });

test('labels', () => {
  assert.equal(attitudeLabel(0.5), 'friendly');
  assert.equal(attitudeLabel(0.2), 'warm');
  assert.equal(attitudeLabel(0), 'neutral');
  assert.equal(attitudeLabel(-0.2), 'wary');
  assert.equal(attitudeLabel(-0.3), 'hostile');
});

test('roles and presence', () => {
  assert.ok(hasAttitudes(log));
  assert.ok(!hasAttitudes(sample), 'old logs have no attitudes');
  assert.deepEqual(seatRole(log.header, 0), { role: 'human', difficulty: 'normal' });
  assert.equal(seatRole(log.header, 1).personality.name, 'vengeful');
  assert.equal(seatRole(sample.header, 0), null);
});

test('attitudes and incidents by position', () => {
  assert.equal(attitudesAt(log, 0), null);
  const end = log.actions.length;
  const te = attitudesAt(log, end);
  assert.equal(te, log.turnEnds[log.turnEnds.length - 1]);
  assert.equal(te.attitudes.beta.length, 4);
  // β toward the Normal human stays in its range.
  for (const t of log.turnEnds) for (const i of [1, 2, 3]) {
    const b = t.attitudes.beta[i][0];
    assert.ok(b >= -0.15 - 1e-9 && b <= 0.35 + 1e-9, `beta ${b}`);
  }
  const inc = latestIncidents(log, end);
  assert.ok(inc.size > 0);
  const mid = latestIncidents(log, Math.floor(end / 2));
  assert.ok(mid.size <= inc.size);
  const name = (s) => `P${s}`;
  for (const i of inc.values()) {
    const text = reasonText(i, name, true);
    assert.ok(text.length > 0, JSON.stringify(i));
    if (i.kind === 'bonus') assert.match(text, /^you broke its .* bonus$/);
  }
});
