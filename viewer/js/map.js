// SVG map view: territories as nodes, adjacency as edges, region halos, action highlights.
import { involvedTerritories } from './log.js';
import { seatColor, regionColor } from './colors.js';

const NS = 'http://www.w3.org/2000/svg';
function el(name, attrs = {}, parent) {
  const e = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
  if (parent) parent.appendChild(e);
  return e;
}

export class MapView {
  constructor(container, { onTerritoryClick } = {}) {
    this.container = container;
    this.onTerritoryClick = onTerritoryClick;
    this.map = null;
    this.nodes = new Map(); // territory id -> {g, body, count, title}
  }

  /** Build static geometry for a map. `names` resolves seat -> player name for tooltips. */
  setMap(map, namer) {
    this.map = map;
    this.namer = namer;
    this.container.textContent = '';
    this.nodes.clear();
    const W = map.width || 1000, H = map.height || 700;
    const terrs = map.territories || [];
    this.r = Math.max(10, Math.min(26, Math.sqrt((W * H) / Math.max(1, terrs.length)) / 6.5));
    const pad = this.r * 2.2;
    const svg = el('svg', { viewBox: `${-pad} ${-pad} ${W + 2 * pad} ${H + 2 * pad}`, preserveAspectRatio: 'xMidYMid meet', role: 'img' });
    this.svg = svg;
    const defs = el('defs', {}, svg);
    const marker = el('marker', { id: 'arrowhead', viewBox: '0 0 10 10', refX: '8', refY: '5', markerWidth: '4.5', markerHeight: '4.5', orient: 'auto-start-reverse' }, defs);
    el('path', { d: 'M0,0 L10,5 L0,10 z', class: 'hl-arrowhead' }, marker);

    const byId = map._byId || new Map(terrs.map((t) => [t.id, t]));
    const gRegions = el('g', { class: 'regions' }, svg);
    const gEdges = el('g', { class: 'edges' }, svg);
    this.gHighlight = el('g', { class: 'highlight' }, svg);
    const gNodes = el('g', { class: 'nodes' }, svg);
    this.gArrows = el('g', { class: 'arrows' }, svg);
    const gRegionLabels = el('g', { class: 'region-labels' }, svg);

    // Region halos: a big faint circle per territory, coloured by region.
    const haloR = this.r * 2.4;
    for (const t of terrs) {
      el('circle', { cx: t.x, cy: t.y, r: haloR, class: 'region-halo', fill: regionColor(t.region) }, gRegions);
    }
    // Region labels at the territory centroid, nudged above the topmost member.
    for (const reg of map.regions || []) {
      const mem = terrs.filter((t) => t.region === reg.id);
      if (!mem.length) continue;
      const cx = mem.reduce((s, t) => s + t.x, 0) / mem.length;
      const minY = Math.min(...mem.map((t) => t.y));
      const lab = el('text', { x: cx, y: minY - this.r * 1.6, class: 'region-label', 'text-anchor': 'middle' }, gRegionLabels);
      lab.textContent = reg.name ?? `Region ${reg.id}`;
    }

    for (const pair of map.adjacency || []) {
      const a = byId.get(pair[0]), b = byId.get(pair[1]);
      if (!a || !b) continue;
      el('line', { x1: a.x, y1: a.y, x2: b.x, y2: b.y, class: a.region === b.region ? 'edge' : 'edge cross' }, gEdges);
    }

    for (const t of terrs) {
      const g = el('g', { class: 'terr', 'data-id': t.id, tabindex: '-1' }, gNodes);
      const title = el('title', {}, g);
      const body = el('circle', { cx: t.x, cy: t.y, r: this.r, class: 'body', fill: seatColor(-1) }, g);
      const count = el('text', { x: t.x, y: t.y, class: 'count' }, g);
      const name = el('text', { x: t.x, y: t.y + this.r + 13, class: 'name' }, g);
      name.textContent = t.name ?? `#${t.id}`;
      g.addEventListener('click', () => this.onTerritoryClick && this.onTerritoryClick(t.id));
      this.nodes.set(t.id, { g, body, count, title, t });
    }
    this.container.appendChild(svg);
  }

  /** Update ownership/army labels from a state and highlight `line` (an action, or null). */
  render(state, line) {
    if (!this.map) return;
    const regionName = (id) => (this.map._regionById?.get(id)?.name ?? `Region ${id}`);
    for (const [id, n] of this.nodes) {
      const owner = id < state.owner.length ? state.owner[id] : -1;
      const armies = id < state.armies.length ? state.armies[id] : 0;
      n.body.setAttribute('fill', seatColor(owner));
      n.count.textContent = String(armies);
      n.g.classList.toggle('eliminated-owner', owner >= 0 && state.alive[owner] === false);
      n.title.textContent = `${n.t.name} (${regionName(n.t.region)})\nOwner: ${owner >= 0 ? this.namer.player(owner) : 'none'}\nArmies: ${armies}`;
    }
    this.highlight(line);
  }

  highlight(line) {
    this.gHighlight.textContent = '';
    this.gArrows.textContent = '';
    if (!line) return;
    const inv = involvedTerritories(line);
    const pos = (id) => this.nodes.get(id)?.t;
    const r = this.r;
    for (const id of inv.placed) {
      const t = pos(id);
      if (!t) continue;
      el('circle', { cx: t.x, cy: t.y, r: r * 1.7, class: 'hl-glow' }, this.gHighlight);
      el('circle', { cx: t.x, cy: t.y, r: r + 5, class: 'hl-ring placed' }, this.gHighlight);
    }
    for (const id of inv.conquered) {
      const t = pos(id);
      if (t) el('circle', { cx: t.x, cy: t.y, r: r + 6, class: 'hl-ring conquered' }, this.gHighlight);
    }
    const a = pos(inv.from), b = pos(inv.to);
    if (a && b && a !== b) {
      const dx = b.x - a.x, dy = b.y - a.y, d = Math.hypot(dx, dy) || 1;
      const ux = dx / d, uy = dy / d;
      const sx = a.x + ux * (r + 4), sy = a.y + uy * (r + 4);
      const ex = b.x - ux * (r + 7), ey = b.y - uy * (r + 7);
      // Slight curve so the arrow does not hide the edge underneath.
      const mx = (sx + ex) / 2 - uy * d * 0.12, my = (sy + ey) / 2 + ux * d * 0.12;
      const kind = line.action?.kind;
      const cls = kind === 'attack' || kind === 'blitz' ? 'hl-arrow attack' : 'hl-arrow';
      el('path', { d: `M${sx},${sy} Q${mx},${my} ${ex},${ey}`, class: cls, 'marker-end': 'url(#arrowhead)' }, this.gArrows);
      el('circle', { cx: a.x, cy: a.y, r: r + 5, class: 'hl-ring' }, this.gHighlight);
    }
  }
}

/** Fallback layout when no map file is available: territories on a circle, no edges. */
export function fallbackMap(nTerritories) {
  const W = 1000, H = 700, R = 300;
  return {
    id: 'unknown', name: 'Unknown map (fallback layout)', width: W, height: H, regions: [],
    territories: Array.from({ length: nTerritories }, (_, i) => ({
      id: i, name: `#${i}`, region: 0,
      x: W / 2 + R * Math.cos((2 * Math.PI * i) / nTerritories - Math.PI / 2),
      y: H / 2 + R * Math.sin((2 * Math.PI * i) / nTerritories - Math.PI / 2),
    })),
    adjacency: [],
  };
}
