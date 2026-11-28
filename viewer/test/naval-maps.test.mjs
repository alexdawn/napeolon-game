// The asymmetric naval maps (tools/mapbuild/naval_maps.py) index and draw: seas placed inside
// the frame, coasts and sea lanes valid, and Europe's copied shapes match its map.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { indexMap } from '../js/log.js';
import { hasSeas } from '../js/naval.js';
import { analyzeShapes } from '../js/shapes.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const load = (f) => JSON.parse(readFileSync(resolve(ROOT, f), 'utf8'));
const MAPS = ['mainland-islands', 'world-naval', 'inland-sea', 'europe-naval'];

for (const id of MAPS) {
  test(`${id}: seas, coasts and sea lanes are drawable`, () => {
    const map = indexMap(load(`maps/${id}.json`));
    assert.equal(map.id, id);
    assert.ok(hasSeas(map));
    for (const z of map.seas) {
      assert.ok(z.x >= 0 && z.x <= map.width && z.y >= 0 && z.y <= map.height, `${id} sea ${z.name}`);
    }
    for (const [t, z] of map.coasts) assert.ok(map._byId.has(t) && map._seaById.has(z), `${id} coast ${t}-${z}`);
    for (const [a, b] of map.sea_adjacency) assert.ok(map._seaById.has(a) && map._seaById.has(b), `${id} lane ${a}-${b}`);
    // Every sea has a coast, so the viewer can draw a coast link to it, except a scenario's
    // off-map colonial box (Europe's West Indies), reached by sea lanes only.
    const colonies = new Set(Object.values(map.scenarios || {}).flatMap((sc) => Object.keys(sc.colonies || {})));
    for (const z of map.seas) {
      if (colonies.has(z.name)) assert.ok(map.sea_adjacency.some((l) => l.includes(z.id)), `${id} colony ${z.name} has no lane`);
      else assert.ok(map.coasts.some((c) => c[1] === z.id), `${id} sea ${z.name} has no coast`);
    }
  });
}

test('europe-naval shapes match the map', () => {
  const map = indexMap(load('maps/europe-naval.json'));
  const info = analyzeShapes(map, load('maps/europe-naval.shapes.json'));
  assert.ok(!info.warnings.some((w) => w.includes('differs from map id')), info.warnings.join('; '));
  assert.ok(!info.warnings.some((w) => w.includes('missing')), info.warnings.join('; '));
});
