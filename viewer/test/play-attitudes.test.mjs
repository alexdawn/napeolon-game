// Difficulty and personalities in human play. Offline: the form helpers. With PLAY_URL set (a
// running play server): a human game under each difficulty logs attitude roles and attitudes,
// with β toward the human inside the difficulty's range.
import test from 'node:test';
import assert from 'node:assert/strict';
import { PERSONALITIES, PERSONALITY_NOTES } from '../js/play/attitudes-form.js';
import { randomAction, rng } from './play-driver.mjs';

test('every personality has a note', () => {
  for (const p of PERSONALITIES) assert.ok(PERSONALITY_NOTES[p], p);
});

// Hard uses each AI's own personality range (widest: vengeful -0.5, fearful 0.5).
const RANGES = { easy: [0.3, 0.8], normal: [-0.15, 0.35], hard: [-0.5, 0.5], expert: [-0.4, -0.05] };

test('live server: difficulty sets roles and ranges', { skip: !process.env.PLAY_URL }, async () => {
  const URL_ = process.env.PLAY_URL;
  const post = async (path, body) => (await fetch(URL_ + path, { method: 'POST', body: JSON.stringify(body) })).json();
  const opts = await (await fetch(URL_ + '/api/options')).json();
  assert.deepEqual(opts.personalities, PERSONALITIES);
  const bad = await post('/api/new', { map: 'maps/gen-1-42.json', seats: [{ type: 'human' }, { type: 'ai', spec: 'greedy' }], difficulty: 'brutal' });
  assert.equal(bad.field, 'difficulty');
  const rand = rng(7);
  for (const difficulty of ['easy', 'normal', 'hard', 'expert']) {
    let v = await post('/api/new', { map: 'maps/gen-1-42.json', seed: 3, rules: { max_rounds: 25 }, difficulty,
      seats: [{ type: 'human', name: 'A' }, { type: 'ai', spec: 'greedy' }, { type: 'ai', spec: 'wolf' }],
      personalities: [null, 'vengeful', null] });
    const sid = v.session;
    const lines = [...v.lines];
    while (!v.finished) {
      const { action } = randomAction(v.prompt, rand);
      v = await post('/api/action', { session: sid, action, seat: v.prompt.seat, prompt_id: v.prompt_id, since: v.total });
      assert.equal(v.accepted, true, `${JSON.stringify(action)}: ${v.rejected}`);
      lines.push(...v.lines);
    }
    assert.equal(v.error, null);
    const header = lines[0];
    assert.equal(header.players[0].config.attitude.role, 'human');
    assert.equal(header.players[0].config.attitude.difficulty, difficulty);
    assert.equal(header.players[1].config.attitude.personality.name, 'vengeful');
    assert.ok(PERSONALITIES.includes(header.players[2].config.attitude.personality.name));
    const ends = lines.filter((l) => l.type === 'turn_end');
    assert.ok(ends.length > 5 && ends.every((l) => l.attitudes));
    const [lo, hi] = RANGES[difficulty];
    for (const l of ends) for (const ai of [1, 2]) {
      const b = l.attitudes.beta[ai][0];
      assert.ok(b >= lo - 1e-9 && b <= hi + 1e-9, `${difficulty}: beta ${b}`);
    }
  }
});
