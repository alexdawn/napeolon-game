// Play page logic: controller state machine, hot-seat cover rule, battle odds, presets.
// With PLAY_URL set (a running `cargo run -p play`), also plays full hot-seat games against the
// server through the controller and checks no action is ever rejected.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Controller, promptMode, needsCover, turnKey, holdTime } from '../js/play/controller.js';
import { rollDistribution, BattleOdds } from '../js/play/odds.js';
import { PRESETS, presetSpec, matchPreset, usesTime } from '../js/play/presets.js';
import { randomAction, rng } from './play-driver.mjs';

const prompts = JSON.parse(readFileSync(new URL('./fixtures/prompts.json', import.meta.url), 'utf8'));

const attackPrompt = {
  seat: 0, phase: 'attack', turn: 3, round: 1, pool: 0, hand: [], can_end: 'end_attack',
  attack: [{ from: 1, to: [2, 5], max_dice: 3 }, { from: 4, to: [5], max_dice: 1 }],
};

test('attack: select source, pick target, build actions within range', () => {
  const c = new Controller();
  c.setPrompt(attackPrompt);
  assert.equal(c.mode, 'attack');
  assert.deepEqual(c.highlight(), { selectable: [1, 4], selected: null, targets: [] });
  assert.equal(c.click(2).kind, 'ignored'); // not a source
  assert.equal(c.click(1).kind, 'select');
  assert.deepEqual(c.highlight().targets, [2, 5]);
  assert.equal(c.panel(), null);
  assert.equal(c.click(5).kind, 'target');
  assert.deepEqual(c.panel(), { kind: 'attack', from: 1, to: 5, maxDice: 3 });
  assert.deepEqual(c.attackAction(9), { kind: 'attack', from: 1, to: 5, dice: 3 });
  assert.deepEqual(c.attackAction(0), { kind: 'attack', from: 1, to: 5, dice: 1 });
  assert.deepEqual(c.blitzAction(), { kind: 'blitz', from: 1, to: 5 });
  // Switching source drops the target; clicking the source again deselects.
  assert.equal(c.click(4).kind, 'select');
  assert.equal(c.panel(), null);
  assert.equal(c.click(4).kind, 'deselect');
  assert.equal(c.sel, null);
  assert.deepEqual(c.endAction(), { kind: 'end_attack' });
  assert.equal(c.fortifyAction(1), null);
  assert.equal(c.validate({ kind: 'end_turn' }), 'cannot end the phase now');
  assert.equal(c.validate({ kind: 'attack', from: 4, to: 5, dice: 2 }), 'roll 1 to 1 dice');
});

test('keep selection across prompts while still valid', () => {
  const c = new Controller();
  c.setPrompt(attackPrompt);
  c.click(1); c.click(2);
  c.setPrompt({ ...attackPrompt, attack: [{ from: 1, to: [2, 5], max_dice: 2 }] }, { keep: true });
  assert.deepEqual(c.panel(), { kind: 'attack', from: 1, to: 2, maxDice: 2 });
  // Target conquered: it is no longer in the list.
  c.setPrompt({ ...attackPrompt, attack: [{ from: 1, to: [5], max_dice: 2 }] }, { keep: true });
  assert.equal(c.sel, 1);
  assert.equal(c.target, null);
  // Source can no longer attack.
  c.setPrompt({ ...attackPrompt, attack: [{ from: 4, to: [5], max_dice: 1 }] }, { keep: true });
  assert.equal(c.sel, null);
  c.click(4); c.click(5);
  c.setPrompt(attackPrompt);
  assert.equal(c.sel, null, 'no keep: reset');
});

