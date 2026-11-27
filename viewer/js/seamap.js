// Sea zones on the SVG map (naval maps only, see docs/log-format.md "Naval games"): zone markers
// and names, coast links (territory–sea, dashed) and sea lanes (sea–sea), and per-owner ship badges
// with fleet/transport counts and cargo. MapView creates one SeaLayer when the map has `seas`.
import { seatColor } from './colors.js';
import { shipsByZone, shipBadgeText, shipLine, SHIP_ICON } from './naval.js';

const NS = 'http://www.w3.org/2000/svg';
function el(name, attrs = {}, parent) {
  const e = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) if (v !== undefined && v !== null) e.setAttribute(k, v);
  if (parent) parent.appendChild(e);
  return e;
}
function hel(tag, cls, parent) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (parent) parent.appendChild(e);
  return e;
}

/** Rough text width in em: emoji wide, digits and punctuation narrow. */
function textEm(s) {
  let w = 0;
  for (const ch of s) w += ch === SHIP_ICON.fleet || ch === SHIP_ICON.transport ? 1.2 : ch === ' ' ? 0.3 : ch === '(' || ch === ')' ? 0.35 : 0.6;
  return w;
}

export class SeaLayer {
  /**
   * @param map    map with `seas`, `coasts`, `sea_adjacency`
   * @param layers {edgesBefore, nodesBefore, badgesBefore, namesParent}: where to insert the groups
   * @param r      territory node radius (map units); nameFont: territory name size
   */
  constructor(map, viewport, { edgesBefore, nodesBefore, badgesBefore, namesParent }, r, nameFont, onClick = null) {
    this.map = map;
    this.r = r;
    this.zones = new Map(); // sea id -> {z, g, badges, nameG}
    const gLinks = el('g', { class: 'sea-links' });
    viewport.insertBefore(gLinks, edgesBefore);
    const gZones = el('g', { class: 'sea-zones' });
    viewport.insertBefore(gZones, nodesBefore);
    this.gBadges = el('g', { class: 'ship-badges' });
    viewport.insertBefore(this.gBadges, badgesBefore);

    const byId = map._byId || new Map((map.territories || []).map((t) => [t.id, t]));
    const seaById = map._seaById || new Map(map.seas.map((z) => [z.id, z]));
    for (const [a, b] of map.sea_adjacency || []) {
      const p = seaById.get(a), q = seaById.get(b);
      if (p && q) el('line', { x1: p.x, y1: p.y, x2: q.x, y2: q.y, class: 'sea-lane' }, gLinks);
    }
    for (const [t, z] of map.coasts || []) {
      const p = byId.get(t), q = seaById.get(z);
      if (p && q) el('line', { x1: p.x, y1: p.y, x2: q.x, y2: q.y, class: 'sea-coast' }, gLinks);
    }
    for (const z of map.seas) {
      const g = el('g', { class: 'sea-zone', 'data-sea': z.id, transform: `translate(${z.x} ${z.y})` }, gZones);
      el('circle', { cx: 0, cy: 0, r: r * 0.78, class: 'sea-body' }, g);
      el('path', { d: wavePath(r * 0.42), class: 'sea-wave' }, g);
      const nameG = el('g', {}, namesParent);
      const name = el('text', { x: 0, y: 0, class: 'name sea-name', style: `font-size:${nameFont}px` }, nameG);
      name.textContent = z.name ?? `Sea ${z.id}`;
      const badges = el('g', { class: 'ship-stack', 'data-sea': z.id }, this.gBadges);
      const note = el('text', { x: 0, y: nameFont * 1.25, class: 'name ship-note', style: `font-size:${(nameFont * 0.9).toFixed(1)}px` }, nameG);
      if (onClick) for (const target of [g, badges]) target.addEventListener('click', (e) => onClick(z.id, e));
      this.zones.set(z.id, { z, g, badges, nameG, note, key: '' });
    }
  }

  /** Position of a sea zone (for trail arrows). */
  pos(id) {
    return this.zones.get(id)?.z;
  }

