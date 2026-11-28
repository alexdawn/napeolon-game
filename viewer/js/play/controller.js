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
    // Naval maps: a selected sea (reinforce: where to build; attack: whose ships to command),
    // a selected ship, and its chosen target {kind: 'move' | 'load' | 'unload', id}.
    this.sea = null;
    this.ship = null;
    this.shipTarget = null;
  }

  get mode() { return promptMode(this.prompt); }

  /**
   * New prompt. With `keep`, the selection survives if it is still valid (so a player can roll
   * again on the same attack, or keep placing on the same territory).
   */
  setPrompt(prompt, { keep = false } = {}) {
    const [sel, target, sea, ship, shipTarget] = [this.sel, this.target, this.sea, this.ship, this.shipTarget];
    this.prompt = prompt || null;
    this.sel = null;
    this.target = null;
    this.sea = null;
    this.ship = null;
    this.shipTarget = null;
    if (!keep || !prompt) return;
    const mode = this.mode;
    if ((mode === 'place') && this.placeable(sel)) this.sel = sel;
    if (mode === 'place' && sea !== null && this.buildZone(sea)) this.sea = sea;
    if (mode === 'attack' && ship !== null && this.shipActive(ship)) {
      // The ship stays selected (in its new sea after a move), and so does a target still valid.
      this.ship = ship;
      this.sea = this.shipInfo(ship).zone;
      if (shipTarget && this.shipTargetValid(shipTarget)) this.shipTarget = shipTarget;
      return;
    }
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

  // ------------------------------------------------------------ naval

  /** Naval map prompt (ships or builds present)? */
  get naval() { return Boolean(this.prompt && ((this.prompt.ships && this.prompt.ships.length) || this.prompt.build)); }

  /** The prompt's entry for a sea where a ship can be built now, if any. */
  buildZone(z) { return (this.prompt?.build?.zones || []).find((x) => x.zone === z) || null; }

  /** The prompt's entry for one of the seat's ships. */
  shipInfo(id) { return (this.prompt?.ships || []).find((x) => x.ship === id) || null; }

  /** Can the ship do anything now (load, sail or unload)? Only in the attack phase. */
  shipActive(id) {
    const sh = typeof id === 'object' ? id : this.shipInfo(id);
    return Boolean(sh && this.mode === 'attack' && ((sh.load && sh.load.length) || (sh.moves && sh.moves.length) || (sh.unload && sh.unload.length)));
  }

  /** The seat's ships that can act now, optionally only those in sea `z`. */
  activeShips(z = null) {
    return (this.prompt?.ships || []).filter((sh) => this.shipActive(sh) && (z === null || sh.zone === z));
  }

  shipTargetValid(t, sh = this.shipInfo(this.ship)) {
    if (!sh || !t) return false;
    const list = t.kind === 'move' ? sh.moves : t.kind === 'load' ? sh.load : sh.unload;
    const key = t.kind === 'move' ? 'to' : t.kind === 'load' ? 'from' : 'to';
    return (list || []).some((x) => x[key] === t.id);
  }

  /** Select one of the seat's ships (e.g. from a list). Returns false if it can't act. */
  selectShip(id) {
    if (!this.shipActive(id)) return false;
    this.ship = id;
    this.sea = this.shipInfo(id).zone;
    this.shipTarget = null;
    this.sel = null;
    this.target = null;
    return true;
  }

  /**
   * A click on sea zone `z`. Reinforce: select it to build a ship there. Attack: select its ships
   * (again: the next ship there), or sail the selected ship there (an action, or a target to
   * confirm when it means a battle). Returns like `click`.
   */
  clickSea(z) {
    const mode = this.mode;
    if (mode === 'place') {
      if (!this.buildZone(z)) return { kind: 'ignored' };
      if (this.sea === z) { this.sea = null; return { kind: 'deselect' }; }
      this.sea = z;
      this.sel = null;
      return { kind: 'select' };
    }
    if (mode !== 'attack') return { kind: 'ignored' };
    const sh = this.shipInfo(this.ship);
    const mv = sh && this.ship !== null ? (sh.moves || []).find((m) => m.to === z) : null;
    if (mv) {
      if (mv.battle) { this.shipTarget = { kind: 'move', id: z }; return { kind: 'target' }; }
      return { kind: 'action', action: { kind: 'move_ship', ship: sh.ship, to: z } };
    }
    const here = this.activeShips(z);
    if (!here.length) return { kind: 'ignored' };
    if (this.ship !== null && this.sea === z) {
      // Cycle through the ships in this sea; past the last one, deselect.
      const i = here.findIndex((x) => x.ship === this.ship);
      if (i < 0 || i + 1 < here.length) { this.selectShip(here[i + 1 < here.length ? i + 1 : 0].ship); return { kind: 'select' }; }
      this.ship = null; this.sea = null; this.shipTarget = null;
      return { kind: 'deselect' };
    }
    this.selectShip(here[0].ship);
    return { kind: 'select' };
  }

  /** {selectable, selected, targets} for MapView.setInteractive, or null for no highlighting. */
  highlight() {
    const h = this.landHighlight();
    if (h && this.naval) h.seas = this.seaHighlight();
    return h;
  }

  /** Sea zones: {selectable, selected, targets}. */
  seaHighlight() {
    const mode = this.mode;
    if (mode === 'place') return { selectable: (this.prompt.build?.zones || []).map((z) => z.zone), selected: this.sea, targets: [] };
    if (mode !== 'attack') return { selectable: [], selected: null, targets: [] };
    const sh = this.ship !== null ? this.shipInfo(this.ship) : null;
    const zones = [...new Set(this.activeShips().map((x) => x.zone))];
    const tgt = this.shipTarget?.kind === 'move' ? this.shipTarget.id : null;
    return { selectable: zones, selected: tgt ?? this.sea, targets: sh ? (sh.moves || []).map((m) => m.to).filter((z) => z !== tgt) : [] };
  }

  landHighlight() {
    const p = this.prompt;
    switch (this.mode) {
      case 'setup':
      case 'place':
        return { selectable: p.place.territories, selected: this.sel, targets: [] };
      case 'attack':
      case 'fortify': {
        const list = (this.mode === 'attack' ? p.attack : p.fortify) || [];
        const sh = this.mode === 'attack' && this.ship !== null ? this.shipInfo(this.ship) : null;
        if (sh) {
          const coast = this.shipTarget && this.shipTarget.kind !== 'move' ? this.shipTarget.id : null;
          const targets = [...new Set([...(sh.load || []).map((l) => l.from), ...(sh.unload || []).map((u) => u.to)])].filter((t) => t !== coast);
          return { selectable: list.map((x) => x.from), selected: coast, targets };
        }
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
    if (mode === 'attack' && this.ship !== null) {
      // A ship is selected: its coasts are load / unload targets; anything else drops the ship.
      const sh = this.shipInfo(this.ship);
      const kind = (sh.load || []).some((l) => l.from === t) ? 'load' : (sh.unload || []).some((u) => u.to === t) ? 'unload' : null;
      if (kind) { this.shipTarget = { kind, id: t }; return { kind: 'target' }; }
      this.ship = null; this.sea = null; this.shipTarget = null;
      if (!this.source(t)) return { kind: 'deselect' };
    }
    if (mode === 'setup' || mode === 'place') {
      if (!this.placeable(t)) return { kind: 'ignored' };
      this.sea = null;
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
    if (this.shipTarget !== null) { this.shipTarget = null; return true; }
    if (this.ship !== null || this.sea !== null) { this.ship = null; this.sea = null; return true; }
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
      case 'place': {
        const bz = this.sea !== null ? this.buildZone(this.sea) : null;
        if (bz) {
          const cost = { fleet: p.build.fleet_cost, transport: p.build.transport_cost };
          return { kind: 'build', zone: bz.zone, options: bz.kinds.map((k) => ({ kind: k, cost: cost[k] })), sinks: bz.sinks || 0, pool: p.pool };
        }
        return this.sel === null ? null : { kind: 'place', territory: this.sel, min: 1, max: p.place.max, value: p.place.max };
      }
      case 'setup':
        return this.sel === null ? null : { kind: 'place', territory: this.sel, min: 1, max: p.place.max, value: 1 };
      case 'attack': {
        if (this.ship !== null) return this.shipPanel();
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

  /**
   * Panel for the selected ship: {kind: 'ship', ship, info, others} with no target yet;
   * {kind: 'move', ship, to, battle, sinks}; {kind: 'load', ship, from, min, max, value, unload}
   * (`unload`: the coast is an unload target too); {kind: 'unload', ship, to, cargo, landing}.
   */
  shipPanel() {
    const sh = this.shipInfo(this.ship);
    if (!sh) return null;
    const t = this.shipTarget;
    if (!t) return { kind: 'ship', ship: sh.ship, zone: sh.zone, info: sh, others: this.activeShips(sh.zone).filter((x) => x.ship !== sh.ship) };
    if (t.kind === 'move') {
      const m = sh.moves.find((x) => x.to === t.id);
      return { kind: 'move', ship: sh.ship, shipKind: sh.kind, from: sh.zone, to: m.to, battle: m.battle || null, sinks: m.sinks || 0 };
    }
    if (t.kind === 'load') {
      const l = sh.load.find((x) => x.from === t.id);
      const u = (sh.unload || []).find((x) => x.to === t.id);
      return { kind: 'load', ship: sh.ship, zone: sh.zone, from: l.from, min: 1, max: l.max, value: l.max, unload: Boolean(u), cargo: sh.cargo };
    }
    const u = sh.unload.find((x) => x.to === t.id);
    return { kind: 'unload', ship: sh.ship, zone: sh.zone, to: u.to, cargo: sh.cargo, landing: u.landing || null };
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

  /** Build a ship of `kind` in the selected sea. */
  buildAction(kind) {
    const pn = this.panel();
    if (!pn || pn.kind !== 'build' || !pn.options.some((o) => o.kind === kind)) return null;
    return { kind: 'build', zone: pn.zone, ship_kind: kind };
  }

  /** Sail the selected ship to the chosen sea (a confirmed battle move). */
  moveShipAction() {
    const pn = this.panel();
    return pn && pn.kind === 'move' ? { kind: 'move_ship', ship: pn.ship, to: pn.to } : null;
  }

  loadAction(count) {
    const pn = this.panel();
    return pn && pn.kind === 'load' ? { kind: 'load', ship: pn.ship, from: pn.from, count: clamp(count, 1, pn.max) } : null;
  }

  /** Unload the selected ship on the chosen coast (also from a load panel on a coast that is both). */
  unloadAction() {
    const pn = this.panel();
    if (pn && pn.kind === 'unload') return { kind: 'unload', ship: pn.ship, to: pn.to };
    if (pn && pn.kind === 'load' && pn.unload) return { kind: 'unload', ship: pn.ship, to: pn.from };
    return null;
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
      case 'build': {
        const z = (p.build?.zones || []).find((x) => x.zone === a.zone);
        if (!z) return 'cannot build in that sea';
        return z.kinds.includes(a.ship_kind) ? null : `cannot afford a ${a.ship_kind}`;
      }
      case 'load': {
        const sh = (p.ships || []).find((x) => x.ship === a.ship);
        const l = (sh?.load || []).find((x) => x.from === a.from);
        if (!l) return 'cannot load from there';
        return inRange(a.count, 1, l.max) ? null : `load 1 to ${l.max}`;
      }
      case 'move_ship': {
        const sh = (p.ships || []).find((x) => x.ship === a.ship);
        return (sh?.moves || []).some((m) => m.to === a.to) ? null : 'the ship cannot sail there';
      }
      case 'unload': {
        const sh = (p.ships || []).find((x) => x.ship === a.ship);
        return (sh?.unload || []).some((u) => u.to === a.to) ? null : 'cannot unload there';
      }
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
  if (line.events?.some((e) => e.kind === 'conquered' || e.kind === 'eliminated' || e.kind === 'revolt' || (e.kind === 'landed' && e.conquered))) return delay * 1.4;
  if (line.events?.some((e) => e.kind === 'naval_battle' || e.kind === 'ship_sunk' || e.kind === 'landed')) return delay * 1.2;
  if (k === 'attack' || k === 'blitz' || k === 'trade_cards' || k === 'fortify' || k === 'move_ship' || k === 'unload') return delay;
  if (k === 'place' || k === 'occupy' || k === 'build' || k === 'load') return delay * 0.6;
  return delay * 0.4; // end_attack, end_turn
}
