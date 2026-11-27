import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { bytesToText, isGzip, isLogName } from '../js/gzip.js';
import { parseLog } from '../js/log.js';

const sample = new URL('../samples/sample-game.jsonl', import.meta.url);

test('gzipped logs decode to the same text and parse the same', async () => {
  const raw = readFileSync(sample);
  const gz = gzipSync(raw);
  assert.ok(isGzip(gz) && !isGzip(raw));
  const text = await bytesToText(gz);
  assert.equal(text, raw.toString('utf8'));
  assert.deepEqual(parseLog(text).actions.length, parseLog(raw.toString('utf8')).actions.length);
  assert.equal(await bytesToText(raw), raw.toString('utf8'));
  // pigz/gzip -c a b > ab.gz: concatenated members decode as one stream.
  assert.equal(await bytesToText(Buffer.concat([gzipSync('a\n'), gzipSync('b\n')])), 'a\nb\n');
});

test('log names include compressed logs', () => {
  for (const n of ['g.jsonl', 'g.jsonl.gz', 'G.JSONL.GZ', 'x.txt']) assert.ok(isLogName(n), n);
  assert.ok(!isLogName('map.json'));
});