  /** Scale markers, badges and names like territory nodes (`ns`, `nl` from MapView.onZoom). */
  onZoom(ns, nl, effR, px) {
    this.ns = ns;
    for (const { z, g, badges, nameG } of this.zones.values()) {
      const tr = `translate(${z.x} ${z.y}) scale(${ns.toFixed(4)})`;
      g.setAttribute('transform', tr);
      badges.setAttribute('transform', tr);
      nameG.setAttribute('transform', `translate(${z.x} ${(z.y + effR * 0.78 + 2 * px).toFixed(2)}) scale(${nl.toFixed(4)})`);
    }
  }

  /** Draw ship badges for a state: one row per owner above the zone marker. */
  render(state) {
    const groups = shipsByZone(state);
    this.groups = groups;
    const r = this.r, fs = Math.max(9, r * 0.8), h = fs + 6;
    for (const [id, zone] of this.zones) {
      const list = groups.get(id) || [];
      const key = list.map((g) => `${g.owner}:${shipBadgeText(g)}`).join('|');
      zone.g.classList.toggle('has-ships', list.length > 0);
      if (key === zone.key) continue;
      zone.key = key;
      zone.badges.textContent = '';
      list.forEach((g, k) => {
        const text = shipBadgeText(g);
        const w = textEm(text) * fs + 10;
        const y = -r * 0.78 - 3 - (list.length - k) * (h + 2);
        const b = el('g', { class: 'ship-badge', transform: `translate(0 ${y.toFixed(2)})` }, zone.badges);
        el('rect', { x: -w / 2, y: 0, width: w, height: h, rx: h / 2, class: 'ship-badge-bg', style: `fill:${seatColor(g.owner)}` }, b);
        const t = el('text', { x: 0, y: h / 2, class: 'ship-badge-text', style: `font-size:${fs.toFixed(1)}px` }, b);
        t.textContent = text;
      });
    }
  }

  /** Interactive play: classes on sea markers like MapView.setInteractive (null: off). */
  setInteractive(opts) {
    const on = Boolean(opts);
    const sel = new Set(opts?.selectable || []);
    const tg = new Set(opts?.targets || []);
    const chosen = opts?.selected ?? null;
    for (const [id, { g, badges }] of this.zones) {
      const flags = {
        selectable: on && sel.has(id) && id !== chosen,
        selected: on && id === chosen,
        target: on && tg.has(id),
        dim: on && !sel.has(id) && !tg.has(id) && id !== chosen,
      };
      for (const [k, v] of Object.entries(flags)) { g.classList.toggle(k, v); badges.classList.toggle(k, v); }
    }
  }

  /** A line of text under each sea's name (Map sea id -> text); others are cleared. */
  setNotes(notes) {
    for (const [id, zone] of this.zones) {
      const t = notes?.get(id) || '';
      if (zone.note.textContent !== t) zone.note.textContent = t;
    }
  }

  /** Tooltip content for a sea zone: name, coasts and every ship by owner. */
  fillTip(tip, id, namer) {
    const zone = this.zones.get(id);
    if (!zone) return;
    tip.textContent = '';
    hel('div', 'tip-name', tip).textContent = zone.z.name ?? `Sea ${id}`;
    const coasts = (this.map.coasts || []).filter(([, z]) => z === id).map(([t]) => namer.terr(t));
    hel('div', 'tip-region', tip).textContent = `Sea zone${coasts.length ? ` · coasts: ${coasts.join(', ')}` : ''}`;
    const list = this.groups?.get(id) || [];
    if (!list.length) { hel('div', 'tip-armies', tip).textContent = 'No ships'; return; }
    for (const g of list) {
      const o = hel('div', 'tip-owner', tip);
      const sw = hel('span', 'sw', o); sw.style.background = seatColor(g.owner);
      o.append(`${namer.player(g.owner)}: ${shipBadgeText(g)}`);
      for (const s of g.ships) hel('div', 'tip-ship', tip).textContent = shipLine(s);
    }
  }
}

/** Two small waves centred on 0,0, width 2w. */
function wavePath(w) {
  const q = w / 2, a = w * 0.28;
  const row = (y) => `M${-w},${y} q${q / 2},${-a} ${q},0 t${q},0 t${q},0 t${q},0`;
  return `${row(-a * 0.9)} ${row(a * 1.1)}`;
}
