// Army badges on the SVG map (marshal ruleset, see armies.js): one pill per territory with
// armies, in the owner's seat colour, showing each army's units ("⚔12+5"). MapView creates one
// ArmyLayer and calls render/onZoom; the territory tooltip lists the armies (armies.js armyLine).
import { seatColor } from './colors.js';
import { armiesByTerritory, armyBadgeText } from './armies.js';

const NS = 'http://www.w3.org/2000/svg';
function el(name, attrs = {}, parent) {
  const e = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) if (v !== undefined && v !== null) e.setAttribute(k, v);
  if (parent) parent.appendChild(e);
  return e;
}

export class ArmyLayer {
  /** @param before group the badges are inserted before; r: territory node radius. */
  constructor(byId, viewport, before, r) {
    this.byId = byId;
    this.r = r;
    this.g = el('g', { class: 'army-badges' });
    viewport.insertBefore(this.g, before);
    this.badges = new Map(); // territory id -> {g, key}
    this.ns = 1;
  }

  onZoom(ns) {
    this.ns = ns;
    for (const [id, b] of this.badges) b.g.setAttribute('transform', this.transform(id));
  }

  transform(id) {
    const t = this.byId.get(id);
    return t ? `translate(${t.x} ${t.y}) scale(${this.ns.toFixed(4)})` : '';
  }

  /** Draw a badge below each territory's count for the armies standing there. */
  render(state) {
    const groups = armiesByTerritory(state);
    const r = this.r, fs = Math.max(8, r * 0.62), h = fs + 5;
    for (const [id, b] of this.badges) {
      if (!groups.has(id)) { b.g.remove(); this.badges.delete(id); }
    }
    for (const [id, list] of groups) {
      const owner = list[0].owner;
      const text = armyBadgeText(list);
      const key = `${owner}:${text}`;
      let b = this.badges.get(id);
      if (b && b.key === key) continue;
      if (!b) {
        b = { g: el('g', { class: 'army-stack', 'data-id': id, transform: this.transform(id) }, this.g), key: '' };
        this.badges.set(id, b);
      }
      b.key = key;
      b.g.textContent = '';
      const w = (text.length - 1) * fs * 0.6 + fs * 1.2 + 8;
      const y = r * 0.55;
      el('rect', { x: -w / 2, y, width: w, height: h, rx: h / 2, class: 'ship-badge-bg army-badge-bg', style: `fill:${seatColor(owner)}` }, b.g);
      const t = el('text', { x: 0, y: y + h / 2, class: 'ship-badge-text', style: `font-size:${fs.toFixed(1)}px` }, b.g);
      t.textContent = text;
    }
  }
}
