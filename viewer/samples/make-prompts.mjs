// Record prompts from a running play server into prompts.json (test fixture).
// Usage: PLAY_URL=http://localhost:8077 node viewer/samples/make-prompts.mjs
import { writeFileSync } from 'node:fs';
import { randomAction, rng } from '../test/play-driver.mjs';

const URL_ = process.env.PLAY_URL || 'http://localhost:8077';
const post = async (path, body) => (await fetch(URL_ + path, { method: 'POST', body: JSON.stringify(body) })).json();
const rand = rng(7);
const byPhase = {};
const keep = (p) => {
  const k = `${p.phase}${p.trade?.forced ? '-forced' : ''}${p.trade?.sets?.length ? '-sets' : ''}`;
  (byPhase[k] ||= []);
  if (byPhase[k].length < 6) byPhase[k].push(p);
};
for (const rules of [{ max_rounds: 40 }, { max_rounds: 40, setup: 'deal_and_place', card_bonus: 'fixed', fortify: 'adjacent' }]) {
  let v = await post('/api/new', { map: 'maps/gen-1-42.json', seed: 11, rules,
    seats: [{ type: 'human', name: 'A' }, { type: 'ai', spec: 'greedy' }, { type: 'human', name: 'B' }] });
  const sid = v.session;
  while (!v.finished) {
    keep(v.prompt);
    const { action } = randomAction(v.prompt, rand);
    v = await post('/api/action', { session: sid, action, seat: v.prompt.seat, prompt_id: v.prompt_id, since: v.total });
    if (!v.accepted) throw new Error(`rejected ${JSON.stringify(action)}: ${v.rejected || v.error}`);
  }
}
const prompts = Object.values(byPhase).flat();
writeFileSync(new URL('../test/fixtures/prompts.json', import.meta.url), JSON.stringify(prompts) + '\n');
console.log(Object.fromEntries(Object.entries(byPhase).map(([k, v]) => [k, v.length])));
