#!/usr/bin/env node
// Synthesises a plausible, internally consistent game log (docs/log-format.md v1)
// for a map file. This is a throwaway stand-in until the Rust engine writes real
// logs; it implements just enough simplified Risk rules to produce sensible events.
//
// Usage:
//   node viewer/samples/make-sample.mjs [--map maps/twin-seas.json] [--out viewer/samples/sample-game.jsonl]
//                                       [--players 4] [--seed 7] [--turn-limit 300]
//
// Paths are resolved relative to the repository root.

import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

function parseArgs(argv) {
  const opts = { map: 'maps/twin-seas.json', out: 'viewer/samples/sample-game.jsonl', players: 4, seed: 7, turnLimit: 300 };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i], v = argv[i + 1];
    if (a === '--map') { opts.map = v; i++; }
    else if (a === '--out') { opts.out = v; i++; }
    else if (a === '--players') { opts.players = Number(v); i++; }
    else if (a === '--seed') { opts.seed = Number(v); i++; }
    else if (a === '--turn-limit') { opts.turnLimit = Number(v); i++; }
    else if (a === '--help' || a === '-h') {
      console.log('node viewer/samples/make-sample.mjs [--map P] [--out P] [--players N] [--seed N] [--turn-limit N]');
      process.exit(0);
    }
  }
  return opts;
}

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const AGENTS = [
  { agent: 'greedy', config: { attack_threshold: 0.6 } },
  { agent: 'mcts', config: { iterations: 2000, backup: 'paranoid' } },
  { agent: 'aggressive', config: { attack_threshold: 0.4 } },
  { agent: 'passive', config: { attack_threshold: 0.85 } },
  { agent: 'random', config: {} },
  { agent: 'greedy', config: { attack_threshold: 0.7 } },
];
const CARD_KINDS = ['infantry', 'cavalry', 'artillery'];
const TRADE_VALUES = [4, 6, 8, 10, 12, 15];

