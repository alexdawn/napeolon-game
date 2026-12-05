// PURE: group actions into turns, and combine one turn's actions into map "marks" (a trail).
// No DOM access, so this can be unit tested with node.
import { navalTrailEvent, navalMarkLabel, navalSummaryParts } from './naval.js';
import { armyTrailEvent, armyMarkLabel, armySummaryParts } from './armies.js';

/**
 * Split actions into turns. A turn is a run of actions with the same `turn` value
 * (and, outside setup, the same player). All setup actions (turn 0) form one group.
 * @returns {{starts: number[], groupOf: Int32Array, range: (g:number)=>[number, number]}}
 */
export function turnGroups(actions) {
  const starts = [];
  const groupOf = new Int32Array(actions.length);
  for (let i = 0; i < actions.length; i++) {
    const a = actions[i], p = actions[i - 1];
    if (i === 0 || a.turn !== p.turn || (a.turn !== 0 && a.player !== p.player)) starts.push(i);
    groupOf[i] = starts.length - 1;
  }
  return {
    starts,
    groupOf,
    range(g) { return [starts[g], g + 1 < starts.length ? starts[g + 1] : actions.length]; },
  };
}

/** "1–3, 5, 7–8" from a sorted list of step numbers. */
export function formatSteps(steps) {
  const out = [];
  for (let i = 0; i < steps.length; i++) {
    let j = i;
    while (j + 1 < steps.length && steps[j + 1] === steps[j] + 1) j++;
    out.push(j === i ? String(steps[i]) : j === i + 1 ? `${steps[i]}, ${steps[j]}` : `${steps[i]}–${steps[j]}`);
    i = j;
  }
  return out.join(', ');
}

/** Step label for the map: formatSteps, shortened to "first…last" when it would be long. */
export function stepsLabel(steps) {
  const full = formatSteps(steps);
  return full.length > 9 && steps.length > 2 ? `${steps[0]}…${steps[steps.length - 1]}` : full;
}

const ATTACK_KINDS = new Set(['attack', 'blitz']);

/**
 * Combine actions[from..to) into marks. Step numbers count from `turnStart` (step 1 = first action of
 * the turn) so they are stable whichever slice of the turn is drawn.
 *
 * Mark types:
 *  - place:   {territory, total, parts:[{idx, step, count, source}]}
 *  - attack:  {from, to, count (attack actions), attackerLosses, defenderLosses, conquered, blitz,
 *              moved (armies moved in, via occupy or forced move), outcome: conquered|repelled|partial}
 *  - move:    {from, to, total}   (a moved event not tied to an attack on the same pair)
 *  - fortify: {from, to, total}
 * Naval marks (build, sail, load, unload, landing, sea_battle) are documented in naval.js
 * navalTrailEvent; sea ids are flagged with `fromSea`/`toSea`, or given as `zone`.
 * `fade`: 'strong' (older steps fade a lot) or 'soft' (finished-turn summaries).
 * Every mark: {key, type, player, idxs[], steps[], state: past|current|future, emphasis 0..1, slot}
 * `slot` numbers marks drawn between the same two territories, so they can be offset.
 */