test('reinforce: click selects with default = all, shift-click places 1', () => {
  const p = { seat: 1, phase: 'reinforce', turn: 2, round: 1, pool: 7, hand: [], place: { territories: [3, 8], max: 7 },
    trade: { sets: [], forced: false } };
  const c = new Controller();
  c.setPrompt(p);
  assert.equal(c.mode, 'place');
  assert.deepEqual(c.click(8, { shift: true }), { kind: 'action', action: { kind: 'place', territory: 8, count: 1 } });
  assert.equal(c.click(9).kind, 'ignored');
  assert.equal(c.click(3).kind, 'select');
  assert.deepEqual(c.panel(), { kind: 'place', territory: 3, min: 1, max: 7, value: 7 });
  assert.deepEqual(c.placeAction(50), { kind: 'place', territory: 3, count: 7 });
  assert.deepEqual(c.placeAction(2), { kind: 'place', territory: 3, count: 2 });
  assert.equal(c.cancel(), true);
  assert.equal(c.cancel(), false);
  assert.equal(c.placeAction(2), null);
});

test('setup: a click places one', () => {
  const p = { seat: 0, phase: 'setup_place', turn: 0, round: 0, pool: 12, hand: [], place: { territories: [0, 2], max: 12 } };
  const c = new Controller();
  c.setPrompt(p);
  assert.equal(c.mode, 'setup');
  assert.deepEqual(c.click(2).action, { kind: 'place', territory: 2, count: 1 });
  assert.equal(c.click(2, { shift: true }).kind, 'select');
  assert.equal(c.panel().value, 1);
});

test('forced trade: no map interaction, only offered sets trade', () => {
  const p = { seat: 0, phase: 'reinforce', turn: 9, round: 3, pool: 5, can_end: null,
    hand: [{ kind: 'infantry', territory: 1, owned: true }, { kind: 'infantry', territory: 2, owned: false },
      { kind: 'cavalry', territory: 3, owned: false }, { kind: 'infantry', territory: 4, owned: false }, { kind: 'artillery', territory: 5, owned: true }],
    trade: { forced: true, sets: [{ cards: [0, 1, 3], armies: 4, bonus_territory: 1, bonus: 2 }, { cards: [0, 2, 4], armies: 4, bonus_territory: 5, bonus: 2 }] } };
  const c = new Controller();
  c.setPrompt(p);
  assert.equal(c.mode, 'trade');
  assert.equal(c.click(1).kind, 'ignored');
  assert.deepEqual(c.tradeAction([3, 0, 1]), { kind: 'trade_cards', cards: [0, 1, 3] });
  assert.equal(c.tradeAction([0, 1, 2]), null);
  assert.equal(c.validate({ kind: 'place', territory: 1, count: 1 }), 'placing is not possible now');
});

test('occupy and fortify panels', () => {
  const c = new Controller();
  c.setPrompt({ seat: 0, phase: 'occupy', turn: 3, round: 1, pool: 0, hand: [], can_end: null, occupy: { from: 1, to: 2, min: 3, max: 9 } });
  assert.deepEqual(c.panel(), { kind: 'occupy', from: 1, to: 2, min: 3, max: 9, value: 9 });
  assert.deepEqual(c.occupyAction(1), { kind: 'occupy', count: 3 });
  assert.deepEqual(c.occupyAction(5.4), { kind: 'occupy', count: 5 });
  c.setPrompt({ seat: 0, phase: 'fortify', turn: 3, round: 1, pool: 0, hand: [], can_end: 'end_turn', fortify: [{ from: 1, to: [2, 6], max: 4 }] });
  c.click(1); c.click(6);
  assert.deepEqual(c.panel(), { kind: 'fortify', from: 1, to: 6, min: 1, max: 4, value: 4 });
  assert.deepEqual(c.fortifyAction(10), { kind: 'fortify', from: 1, to: 6, count: 4 });
  assert.deepEqual(c.endAction(), { kind: 'end_turn' });
});

