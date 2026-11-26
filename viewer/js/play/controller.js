// Interaction controller for human play: a pure state machine (no DOM) that turns clicks on the
// map into actions, from the server's prompt (see crates/play/src/prompt.rs). The page asks it
// what to highlight and which detail panel to show, and builds actions through it, so nothing
// outside the prompt's ranges is ever sent. The server checks every action again anyway.

/** Which interaction the prompt calls for. */
export function promptMode(p) {
  if (!p) return 'idle';
  if (p.occupy) return 'occupy';
  if (p.trade && p.trade.forced) return 'trade';
  if (p.place) return p.phase === 'setup_place' ? 'setup' : 'place';
  if (p.phase === 'attack') return 'attack';
  if (p.phase === 'fortify') return 'fortify';
  return 'idle';
}

const clamp = (x, lo, hi) => Math.max(lo, Math.min(hi, Math.round(Number(x))));

export class Controller {
  constructor() {
    this.prompt = null;
    this.sel = null; // selected territory (place: where; attack/fortify: from)
    this.target = null; // attack/fortify: chosen target
  }

  get mode() { return promptMode(this.prompt); }

  /**
   * New prompt. With `keep`, the selection survives if it is still valid (so a player can roll
   * again on the same attack, or keep placing on the same territory).
   */
  setPrompt(prompt, { keep = false } = {}) {
    const [sel, target] = [this.sel, this.target];
    this.prompt = prompt || null;
    this.sel = null;
    this.target = null;
    if (!keep || !prompt) return;
    const mode = this.mode;
    if ((mode === 'place') && this.placeable(sel)) this.sel = sel;
    if (mode === 'attack' || mode === 'fortify') {
      const src = this.source(sel);
      if (src) {
        this.sel = sel;
        if (src.to.includes(target)) this.target = target;
      }
    }
  }

  placeable(t) { return Boolean(this.prompt?.place?.territories.includes(t)); }

  /** The attack/fortify entry for a source territory, if any. */
  source(t) {
    const p = this.prompt;
    if (!p) return null;
    const list = this.mode === 'attack' ? p.attack : this.mode === 'fortify' ? p.fortify : null;
    return (list || []).find((x) => x.from === t) || null;
  }

  /** {selectable, selected, targets} for MapView.setInteractive, or null for no highlighting. */
  highlight() {
    const p = this.prompt;
    switch (this.mode) {
      case 'setup':
      case 'place':
        return { selectable: p.place.territories, selected: this.sel, targets: [] };
      case 'attack':
      case 'fortify': {
        const list = (this.mode === 'attack' ? p.attack : p.fortify) || [];
        const src = this.source(this.sel);
        return { selectable: list.map((x) => x.from), selected: this.sel, targets: src ? src.to : [] };
      }
      case 'occupy':
        return { selectable: [], selected: p.occupy.from, targets: [p.occupy.to] };
      case 'trade':
        return { selectable: [], selected: null, targets: [] };
      default:
        return null;
    }
  }

  /**
   * A click on territory `t`. Returns {kind: 'action', action} when the click itself decides
   * an action, else {kind: 'select' | 'target' | 'deselect' | 'ignored'}.
   */
  click(t, { shift = false } = {}) {
    const mode = this.mode;
    if (mode === 'setup' || mode === 'place') {
      if (!this.placeable(t)) return { kind: 'ignored' };
      // Setup places one at a time; shift-click places one during reinforcement too.
      if ((mode === 'setup' && !shift) || (mode === 'place' && shift)) return { kind: 'action', action: { kind: 'place', territory: t, count: 1 } };
      this.sel = t;
      return { kind: 'select' };
    }
    if (mode === 'attack' || mode === 'fortify') {
      const src = this.source(this.sel);
      if (src && src.to.includes(t)) { this.target = t; return { kind: 'target' }; }
      if (t === this.sel) { this.sel = null; this.target = null; return { kind: 'deselect' }; }
      if (this.source(t)) { this.sel = t; this.target = null; return { kind: 'select' }; }
      return { kind: 'ignored' };
    }
    return { kind: 'ignored' };
  }

  /** Step back: drop the target, then the selection. Returns false if there was nothing to drop. */
  cancel() {
    if (this.target !== null) { this.target = null; return true; }
    if (this.sel !== null) { this.sel = null; return true; }
    return false;
  }

  /**
   * The detail panel to show: {kind: 'place', territory, min, max, value} |
   * {kind: 'attack', from, to, maxDice} | {kind: 'fortify', from, to, min, max, value} |
   * {kind: 'occupy', from, to, min, max, value} | null.
   */
  panel() {
    const p = this.prompt;
    switch (this.mode) {
      case 'place':
        return this.sel === null ? null : { kind: 'place', territory: this.sel, min: 1, max: p.place.max, value: p.place.max };
      case 'setup':
        return this.sel === null ? null : { kind: 'place', territory: this.sel, min: 1, max: p.place.max, value: 1 };
      case 'attack': {
        const src = this.source(this.sel);
        return src && this.target !== null ? { kind: 'attack', from: src.from, to: this.target, maxDice: src.max_dice } : null;
      }
      case 'fortify': {
        const src = this.source(this.sel);
        return src && this.target !== null ? { kind: 'fortify', from: src.from, to: this.target, min: 1, max: src.max, value: src.max } : null;
      }
      case 'occupy': {
        const o = p.occupy;
        return { kind: 'occupy', from: o.from, to: o.to, min: o.min, max: o.max, value: o.max };
      }
      default:
        return null;
    }
  }