export function buildTrail(actions, { turnStart, from, to, current, fade = 'strong' }) {
  const marks = new Map();
  const get = (key, init) => {
    let m = marks.get(key);
    if (!m) { m = { key, idxs: [], steps: [], ...init }; marks.set(key, m); }
    return m;
  };
  const touch = (m, i, step) => { if (m.idxs[m.idxs.length - 1] !== i) { m.idxs.push(i); m.steps.push(step); } };

  for (let i = Math.max(0, from); i < Math.min(to, actions.length); i++) {
    const line = actions[i];
    const a = line.action || {};
    const step = i - turnStart + 1;
    const isAttack = ATTACK_KINDS.has(a.kind) && Number.isInteger(a.from) && Number.isInteger(a.to);
    let atk = null;
    if (isAttack) {
      atk = get(`attack:${a.from}>${a.to}`, {
        type: 'attack', player: line.player, from: a.from, to: a.to, count: 0,
        attackerLosses: 0, defenderLosses: 0, conquered: false, blitz: false, moved: 0,
      });
      touch(atk, i, step);
      atk.count++;
      if (a.kind === 'blitz') atk.blitz = true;
    }
    for (const e of line.events || []) {
      switch (e.kind) {
        case 'placed': {
          if (!Number.isInteger(e.territory)) break;
          const m = get(`place:${e.territory}`, { type: 'place', player: e.player ?? line.player, territory: e.territory, total: 0, parts: [] });
          touch(m, i, step);
          m.total += Number(e.count) || 0;
          m.parts.push({ idx: i, step, count: Number(e.count) || 0, source: e.source ?? 'pool' });
          break;
        }
        case 'battle': {
          // Garrison battles (`battles.garrison`): later rounds come in continue_battle lines.
          const m = atk && e.from === atk.from && e.to === atk.to ? atk
            : a.kind === 'continue_battle' || a.kind === 'join_battle' ? marks.get(`attack:${e.from}>${e.to}`) : null;
          if (m) {
            if (m !== atk) touch(m, i, step);
            m.attackerLosses += Number(e.attacker_losses) || 0;
            m.defenderLosses += Number(e.defender_losses) || 0;
          }
          break;
        }
        case 'conquered': {
          const m = marks.get(`attack:${e.from}>${e.to}`);
          if (m) m.conquered = true;
          break;
        }
        case 'moved': {
          if (!Number.isInteger(e.from) || !Number.isInteger(e.to)) break;
          const count = Number(e.count) || 0;
          const am = marks.get(`attack:${e.from}>${e.to}`);
          const fortify = a.kind === 'fortify' || a.kind === 'fortify_units';
          if (!fortify && am) {
            // Occupation (separate occupy action or forced move inside the attack): merge into the attack arrow.
            touch(am, i, step);
            am.moved += count;
          } else {
            const type = fortify ? 'fortify' : 'move';
            const m = get(`${type}:${e.from}>${e.to}`, { type, player: e.player ?? line.player, from: e.from, to: e.to, total: 0 });
            touch(m, i, step);
            m.total += count;
          }
          break;
        }
        default:
          if (!armyTrailEvent(e, line, get, (m) => touch(m, i, step))) navalTrailEvent(e, line, get, (m) => touch(m, i, step));
          break;
      }
    }
  }

  const list = [...marks.values()];
  for (const m of list) {
    if (m.type === 'attack' || m.type === 'landing') {
      m.outcome = m.conquered ? 'conquered' : m.blitz || m.defenderLosses === 0 ? 'repelled' : 'partial';
    }
  }
  assignEmphasis(list, current, fade);
  assignSlots(list);
  return list;
}

/** past/current/future state and a 0..1 emphasis (opacity) for each mark, relative to action `current`. */
export function assignEmphasis(marks, current, fade = 'strong') {
  const [lo, hi] = fade === 'soft' ? [0.6, 0.9] : [0.3, 0.85];
  const past = [];
  for (const m of marks) {
    if (m.idxs.includes(current)) { m.state = 'current'; m.emphasis = 1; }
    else if (m.idxs[0] > current) { m.state = 'future'; m.emphasis = 0.45; }
    else { m.state = 'past'; past.push(m); }
  }
  // Older steps fade: rank past marks by their latest action at or before `current`.
  const lastBefore = (m) => { let x = -1; for (const i of m.idxs) if (i <= current) x = i; return x; };
  past.sort((a, b) => lastBefore(a) - lastBefore(b));
  past.forEach((m, r) => { m.emphasis = lo + ((hi - lo) * (r + 1)) / past.length; });
  return marks;
}

/** Number marks that join the same two territories (either direction) so the renderer can offset them. */
export function assignSlots(marks) {
  const byPair = new Map();
  const ordered = marks.filter((m) => m.from !== undefined).sort((a, b) => a.idxs[0] - b.idxs[0]);
  for (const m of ordered) {
    const k = `${m.fromSea ? 's' : ''}${m.from}>${m.toSea ? 's' : ''}${m.to}`; // same direction shares slots; reverse direction curves the other way anyway
    const n = byPair.get(k) || 0;
    m.slot = n;
    byPair.set(k, n + 1);
  }
  for (const m of marks) if (m.slot === undefined) m.slot = 0;
  return marks;
}