// Naval prompts as crates/play/src/prompt.rs writes them.
const navalAttack = {
  seat: 0, phase: 'attack', turn: 5, round: 2, pool: 0, hand: [], can_end: 'end_attack',
  attack: [{ from: 1, to: [2], max_dice: 2 }],
  ships: [
    { ship: 3, kind: 'fleet', zone: 0, cargo: 0, capacity: 0, moves_left: 2, loaded_this_turn: false,
      moves: [{ to: 1 }, { to: 2, battle: { attackers: 1, defenders: 2, p_win: 0.1, p_draw: 0.12, expected_left: 0.1 }, sinks: 1 }] },
    { ship: 4, kind: 'transport', zone: 0, cargo: 1, capacity: 2, moves_left: 2, loaded_this_turn: false,
      load: [{ from: 1, max: 1 }], moves: [{ to: 1 }], unload: [{ to: 1 }, { to: 7, landing: { attackers: 1, defenders: 3, p_win: 0.02, expected_left: 0.05 } }] },
    { ship: 9, kind: 'transport', zone: 5, cargo: 0, capacity: 2, moves_left: 0, loaded_this_turn: false },
  ],
};

test('naval attack: select ships by sea, sail, load, unload, land', () => {
  const c = new Controller();
  c.setPrompt(navalAttack);
  assert.equal(c.naval, true);
  assert.deepEqual(c.activeShips().map((x) => x.ship), [3, 4], 'ship 9 cannot act');
  assert.deepEqual(c.highlight().seas, { selectable: [0], selected: null, targets: [] });
  assert.equal(c.clickSea(5).kind, 'ignored');
  assert.equal(c.clickSea(0).kind, 'select');
  assert.equal(c.ship, 3);
  assert.deepEqual(c.panel().kind, 'ship');
  assert.deepEqual(c.panel().others.map((x) => x.ship), [4]);
  assert.deepEqual(c.highlight().seas.targets, [1, 2]);
  // A plain move is an action at once; a battle move asks for confirmation (with odds).
  assert.deepEqual(c.clickSea(1), { kind: 'action', action: { kind: 'move_ship', ship: 3, to: 1 } });
  assert.equal(c.clickSea(2).kind, 'target');
  assert.equal(c.panel().kind, 'move');
  assert.equal(c.panel().battle.defenders, 2);
  assert.deepEqual(c.moveShipAction(), { kind: 'move_ship', ship: 3, to: 2 });
  assert.equal(c.cancel(), true);
  assert.equal(c.panel().kind, 'ship');
  // Clicking the sea again cycles to the next ship, then deselects.
  assert.equal(c.clickSea(0).kind, 'select');
  assert.equal(c.ship, 4);
  assert.deepEqual(c.highlight().targets.sort(), [1, 7]);
  // Territory 1 is both a load source and an unload target: a load panel offering both.
  assert.equal(c.click(1).kind, 'target');
  let pn = c.panel();
  assert.equal(pn.kind, 'load');
  assert.equal(pn.max, 1);
  assert.equal(pn.unload, true);
  assert.deepEqual(c.loadAction(5), { kind: 'load', ship: 4, from: 1, count: 1 });
  assert.deepEqual(c.unloadAction(), { kind: 'unload', ship: 4, to: 1 });
  assert.equal(c.click(7).kind, 'target');
  pn = c.panel();
  assert.equal(pn.kind, 'unload');
  assert.equal(pn.landing.defenders, 3);
  assert.deepEqual(c.unloadAction(), { kind: 'unload', ship: 4, to: 7 });
  // Clicking a land attack source drops the ship and selects the source.
  assert.equal(c.click(2).kind, 'deselect');
  assert.equal(c.ship, null);
  c.selectShip(4);
  assert.equal(c.click(9).kind, 'deselect');
  assert.equal(c.ship, null);
  c.selectShip(3);
  assert.equal(c.clickSea(0).kind, 'select');
  assert.equal(c.clickSea(0).kind, 'deselect');
  for (const a of [{ kind: 'move_ship', ship: 3, to: 2 }, { kind: 'load', ship: 4, from: 1, count: 1 }, { kind: 'unload', ship: 4, to: 7 }]) assert.equal(c.validate(a), null);
  assert.equal(c.validate({ kind: 'move_ship', ship: 9, to: 1 }), 'the ship cannot sail there');
  assert.equal(c.validate({ kind: 'load', ship: 4, from: 1, count: 2 }), 'load 1 to 1');
  assert.equal(c.validate({ kind: 'unload', ship: 3, to: 1 }), 'cannot unload there');
});

