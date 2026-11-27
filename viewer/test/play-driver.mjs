// Shared by the play tests: a random "human" that acts only through the Controller (clicks on
// highlighted territories, panel actions), as the page does.
import { Controller, promptMode } from '../js/play/controller.js';

export function rng(seed) {
  let s = seed >>> 0 || 1;
  return (n) => { s ^= s << 13; s >>>= 0; s ^= s >> 17; s ^= s << 5; s >>>= 0; return s % n; };
}

/** Pick an action for `prompt` through a fresh Controller. Returns {action, ctl}. */
export function randomAction(prompt, rand) {
  const ctl = new Controller();
  ctl.setPrompt(prompt);
  const pick = (xs) => xs[rand(xs.length)];
  const mode = promptMode(prompt);
  if (prompt.trade && prompt.trade.sets.length && (mode === 'trade' || rand(3) === 0)) {
    return { action: ctl.tradeAction(pick(prompt.trade.sets).cards), ctl };
  }
  // Naval: build in reinforce, command ships in attack (through sea and coast clicks).
  if (mode === 'place' && prompt.build && rand(3) === 0) {
    const r = ctl.clickSea(pick(prompt.build.zones).zone);
    const pn = ctl.panel();
    if (r.kind === 'select' && pn && pn.kind === 'build') return { action: ctl.buildAction(pick(pn.options).kind), ctl };
  }
  if (mode === 'attack' && ctl.activeShips().length && rand(2) === 0) {
    const a = shipAction(ctl, rand, pick);
    if (a) return { action: a, ctl };
  }
  for (let tries = 0; tries < 20; tries++) {
    const h = ctl.highlight();
    if (mode === 'occupy') return { action: ctl.occupyAction(prompt.occupy.min + rand(prompt.occupy.max - prompt.occupy.min + 1)), ctl };
    if ((mode === 'attack' && rand(5) === 0) || (mode === 'fortify' && rand(2) === 0) || !h || !h.selectable.length) {
      const end = ctl.endAction();
      if (end) return { action: end, ctl };
    }
    // Click a target if there is one, else a selectable territory (sometimes a random one).
    const t = h.targets.length && rand(4) > 0 ? pick(h.targets) : rand(6) === 0 ? rand(200) : pick(h.selectable);
    const r = ctl.click(t, { shift: rand(4) === 0 });
    if (r.kind === 'action') return { action: r.action, ctl };
    const pn = ctl.panel();
    if (!pn) continue;
    if (pn.kind === 'place') return { action: ctl.placeAction(1 + rand(pn.max)), ctl };
    if (pn.kind === 'attack') return { action: rand(2) ? ctl.blitzAction() : ctl.attackAction(1 + rand(pn.maxDice)), ctl };
    if (pn.kind === 'fortify') return { action: ctl.fortifyAction(1 + rand(pn.max)), ctl };
  }
  return { action: ctl.endAction(), ctl };
}

/** Select a ship by clicking its sea (cycling to it), then click one of its targets. */
export function shipAction(ctl, rand, pick) {
  const sh = pick(ctl.activeShips());
  for (let i = 0; i < 10 && ctl.ship !== sh.ship; i++) ctl.clickSea(sh.zone);
  if (ctl.ship !== sh.ship) return null;
  const h = ctl.highlight();
  const seas = h.seas.targets, coasts = h.targets;
  if (seas.length && (!coasts.length || rand(2) === 0)) {
    const r = ctl.clickSea(pick(seas));
    if (r.kind === 'action') return r.action;
    return ctl.moveShipAction(); // a battle: confirmed
  }
  if (!coasts.length) return null;
  ctl.click(pick(coasts));
  const pn = ctl.panel();
  if (pn.kind === 'load') return pn.unload && rand(2) === 0 ? ctl.unloadAction() : ctl.loadAction(1 + rand(pn.max));
  if (pn.kind === 'unload') return ctl.unloadAction();
  return null;
}