  // ------------------------------------------------------------ action builders
  // Each returns an action inside the prompt's ranges, or null if there is none.

  placeAction(count, territory = this.sel) {
    const pl = this.prompt?.place;
    if (!pl || !pl.territories.includes(territory)) return null;
    return { kind: 'place', territory, count: clamp(count, 1, pl.max) };
  }

  attackAction(dice) {
    const pn = this.panel();
    if (!pn || pn.kind !== 'attack') return null;
    return { kind: 'attack', from: pn.from, to: pn.to, dice: clamp(dice, 1, pn.maxDice) };
  }

  blitzAction() {
    const pn = this.panel();
    if (!pn || pn.kind !== 'attack') return null;
    return { kind: 'blitz', from: pn.from, to: pn.to };
  }

  occupyAction(count) {
    const o = this.prompt?.occupy;
    return o ? { kind: 'occupy', count: clamp(count, o.min, o.max) } : null;
  }

  fortifyAction(count) {
    const pn = this.panel();
    if (!pn || pn.kind !== 'fortify') return null;
    return { kind: 'fortify', from: pn.from, to: pn.to, count: clamp(count, 1, pn.max) };
  }

  /** end_attack / end_turn, when the prompt allows ending the phase. */
  endAction() {
    const e = this.prompt?.can_end;
    return e ? { kind: e } : null;
  }

  /** Trade the set with these hand indices, if it is one of the offered sets. */
  tradeAction(cards) {
    const sorted = [...cards].map(Number).sort((a, b) => a - b);
    const set = (this.prompt?.trade?.sets || []).find((s) => s.cards.join() === sorted.join());
    return set ? { kind: 'trade_cards', cards: set.cards } : null;
  }

  /** Client-side check of an action against the prompt: null if allowed, else a reason. */
  validate(a) {
    const p = this.prompt;
    if (!p) return 'not your move';
    if (!a || typeof a !== 'object') return 'no action';
    const inRange = (x, lo, hi) => Number.isInteger(x) && x >= lo && x <= hi;
    switch (a.kind) {
      case 'place':
        if (!p.place) return 'placing is not possible now';
        if (!p.place.territories.includes(a.territory)) return 'not your territory';
        return inRange(a.count, 1, p.place.max) ? null : `place 1 to ${p.place.max}`;
      case 'trade_cards':
        return this.tradeAction(a.cards || []) ? null : 'not a valid set';
      case 'attack':
      case 'blitz': {
        if (p.phase !== 'attack') return 'not in the attack phase';
        const src = (p.attack || []).find((x) => x.from === a.from);
        if (!src || !src.to.includes(a.to)) return 'cannot attack there';
        return a.kind === 'blitz' || inRange(a.dice, 1, src.max_dice) ? null : `roll 1 to ${src.max_dice} dice`;
      }
      case 'occupy':
        return p.occupy && inRange(a.count, p.occupy.min, p.occupy.max) ? null : 'bad occupy count';
      case 'fortify': {
        const src = (p.fortify || []).find((x) => x.from === a.from);
        if (!src || !src.to.includes(a.to)) return 'cannot fortify there';
        return inRange(a.count, 1, src.max) ? null : `move 1 to ${src.max}`;
      }
      case 'end_attack':
      case 'end_turn':
        return p.can_end === a.kind ? null : 'cannot end the phase now';
      default:
        return `unknown action ${a.kind}`;
    }
  }
}

// ------------------------------------------------------------ hot seat

/** Identifies one human turn. Setup placements share one key: there are no cards to hide yet. */
export function turnKey(prompt) {
  if (!prompt) return null;
  return prompt.phase === 'setup_place' ? 'setup' : `${prompt.seat}:${prompt.turn}`;
}

/**
 * Should the "Start <name>'s turn" cover be shown before this prompt? Its only purpose is to hide
 * hands between people sharing a screen, so: only with two or more human seats, never during
 * setup (nobody has cards yet), and whenever a new human turn starts.
 */
export function needsCover({ prompt, revealedKey, humans }) {
  if (!prompt || !(humans >= 2)) return false;
  const key = turnKey(prompt);
  if (key === 'setup') return false;
  return key !== revealedKey;
}

// ------------------------------------------------------------ AI playback

/**
 * How long an AI action stays on screen before the next one: battles and conquests longer,
 * placements and phase ends shorter, setup placements much shorter.
 */
export function holdTime(line, delay) {
  if (!delay) return 0;
  const k = line.action?.kind;
  if (line.phase === 'setup_place') return delay * 0.25;
  if (line.events?.some((e) => e.kind === 'conquered' || e.kind === 'eliminated')) return delay * 1.4;
  if (k === 'attack' || k === 'blitz' || k === 'trade_cards' || k === 'fortify') return delay;
  if (k === 'place' || k === 'occupy') return delay * 0.6;
  return delay * 0.4; // end_attack, end_turn
}