test('naval: the selected ship stays selected after it moves', () => {
  const c = new Controller();
  c.setPrompt(navalAttack);
  c.selectShip(4);
  const moved = structuredClone(navalAttack);
  Object.assign(moved.ships[1], { zone: 1, moves_left: 1, load: [] });
  c.setPrompt(moved, { keep: true });
  assert.equal(c.ship, 4);
  assert.equal(c.sea, 1);
  // Without moves, loads or unloads it can't stay selected.
  const done = structuredClone(moved);
  Object.assign(done.ships[1], { moves: [], unload: [] });
  c.setPrompt(done, { keep: true });
  assert.equal(c.ship, null);
});

test('naval reinforce: build ships in highlighted seas', () => {
  const p = { seat: 0, phase: 'reinforce', turn: 2, round: 1, pool: 4, hand: [], place: { territories: [3], max: 4 }, trade: { sets: [], forced: false },
    build: { fleet_cost: 3, transport_cost: 2, zones: [{ zone: 1, kinds: ['fleet', 'transport'], sinks: 0 }, { zone: 4, kinds: ['fleet', 'transport'], sinks: 2 }] } };
  const c = new Controller();
  c.setPrompt(p);
  assert.deepEqual(c.highlight().seas, { selectable: [1, 4], selected: null, targets: [] });
  assert.equal(c.clickSea(2).kind, 'ignored');
  assert.equal(c.clickSea(4).kind, 'select');
  assert.deepEqual(c.panel(), { kind: 'build', zone: 4, options: [{ kind: 'fleet', cost: 3 }, { kind: 'transport', cost: 2 }], sinks: 2, pool: 4 });
  assert.deepEqual(c.buildAction('fleet'), { kind: 'build', zone: 4, ship_kind: 'fleet' });
  // Selecting a territory replaces the sea selection, and vice versa.
  c.click(3);
  assert.equal(c.panel().kind, 'place');
  c.clickSea(1);
  assert.equal(c.panel().kind, 'build');
  assert.equal(c.sel, null);
  // After building, the sea stays selected while a ship is still affordable there.
  c.setPrompt({ ...p, pool: 2, place: { territories: [3], max: 2 }, build: { ...p.build, zones: [{ zone: 1, kinds: ['transport'], sinks: 0 }] } }, { keep: true });
  assert.deepEqual(c.panel().options, [{ kind: 'transport', cost: 2 }]);
  assert.equal(c.buildAction('fleet'), null);
  assert.equal(c.validate({ kind: 'build', zone: 1, ship_kind: 'fleet' }), 'cannot afford a fleet');
  assert.equal(c.validate({ kind: 'build', zone: 4, ship_kind: 'transport' }), 'cannot build in that sea');
  c.setPrompt({ ...p, pool: 1, place: { territories: [3], max: 1 }, build: undefined }, { keep: true });
  assert.equal(c.sea, null);
  assert.equal(c.highlight().seas, undefined, 'no seas highlight without ships or builds');
});

test('recorded prompts: every action built through the controller is valid', () => {
  assert.ok(prompts.length > 20);
  const modes = new Set(prompts.map(promptMode));
  for (const m of ['setup', 'place', 'attack', 'occupy', 'fortify']) assert.ok(modes.has(m), m);
  const rand = rng(3);
  for (const p of prompts) {
    for (let i = 0; i < 40; i++) {
      const { action, ctl } = randomAction(p, rand);
      assert.ok(action, `no action for ${p.phase}`);
      assert.equal(ctl.validate(action), null, `${JSON.stringify(action)} in ${p.phase}`);
    }
  }
});