/** Short label shown on the map next to a mark (step numbers are drawn separately). */
export function markLabel(m) {
  switch (m.type) {
    case 'place': return `+${m.total}`;
    case 'attack':
    case 'landing': {
      const parts = [];
      if (m.count > 1) parts.push(`×${m.count}`);
      parts.push(m.outcome === 'conquered' ? '✓' : m.outcome === 'repelled' ? '✗' : '~');
      if (m.moved) parts.push(`→${m.moved}`);
      return parts.join(' ');
    }
    case 'move':
    case 'fortify': return `→${m.total}`;
    default: return armyMarkLabel(m) ?? navalMarkLabel(m) ?? '';
  }
}

/**
 * One-line summary of the actions in [start, end), e.g.
 * "Placed 5 (Saltmere +3, Greyford +2); 4 blitzes, 3 conquests (lost 2, killed 9); fortified 6 Kingsreach→Highmoor"
 */
export function summarizeTurn(actions, start, end, namer) {
  const { terr, player } = namer;
  const placed = new Map();
  let placedTotal = 0, trades = 0, tradeArmies = 0, blitzes = 0, attacks = 0, conquests = 0, lost = 0, killed = 0;
  const eliminated = [];
  const fortifies = [];
  let drew = 0;
  for (let i = start; i < end && i < actions.length; i++) {
    const line = actions[i];
    const k = line.action?.kind;
    if (k === 'blitz') blitzes++;
    if (k === 'attack') attacks++;
    for (const e of line.events || []) {
      if (e.kind === 'placed') { placed.set(e.territory, (placed.get(e.territory) || 0) + (Number(e.count) || 0)); placedTotal += Number(e.count) || 0; }
      else if (e.kind === 'cards_traded') { trades++; tradeArmies += Number(e.armies) || 0; }
      else if (e.kind === 'battle') { lost += Number(e.attacker_losses) || 0; killed += Number(e.defender_losses) || 0; }
      else if (e.kind === 'conquered') conquests++;
      else if (e.kind === 'eliminated') eliminated.push(player(e.player));
      else if (e.kind === 'card_drawn') drew++;
      else if (e.kind === 'moved' && (k === 'fortify' || k === 'fortify_units')) fortifies.push(`${e.count} ${terr(e.from)}→${terr(e.to)}`);
    }
  }
  const parts = [];
  if (placedTotal) {
    const list = [...placed.entries()].sort((a, b) => b[1] - a[1]);
    const shown = list.slice(0, 4).map(([t, n]) => `${terr(t)} +${n}`);
    if (list.length > 4) shown.push(`${list.length - 4} more`);
    parts.push(`Placed ${placedTotal} (${shown.join(', ')})`);
  }
  if (trades) parts.push(`traded ${trades === 1 ? 'cards' : `${trades} sets`} for ${tradeArmies}`);
  const atk = [];
  if (blitzes) atk.push(`${blitzes} blitz${blitzes === 1 ? '' : 'es'}`);
  if (attacks) atk.push(`${attacks} attack${attacks === 1 ? '' : 's'}`);
  if (atk.length) {
    parts.push(`${atk.join(' + ')}, ${conquests} conquest${conquests === 1 ? '' : 's'} (lost ${lost}, killed ${killed})`);
  } else if (end > start && actions[start]?.turn !== 0) parts.push('no attacks');
  parts.push(...navalSummaryParts(actions, start, end));
  parts.push(...armySummaryParts(actions, start, end));
  if (eliminated.length) parts.push(`eliminated ${eliminated.join(', ')}`);
  if (fortifies.length) parts.push(`fortified ${fortifies.join(', ')}`);
  if (drew) parts.push('drew a card');
  const s = parts.join('; ');
  return s ? s[0].toUpperCase() + s.slice(1) : 'No actions';
}