export function generate({ map, mapFile = 'maps/twin-seas.json', players: nPlayers = 4, seed = 7, turnLimit = 300 }) {
  const rng = mulberry32(seed);
  const randInt = (n) => Math.floor(rng() * n);
  const T = map.territories.length;
  const adj = Array.from({ length: T }, () => []);
  for (const [a, b] of map.adjacency) { adj[a].push(b); adj[b].push(a); }
  const regionOf = map.territories.map((t) => t.region);
  const name = (t) => map.territories[t].name;
  const regionMembers = map.regions.map((r) => map.territories.filter((t) => t.region === r.id).map((t) => t.id));

  const players = Array.from({ length: nPlayers }, (_, i) => {
    const a = AGENTS[i % AGENTS.length];
    return { seat: i, name: `${a.agent}#${i}`, agent: a.agent, config: a.config };
  });

  // Deck: one card per territory plus two wilds.
  const deck = map.territories.map((t, i) => ({ territory: t.id, kind: CARD_KINDS[i % 3] }));
  deck.push({ territory: null, kind: 'wild' }, { territory: null, kind: 'wild' });
  for (let i = deck.length - 1; i > 0; i--) { const j = randInt(i + 1); [deck[i], deck[j]] = [deck[j], deck[i]]; }

  // Deal territories.
  const order = [...Array(T).keys()];
  for (let i = T - 1; i > 0; i--) { const j = randInt(i + 1); [order[i], order[j]] = [order[j], order[i]]; }
  const owner = new Array(T), armies = new Array(T).fill(1);
  order.forEach((t, i) => { owner[t] = i % nPlayers; });

  const lines = [];
  lines.push({
    type: 'header', version: 1, ruleset: 'risk', map_id: map.id, map_file: mapFile, seed,
    rules: { initial_armies: 'classic', blitz: true, card_values: TRADE_VALUES, fortify: 'adjacent', turn_limit: turnLimit },
    players,
  });
  lines.push({ type: 'setup', owner: [...owner], armies: [...armies], current: 0, phase: 'setup_place' });

  const hands = Array.from({ length: nPlayers }, () => []);
  const alive = new Array(nPlayers).fill(true);
  let tradeCount = 0;
  let seq = 0;

  const terrCount = (p) => owner.filter((o) => o === p).length;
  const armyCount = (p) => armies.reduce((s, a, t) => s + (owner[t] === p ? a : 0), 0);
  const income = (p) => {
    if (!alive[p]) return 0;
    let inc = Math.max(3, Math.floor(terrCount(p) / 3));
    map.regions.forEach((r, i) => { if (regionMembers[i].every((t) => owner[t] === p)) inc += r.bonus; });
    return inc;
  };
  const borderThreat = (t) => adj[t].reduce((s, n) => s + (owner[n] !== owner[t] ? armies[n] : 0), 0);
  const actionText = (a) => {
    switch (a.kind) {
      case 'place': return `place ${a.count} on ${name(a.territory)}`;
      case 'blitz': return `blitz ${name(a.to)} from ${name(a.from)}`;
      case 'attack': return `attack ${name(a.to)} from ${name(a.from)} (${a.dice} dice)`;
      case 'fortify': return `fortify ${a.count} ${name(a.from)} → ${name(a.to)}`;
      default: return a.kind;
    }
  };

  function emit(turn, round, player, phase, action, events, decision) {
    const line = { type: 'action', seq: seq++, turn, round, player, phase, action, events };
    if (decision) line.decision = decision;
    lines.push(line);
    return line;
  }

  // Win probability heuristic (not exact; good enough for plausible decision traces).
  const pWin = (att, def) => Math.max(0.02, Math.min(0.98, 1 / (1 + Math.exp(-(att - 1 - def) * 0.7 + 0.2))));

  function rollBattle(att, def) {
    const ad = Math.min(3, att - 1), dd = Math.min(2, def);
    const ar = Array.from({ length: ad }, () => 1 + randInt(6)).sort((a, b) => b - a);
    const dr = Array.from({ length: dd }, () => 1 + randInt(6)).sort((a, b) => b - a);
    let al = 0, dl = 0;
    for (let i = 0; i < Math.min(ad, dd); i++) { if (ar[i] > dr[i]) dl++; else al++; }
    return [al, dl];
  }

  // ---- setup placement: each seat places one army at a time, round robin ----
  const startArmies = { 2: 30, 3: 18, 4: 14, 5: 11, 6: 9 }[nPlayers] ?? 10;
  const pool = players.map((p) => startArmies - terrCount(p.seat));
  let cur = 0;
  while (pool.some((x) => x > 0)) {
    if (pool[cur] > 0) {
      const mine = owner.map((o, t) => (o === cur ? t : -1)).filter((t) => t >= 0);
      mine.sort((a, b) => borderThreat(b) - borderThreat(a) || a - b);
      const t = rng() < 0.7 ? mine[0] : mine[randInt(mine.length)];
      armies[t] += 1; pool[cur] -= 1;
      emit(0, 0, cur, 'setup_place', { kind: 'place', territory: t, count: 1 },
        [{ kind: 'placed', player: cur, territory: t, count: 1, source: 'pool' }]);
    }
    cur = (cur + 1) % nPlayers;
  }

  // ---- main game ----
  let turn = 0, round = 0, gameOver = false;
  let current = 0;

  function findSet(hand) {
    // returns indices of a valid set, or null
    const n = hand.length;
    for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) for (let k = j + 1; k < n; k++) {
      const ks = [hand[i].kind, hand[j].kind, hand[k].kind];
      const wild = ks.filter((x) => x === 'wild').length;
      const real = ks.filter((x) => x !== 'wild');
      if (wild > 0 || new Set(real).size === 1 || new Set(real).size === 3) return [i, j, k];
    }
    return null;
  }

  function tradeCards(p, phase, events) {
    const idx = findSet(hands[p]);
    const cards = idx.map((i) => hands[p][i]);
    const value = TRADE_VALUES[Math.min(tradeCount, TRADE_VALUES.length - 1)] + Math.max(0, tradeCount - 5) * 5;
    tradeCount++;
    hands[p] = hands[p].filter((_, i) => !idx.includes(i));
    deck.unshift(...cards); // traded cards go to the bottom of the deck
    events.push({ kind: 'cards_traded', player: p, cards, armies: value });
    const bonusCard = cards.find((c) => c.territory !== null && owner[c.territory] === p);
    if (bonusCard) {
      armies[bonusCard.territory] += 2;
      events.push({ kind: 'placed', player: p, territory: bonusCard.territory, count: 2, source: 'card_bonus' });
    }
    const decision = turn % 3 === 0 ? {
      agent: players[p].name,
      summary: `Trade ${cards.map((c) => c.kind).join('/')} for ${value} armies${bonusCard ? ` (+2 on ${name(bonusCard.territory)})` : ''}`,
      candidates: [{ action: { kind: 'trade_cards', cards: idx }, score: value, note: phase === 'forced_trade' ? 'forced: 5+ cards' : 'best set' }],
    } : null;
    emit(turn, round, p, phase, { kind: 'trade_cards', cards: idx }, events, decision);
    return value;
  }

  function placeArmies(p, total, phase, carryEvents) {
    let events = carryEvents;
    while (total > 0) {
      const mine = owner.map((o, t) => (o === p ? t : -1)).filter((t) => t >= 0);
      const scored = mine.map((t) => ({ t, s: borderThreat(t) / (armies[t] + 1) + (adj[t].some((n) => owner[n] !== p) ? 1 : 0) + rng() * 0.3 }))
        .sort((a, b) => b.s - a.s);
      const t = scored[0].t;
      const count = Math.min(total, 1 + randInt(Math.min(total, 4)));
      armies[t] += count; total -= count;
      events.push({ kind: 'placed', player: p, territory: t, count, source: 'pool' });
      let decision = null;
      if (p <= 1 || rng() < 0.15) {
        decision = {
          agent: players[p].name,
          summary: `Reinforce ${name(t)}: border threat ${borderThreat(t)} vs ${armies[t] - count} armies`,
          candidates: scored.slice(0, 4).map((c, i) => ({
            action: { kind: 'place', territory: c.t, count },
            score: Math.round(c.s * 100) / 100,
            ...(i === 0 ? { note: 'highest threat ratio' } : {}),
          })),
          stats: { time_us: 30 + randInt(90) },
        };
      }
      emit(turn, round, p, phase, { kind: 'place', territory: t, count }, events, decision);
      events = [];
    }
  }

  function attackOptions(p) {
    const opts = [];
    owner.forEach((o, from) => {
      if (o !== p || armies[from] < 2) return;
      for (const to of adj[from]) {
        if (owner[to] === p) continue;
        const pw = pWin(armies[from], armies[to]);
        const region = regionOf[to];
        const completes = regionMembers[region].every((t) => t === to || owner[t] === p);
        const score = pw * (1 + (completes ? map.regions[region].bonus * 0.5 : 0)) + (terrCount(owner[to]) === 1 ? 2 : 0);
        opts.push({ from, to, pw, completes, score });
      }
    });
    return opts.sort((a, b) => b.score - a.score);
  }

  function makePlan(p, best) {
    const region = regionOf[best.to];
    const rname = map.regions[region].name;
    const missing = regionMembers[region].filter((t) => owner[t] !== p);
    return {
      label: `Take ${rname}`,
      detail: `${missing.length} territories missing, bonus +${map.regions[region].bonus}`,
      children: [
        {
          label: `Theatre: ${rname}`,
          children: missing.map((t) => ({
            label: `Capture ${name(t)}`,
            detail: `${armies[t]} defenders, owner ${players[owner[t]].name}`,
            children: adj[t].filter((n) => owner[n] === p).slice(0, 2).map((n) => ({ label: `stage from ${name(n)} (${armies[n]})` })),
          })),
        },
        { label: 'Defend borders', detail: 'hold reserves on threatened frontier', children: [] },
      ],
    };
  }

  // MCTS-style trace: a principal variation spanning several turns and players, plus alternatives.
  function mctsPlan(p, best, iterations) {
    const turnsAhead = 2 + randInt(3);
    const chain = [];
    let visits = Math.floor(iterations * (0.35 + rng() * 0.3));
    let q = 0.45 + rng() * 0.3;
    chain.push({ label: `T${turn} ${players[p].name}: blitz ${name(best.to)} from ${name(best.from)}`, detail: `visits ${visits} · Q ${q.toFixed(2)}`, player: p, turn });
    const live = players.map((x) => x.seat).filter((s) => alive[s]);
    let seatIdx = live.indexOf(p);
    for (let k = 1; k <= turnsAhead; k++) {
      seatIdx = (seatIdx + 1) % live.length;
      const s = live[seatIdx];
      const own = owner.map((o, t) => (o === s ? t : -1)).filter((t) => t >= 0);
      const plies = 1 + randInt(2);
      for (let j = 0; j < plies && own.length; j++) {
        visits = Math.max(1, Math.floor(visits * (0.4 + rng() * 0.4)));
        q = Math.min(0.99, Math.max(0.01, q + (rng() - 0.5) * 0.1));
        const from = own[randInt(own.length)];
        const targets = adj[from].filter((n) => owner[n] !== s);
        const label = targets.length && rng() < 0.7
          ? `T${turn + k} ${players[s].name}: blitz ${name(targets[randInt(targets.length)])} from ${name(from)}`
          : `T${turn + k} ${players[s].name}: place ${2 + randInt(4)} on ${name(from)}`;
        chain.push({ label, detail: `visits ${visits} · Q ${q.toFixed(2)}`, player: s, turn: turn + k });
      }
    }
    // Nest the chain: each node's only child is the next move.
    for (let i = chain.length - 2; i >= 0; i--) chain[i].children = [chain[i + 1]];
    const alts = attackOptions(p).slice(1, 3).map((o) => ({
      label: `blitz ${name(o.to)} from ${name(o.from)}`,
      detail: `visits ${Math.floor(iterations * rng() * 0.2)} · Q ${(o.pw * 0.6).toFixed(2)}`,
      children: [],
    }));
    return {
      plan: {
        label: 'Search tree',
        detail: `${iterations} iterations, ${turnsAhead} turns ahead`,
        children: [
          { label: 'Principal variation', detail: `${chain.length} plies`, children: [chain[0]] },
          ...(alts.length ? [{ label: 'Alternatives at root', children: alts }] : []),
        ],
      },
      stats: { iterations, tree_depth: chain.length + randInt(3), turns_ahead: turnsAhead, nodes: iterations * (3 + randInt(4)), best_visits: chain[0] ? Number(chain[0].detail.split(' ')[1]) : 0, value: Math.round(q * 1000) / 1000, time_us: iterations * (40 + randInt(30)) },
    };
  }

  function eliminate(victim, by, events) {
    alive[victim] = false;
    const taken = hands[victim].length;
    hands[by].push(...hands[victim]);
    hands[victim] = [];
    events.push({ kind: 'eliminated', player: victim, by, cards_taken: taken });
  }

  function checkGameOver(events) {
    if (alive.filter(Boolean).length === 1) {
      events.push({ kind: 'game_over', reason: 'conquest' });
      gameOver = true;
    }
  }

  function playTurn(p) {
    turn++;
    let reinf = income(p);
    // Like the Rust engine, turn_started is a consequence of the previous decision (the one that
    // ended the last turn, or the final setup placement), so it goes on that action's events.
    const tsEvent = { kind: 'turn_started', player: p, turn, round, reinforcements: reinf };
    const prevAction = lines.findLast((l) => l.type === 'action');
    if (prevAction) prevAction.events.push(tsEvent);
    let events = [];
    // Trade cards if possible (forced with 5+).
    if (hands[p].length >= 3 && findSet(hands[p]) && (hands[p].length >= 5 || rng() < 0.6)) {
      reinf += tradeCards(p, 'reinforce', events);
      events = [];
    }
    placeArmies(p, reinf, 'reinforce', events);

    // Attacks.
    const style = players[p].config.attack_threshold ?? 0.6;
    let conqueredAny = false;
    let attacks = 0;
    while (!gameOver && attacks < 30) {
      const opts = attackOptions(p);
      const best = opts[0];
      const withDecision = p <= 1 || rng() < 0.1;
      if (!best || best.pw < style) {
        const decision = withDecision ? {
          agent: players[p].name,
          summary: best ? `Stop attacking: best option ${actionText({ kind: 'blitz', ...best })} has P(win)=${best.pw.toFixed(2)} < ${style}` : 'No attack possible',
          candidates: [{ action: { kind: 'end_attack' }, score: 0 }, ...opts.slice(0, 3).map((o) => ({ action: { kind: 'blitz', from: o.from, to: o.to }, score: Math.round((o.score - 1) * 100) / 100, note: `P(win)=${o.pw.toFixed(2)}` }))],
          stats: { time_us: 50 + randInt(200), nodes: p === 1 ? 2000 : 0 },
        } : null;
        emit(turn, round, p, 'attack', { kind: 'end_attack' }, [], decision);
        break;
      }
      attacks++;
      const useBlitz = rng() < 0.75;
      const defender = owner[best.to];
      const events = [];
      let action;
      if (useBlitz) {
        action = { kind: 'blitz', from: best.from, to: best.to };
        let al = 0, dl = 0, rolls = 0;
        while (armies[best.from] - al > 1 && armies[best.to] - dl > 0) {
          const [a, d] = rollBattle(armies[best.from] - al, armies[best.to] - dl);
          al += a; dl += d; rolls++;
        }
        armies[best.from] -= al; armies[best.to] -= dl;
        events.push({ kind: 'battle', from: best.from, to: best.to, attacker_losses: al, defender_losses: dl, rolls });
      } else {
        const dice = Math.min(3, armies[best.from] - 1);
        action = { kind: 'attack', from: best.from, to: best.to, dice };
        const [a, d] = rollBattle(armies[best.from], armies[best.to]);
        armies[best.from] -= a; armies[best.to] -= d;
        events.push({ kind: 'battle', from: best.from, to: best.to, attacker_losses: a, defender_losses: d, rolls: 1 });
      }
      const conquered = armies[best.to] === 0;
      if (conquered) {
        owner[best.to] = p;
        conqueredAny = true;
        events.push({ kind: 'conquered', player: p, from: best.from, to: best.to, previous_owner: defender });
        if (terrCount(defender) === 0) eliminate(defender, p, events);
        checkGameOver(events);
      }
      const decision = withDecision ? {
        agent: players[p].name,
        summary: `${actionText(action)}: P(win)=${best.pw.toFixed(2)}${best.completes ? `, completes ${map.regions[regionOf[best.to]].name} (+${map.regions[regionOf[best.to]].bonus})` : ''}`,
        candidates: [
          ...opts.slice(0, 4).map((o, i) => ({
            action: { kind: useBlitz ? 'blitz' : 'attack', from: o.from, to: o.to, ...(useBlitz ? {} : { dice: Math.min(3, armies[o.from] - 1) }) },
            score: Math.round(o.score * 100) / 100,
            note: `P(win)=${o.pw.toFixed(2)}${o.completes ? ', region bonus' : ''}${i === 0 ? '' : ''}`,
          })),
          { action: { kind: 'end_attack' }, score: 0 },
        ],
        ...(players[p].agent === 'mcts' ? mctsPlan(p, best, players[p].config.iterations ?? 2000) : {
          plan: makePlan(p, best),
          stats: { time_us: 100 + randInt(400), nodes: 0 },
        }),
      } : null;
      emit(turn, round, p, 'attack', action, events, decision);
      if (gameOver) return;

      if (conquered) {
        // Occupy.
        const avail = armies[best.from] - 1;
        const minMove = Math.min(avail, useBlitz ? 1 : action.dice);
        const count = Math.max(minMove, Math.min(avail, Math.ceil(avail * (0.5 + rng() * 0.5))));
        armies[best.from] -= count; armies[best.to] += count;
        emit(turn, round, p, 'occupy', { kind: 'occupy', count },
          [{ kind: 'moved', player: p, from: best.from, to: best.to, count }]);
        // Forced trade after taking an eliminated player's cards.
        while (hands[p].length >= 5 && findSet(hands[p])) {
          const value = tradeCards(p, 'forced_trade', []);
          placeArmies(p, value, 'place_after_trade', []);
        }
      }
    }

    // Fortify: move from the safest interior territory to the most threatened neighbour.
    let best = null;
    owner.forEach((o, from) => {
      if (o !== p || armies[from] < 2) return;
      for (const to of adj[from]) {
        if (owner[to] !== p) continue;
        const gain = borderThreat(to) - borderThreat(from);
        if (gain > 0 && (!best || gain > best.gain)) best = { from, to, gain };
      }
    });
    const endEvents = [];
    if (conqueredAny && deck.length) {
      const card = deck.pop();
      hands[p].push(card);
      endEvents.push({ kind: 'card_drawn', player: p, card });
    }
    if (best && rng() < 0.8) {
      const count = Math.max(1, Math.floor((armies[best.from] - 1) * 0.7));
      armies[best.from] -= count; armies[best.to] += count;
      const ev = [{ kind: 'moved', player: p, from: best.from, to: best.to, count }, ...endEvents];
      const decision = p === 0 ? { agent: players[p].name, summary: `Fortify ${name(best.to)} (threat gain ${best.gain})` } : null;
      emit(turn, round, p, 'fortify', { kind: 'fortify', from: best.from, to: best.to, count }, ev, decision);
    } else {
      emit(turn, round, p, 'fortify', { kind: 'end_turn' }, endEvents);
    }
  }

  function turnEnd(p) {
    lines.push({
      type: 'turn_end', turn, round, player: p,
      territories: players.map((x) => terrCount(x.seat)),
      armies: players.map((x) => armyCount(x.seat)),
      cards: hands.map((h) => h.length),
      income: players.map((x) => income(x.seat)),
      alive: [...alive],
    });
  }

  current = 0;
  round = 1;
  while (!gameOver && turn < turnLimit) {
    if (alive[current]) {
      playTurn(current);
      turnEnd(current);
    }
    const next = (current + 1) % nPlayers;
    if (next <= current && !gameOver) round++;
    current = next;
  }

  // Result.
  let placements;
  if (gameOver) {
    const winner = alive.indexOf(true);
    // Losers ordered by elimination (last eliminated places higher).
    const elimOrder = [];
    for (const l of lines) if (l.type === 'action') for (const e of l.events) if (e.kind === 'eliminated') elimOrder.push(e.player);
    placements = [winner, ...elimOrder.reverse()];
    lines.push({ type: 'result', reason: 'conquest', winner, placements, turns: turn, rounds: round });
  } else {
    const lastAction = lines.filter((l) => l.type === 'action').at(-1);
    lastAction.events.push({ kind: 'game_over', reason: 'turn_limit' });
    placements = players.map((x) => x.seat).sort((a, b) => terrCount(b) - terrCount(a) || armyCount(b) - armyCount(a));
    lines.push({ type: 'result', reason: 'turn_limit', winner: null, placements, turns: turn, rounds: round });
  }
  return lines;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const opts = parseArgs(process.argv.slice(2));
  const map = JSON.parse(readFileSync(resolve(ROOT, opts.map), 'utf8'));
  const lines = generate({ map, mapFile: opts.map, players: opts.players, seed: opts.seed, turnLimit: opts.turnLimit });
  writeFileSync(resolve(ROOT, opts.out), lines.map((l) => JSON.stringify(l)).join('\n') + '\n');
  const actions = lines.filter((l) => l.type === 'action').length;
  const res = lines.at(-1);
  console.log(`wrote ${opts.out}: ${lines.length} lines, ${actions} actions, ${res.turns} turns, result ${res.reason}, placements ${res.placements}`);
}