test('hot-seat cover rule', () => {
  const a1 = { seat: 0, turn: 1, phase: 'reinforce' };
  const a1b = { seat: 0, turn: 1, phase: 'attack' };
  const a4 = { seat: 0, turn: 4, phase: 'reinforce' };
  const b2 = { seat: 2, turn: 2, phase: 'reinforce' };
  const setup = { seat: 2, turn: 0, phase: 'setup_place' };
  assert.equal(turnKey(a1), '0:1');
  const two = { humans: 2 };
  assert.equal(needsCover({ prompt: a1, revealedKey: null, ...two }), true, 'first human turn');
  assert.equal(needsCover({ prompt: a1b, revealedKey: '0:1', ...two }), false, 'same turn');
  assert.equal(needsCover({ prompt: b2, revealedKey: '0:1', ...two }), true, 'other human');
  assert.equal(needsCover({ prompt: a4, revealedKey: '0:1', ...two }), true, 'same human, new turn');
  assert.equal(needsCover({ prompt: setup, revealedKey: null, ...two }), false, 'no cover in setup');
  assert.equal(needsCover({ prompt: a1, revealedKey: 'setup', ...two }), true, 'first turn after setup');
  for (const p of [a1, a4, b2, setup]) assert.equal(needsCover({ prompt: p, revealedKey: null, humans: 1 }), false, 'one human: never');
  assert.equal(needsCover({ prompt: null, revealedKey: null }), false);
});

test('AI playback hold times', () => {
  const sail = { phase: 'attack', action: { kind: 'move_ship' }, events: [{ kind: 'ship_moved' }] };
  const seaBattle = { phase: 'attack', action: { kind: 'move_ship' }, events: [{ kind: 'ship_moved' }, { kind: 'naval_battle' }] };
  const landing = { phase: 'attack', action: { kind: 'unload' }, events: [{ kind: 'landed', conquered: true }] };
  assert.equal(holdTime(sail, 700), 700, 'ship moves at the pace of land moves');
  assert.ok(holdTime(seaBattle, 700) > 700 && holdTime(landing, 700) > holdTime(seaBattle, 700));
  const blitz = { phase: 'attack', action: { kind: 'blitz' }, events: [{ kind: 'battle' }] };
  const conquest = { phase: 'attack', action: { kind: 'blitz' }, events: [{ kind: 'battle' }, { kind: 'conquered' }] };
  const place = { phase: 'reinforce', action: { kind: 'place' }, events: [] };
  const end = { phase: 'attack', action: { kind: 'end_attack' }, events: [] };
  const setup = { phase: 'setup_place', action: { kind: 'place' }, events: [] };
  assert.equal(holdTime(blitz, 700), 700);
  assert.ok(holdTime(conquest, 700) > 700 && holdTime(conquest, 700) <= 1000, 'conquests stay longer');
  assert.ok(holdTime(place, 700) < 700 && holdTime(end, 700) < holdTime(place, 700));
  assert.ok(holdTime(setup, 700) < 200);
  for (const l of [blitz, conquest, place, end, setup]) assert.equal(holdTime(l, 0), 0, 'instant');
});

test('odds match known values', () => {
  const d32 = rollDistribution(3, 2);
  const p = Object.fromEntries(d32.map((o) => [`${o.al}${o.dl}`, o.p]));
  assert.ok(Math.abs(p['02'] - 2890 / 7776) < 1e-12);
  assert.ok(Math.abs(p['11'] - 2611 / 7776) < 1e-12);
  assert.ok(Math.abs(p['20'] - 2275 / 7776) < 1e-12);
  assert.ok(Math.abs(rollDistribution(1, 1).find((o) => o.dl === 1).p - 15 / 36) < 1e-12);
  const o = new BattleOdds();
  assert.equal(o.pWin(5, 0), 1);
  assert.equal(o.pWin(0, 3), 0);
  assert.ok(Math.abs(o.pWin(1, 1) - 15 / 36) < 1e-12);
  // Monotone in attackers and defenders; 10 v 10 favours the attacker slightly.
  assert.ok(o.pWin(10, 10) > 0.5 && o.pWin(10, 10) < 0.7);
  assert.ok(o.pWin(11, 10) > o.pWin(10, 10) && o.pWin(10, 11) < o.pWin(10, 10));
  const [ea, ed] = o.expectedSurvivors(10, 3);
  assert.ok(ea > 7 && ea < 10 && ed < 0.2);
  assert.ok(o.pWin(1000, 900) > 0.5); // beyond the table
});

