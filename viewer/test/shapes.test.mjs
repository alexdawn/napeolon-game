// Run: node --test viewer/test/
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';
import { ringsToPath, analyzeShapes, isShapesFile, shapesPathFor, medianNearest } from '../js/shapes.js';
import { zoomAt, clampView, screenScale } from '../js/panzoom.js';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const sq = (x, y, s = 10) => [[x, y], [x + s, y], [x + s, y + s], [x, y + s]];

// Toy map: A and B share an edge (regions 0 and 1), C touches B at one corner only, D is an island.
const toyMap = {
  id: 'toy', width: 100, height: 100,
  regions: [{ id: 0, name: 'R0' }, { id: 1, name: 'R1' }],
  territories: [
    { id: 0, name: 'A', region: 0, x: 5, y: 5 },
    { id: 1, name: 'B', region: 1, x: 15, y: 5 },
    { id: 2, name: 'C', region: 1, x: 25, y: 15 },
    { id: 3, name: 'D', region: 1, x: 60, y: 60 },
  ],
  adjacency: [[0, 1], [1, 2], [2, 3]],
};
const toyShapes = {
  id: 'toy', width: 100, height: 100,
  territories: [
    { id: 0, paths: [sq(0, 0)] },
    { id: 1, paths: [sq(10, 0)] },
    { id: 2, paths: [sq(20, 10)] },
    { id: 3, paths: [sq(55, 55), sq(80, 80, 5)] }, // two islands
  ],
};

test('ringsToPath closes each ring and skips degenerate ones', () => {
  assert.equal(ringsToPath([sq(0, 0, 2)]), 'M0 0L2 0L2 2L0 2Z');
  assert.equal(ringsToPath([[[1.25, 2.04], [3, 4], [5, 6.96]], [[0, 0], [1, 1]]]), 'M1.3 2L3 4L5 7Z');
  assert.equal(ringsToPath([]), '');
  assert.equal(ringsToPath([sq(0, 0), sq(5, 5, 1)]).split('Z').length - 1, 2, 'one subpath per ring (even-odd holes/islands)');
});

test('isShapesFile and shapesPathFor', () => {
  assert.ok(isShapesFile(toyShapes));
  assert.ok(!isShapesFile(toyMap));
  assert.equal(shapesPathFor('maps/us-states.json'), 'maps/us-states.shapes.json');
  assert.equal(shapesPathFor('http://h/maps/a.json?x=1'), 'http://h/maps/a.shapes.json?x=1');
  assert.equal(shapesPathFor('maps/a.shapes.json'), null);
});

test('analyzeShapes: touching, sea lanes, region borders, coast', () => {
  const a = analyzeShapes(toyMap, toyShapes);
  assert.deepEqual(a.warnings, []);
  assert.ok(a.touching.has('0-1'));
  assert.ok(a.touching.has('1-2'), 'corner contact counts as touching');
  assert.deepEqual(a.landEdges, [[0, 1], [1, 2]]);
  assert.deepEqual(a.seaLanes, [[2, 3]]);
  assert.deepEqual(a.unlistedTouching, []);
  // The shared A|B edge (x = 10, y 0..10) is a region border, drawn once.
  assert.equal((a.regionBorders.match(/M/g) || []).length, 1);
  assert.match(a.regionBorders, /10 0/);
  assert.match(a.regionBorders, /10 10/);
  // B|C share only a vertex, so no region-border segment between them; coast includes the islands.
  assert.ok(a.coast.includes('55 55') && a.coast.includes('80 80'));
  assert.ok(!a.coast.includes('M10 0L10 10'), 'shared edge is not coast');
  assert.deepEqual(a.bbox.get(3), [55, 55, 85, 85]);
});

test('analyzeShapes reports mismatches', () => {
  const bad = { id: 'other', width: 50, height: 100, territories: [{ id: 0, paths: [sq(0, 0)] }, { id: 9, paths: [sq(0, 0)] }] };
  const a = analyzeShapes(toyMap, bad);
  assert.equal(a.missing.length, 3);
  assert.equal(a.warnings.length, 4, a.warnings.join(' | '));
  assert.deepEqual(a.seaLanes, [], 'pairs without shapes are left to the node drawing');
});

test('medianNearest', () => {
  assert.equal(medianNearest([{ x: 0, y: 0 }, { x: 3, y: 4 }, { x: 100, y: 0 }]), 5);
});

test('pan/zoom helpers', () => {
  const v = zoomAt({ k: 1, x: 0, y: 0 }, 2, 50, 50);
  assert.deepEqual(v, { k: 2, x: -50, y: -50 }, 'point under cursor stays fixed');
  const vb = { x: 0, y: 0, w: 100, h: 100 };
  assert.deepEqual(clampView({ k: 0.5, x: 10, y: 10 }, vb), { k: 1, x: 0, y: 0 });
  assert.deepEqual(clampView({ k: 2, x: 20, y: -500 }, vb), { k: 2, x: 0, y: -100 });
  assert.deepEqual(clampView({ k: 99, x: 0, y: 0 }, vb, 1, 16).k, 16);
  // natural 20px clamped to max 13 -> scale 0.65; natural 2px clamped to min 6 -> 3
  assert.equal(screenScale(10, 1, 2, 6, 13), 13 / 20);
  assert.equal(screenScale(2, 1, 1, 6, 13), 3);
});

for (const id of ['us-states', 'gb-historic-counties', 'japan-provinces']) {
  const mapPath = resolve(ROOT, `maps/${id}.json`), shapesPath = resolve(ROOT, `maps/${id}.shapes.json`);
  test(`real map ${id}: every territory has a shape; every adjacency is land or sea`, { skip: !existsSync(shapesPath) }, () => {
    const map = JSON.parse(readFileSync(mapPath, 'utf8'));
    const shapes = JSON.parse(readFileSync(shapesPath, 'utf8'));
    const t0 = performance.now();
    const a = analyzeShapes(map, shapes);
    const ms = performance.now() - t0;
    assert.deepEqual(a.missing, []);
    assert.deepEqual(a.warnings, []);
    assert.equal(a.landEdges.length + a.seaLanes.length, map.adjacency.length);
    assert.ok(a.regionBorders.length > 0 && a.coast.length > 0);
    for (const t of map.territories) assert.ok(a.paths.get(t.id).startsWith('M'));
    assert.ok(ms < 500, `analysis took ${ms.toFixed(0)} ms`);
  });
}
