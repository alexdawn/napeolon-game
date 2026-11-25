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