test('presets build specs; matching is the inverse', () => {
  for (const p of PRESETS) {
    const s = presetSpec(p.id, 250);
    assert.equal(matchPreset(s, 250), p.id);
  }
  assert.equal(presetSpec('mcts-strong', 300), 'mcts:selection=puct,rollout_policy=greedy,eval=learned,time_ms=300');
  assert.equal(presetSpec('hahn-best'), 'hahn:supply=border,attack=high,reinforce=border');
  assert.equal(matchPreset('greedy:attack_threshold=0.7'), 'custom');
  assert.ok(usesTime('mcts') && !usesTime('greedy'));
});

test('live server: hot-seat games through the controller, nothing rejected', { skip: !process.env.PLAY_URL }, async () => {
  const URL_ = process.env.PLAY_URL;
  const post = async (path, body) => (await fetch(URL_ + path, { method: 'POST', body: JSON.stringify(body) })).json();
  const rand = rng(99);
  for (const rules of [{ max_rounds: 30 }, { max_rounds: 30, setup: 'deal_and_place', card_bonus: 'fixed' }]) {
    let v = await post('/api/new', { map: 'maps/gen-1-42.json', seed: 5, rules,
      seats: [{ type: 'human', name: 'A' }, { type: 'human', name: 'B' }, { type: 'ai', spec: 'greedy' }] });
    const sid = v.session;
    let n = 0;
    while (!v.finished) {
      const { action } = randomAction(v.prompt, rand);
      v = await post('/api/action', { session: sid, action, seat: v.prompt.seat, prompt_id: v.prompt_id, since: v.total });
      assert.equal(v.accepted, true, `${JSON.stringify(action)}: ${v.rejected}`);
      n++;
    }
    assert.equal(v.error, null);
    assert.ok(n > 50);
  }
});

test('live server: naval games through the controller, nothing rejected', { skip: !process.env.PLAY_URL }, async () => {
  const URL_ = process.env.PLAY_URL;
  const post = async (path, body) => (await fetch(URL_ + path, { method: 'POST', body: JSON.stringify(body) })).json();
  const rand = rng(17);
  const games = [
    { map: 'maps/twin-seas-naval.json', seed: 3, rules: { max_rounds: 25 },
      seats: [{ type: 'human', name: 'A' }, { type: 'human', name: 'B' }, { type: 'ai', spec: 'greedy' }] },
    { map: 'maps/archipelago-8x5-1.json', seed: 8, rules: { max_rounds: 20, setup: 'deal_regions' },
      seats: [{ type: 'human', name: 'A' }, { type: 'ai', spec: 'greedy' }, { type: 'ai', spec: 'wolf' }, { type: 'human', name: 'B' }] },
  ];
  const kinds = {};
  for (const game of games) {
    let v = await post('/api/new', game);
    assert.ok(v.session, JSON.stringify(v));
    const sid = v.session;
    let n = 0;
    while (!v.finished) {
      const { action } = randomAction(v.prompt, rand);
      v = await post('/api/action', { session: sid, action, seat: v.prompt.seat, prompt_id: v.prompt_id, since: v.total });
      assert.equal(v.accepted, true, `${JSON.stringify(action)}: ${v.rejected}`);
      kinds[action.kind] = (kinds[action.kind] || 0) + 1;
      n++;
    }
    assert.equal(v.error, null);
    assert.ok(n > 50);
  }
  for (const k of ['build', 'load', 'move_ship', 'unload']) assert.ok(kinds[k] > 0, `no ${k}: ${JSON.stringify(kinds)}`);
});
