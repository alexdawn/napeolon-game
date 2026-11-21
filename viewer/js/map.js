// SVG map view: territories as nodes, adjacency as edges, region halos, and the action trail
// (marks from trail.js: placements, attack/move/fortify arrows, numbered steps).
import { stepsLabel, markLabel } from './trail.js';
import { seatColor, regionColor } from './colors.js';

const NS = 'http://www.w3.org/2000/svg';
function el(name, attrs = {}, parent) {
  const e = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) if (v !== undefined && v !== null) e.setAttribute(k, v);
  if (parent) parent.appendChild(e);
  return e;
}

export class MapView {
  /**
   * @param opts.onMarkHover(mark|null)  hovering a trail mark (for linking with the action log)
   * @param opts.onMarkClick(mark)       clicking a trail mark
   * @param opts.describeMark(mark)      tooltip text for a mark
   */
  constructor(container, { onTerritoryClick, onMarkHover, onMarkClick, describeMark } = {}) {
    this.container = container;
    this.onTerritoryClick = onTerritoryClick;
    this.onMarkHover = onMarkHover;
    this.onMarkClick = onMarkClick;
    this.describeMark = describeMark;
    this.map = null;
    this.nodes = new Map(); // territory id -> {g, body, count, title, t}
    this.markEls = new Map(); // mark key -> [elements]
  }

  /** Build static geometry for a map. */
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
    // Arrowheads: filled (conquered / moves), open (partial), bar (repelled).
    const mk = (id, viewBox, d, cls, refX = 8) => {
      const m = el('marker', { id, viewBox, refX, refY: '5', markerWidth: '4.5', markerHeight: '4.5', orient: 'auto-start-reverse', markerUnits: 'strokeWidth' }, defs);
      el('path', { d, class: cls }, m);
    };
    mk('ah-fill', '0 0 10 10', 'M0,0 L10,5 L0,10 z', 'ah-fill');
    mk('ah-open', '0 0 10 10', 'M1,1 L9,5 L1,9', 'ah-open');
    mk('ah-bar', '0 0 10 10', 'M5,0 L5,10', 'ah-bar', 5);
    mk('ah-move', '0 0 10 10', 'M0,0 L10,5 L0,10 z', 'ah-move');

    const byId = map._byId || new Map(terrs.map((t) => [t.id, t]));
    const gRegions = el('g', { class: 'regions' }, svg);
    const gEdges = el('g', { class: 'edges' }, svg);
    this.gUnder = el('g', { class: 'trail-under' }, svg);
    const gNodes = el('g', { class: 'nodes' }, svg);
    this.gArrows = el('g', { class: 'trail-arrows' }, svg);
    const gRegionLabels = el('g', { class: 'region-labels' }, svg);
    this.gLabels = el('g', { class: 'trail-labels' }, svg);

    const haloR = this.r * 2.4;
    for (const t of terrs) el('circle', { cx: t.x, cy: t.y, r: haloR, class: 'region-halo', fill: regionColor(t.region) }, gRegions);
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
      const g = el('g', { class: 'terr', 'data-id': t.id }, gNodes);
      const title = el('title', {}, g);
      const body = el('circle', { cx: t.x, cy: t.y, r: this.r, class: 'body', fill: seatColor(-1) }, g);
      const count = el('text', { x: t.x, y: t.y, class: 'count' }, g);
      const name = el('text', { x: t.x, y: t.y + this.r + 13, class: 'name' }, g);
      name.textContent = t.name ?? `#${t.id}`;
      g.addEventListener('click', () => this.onTerritoryClick && this.onTerritoryClick(t.id));
      this.nodes.set(t.id, { g, body, count, title, t });
    }
    this.pillFont = Math.max(11, Math.min(15, this.r * 0.6));
    this.svg.style.setProperty('--pill-font', `${this.pillFont}px`);
    this.container.appendChild(svg);
  }

  /** Update ownership/army labels from a state. */
  renderState(state) {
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
  }

  // ------------------------------------------------------------ trail

  /** Draw trail marks (see trail.js buildTrail). */
  drawTrail(marks) {
    this.gUnder.textContent = '';
    this.gArrows.textContent = '';
    this.gLabels.textContent = '';
    this.markEls.clear();
    this.marks = marks;
    // Draw current last so it sits on top; future first.
    const order = { future: 0, past: 1, current: 2 };
    const sorted = [...marks].sort((a, b) => order[a.state] - order[b.state] || a.emphasis - b.emphasis);
    for (const m of sorted) this.drawMark(m, '');
    this.svg?.classList.remove('trail-hovering');
  }

  drawMark(m, extraClass) {
    const r = this.r;
    const pos = (id) => this.nodes.get(id)?.t;
    const cls = `mark mark-${m.type} state-${m.state}${m.outcome ? ' outcome-' + m.outcome : ''}${extraClass ? ' ' + extraClass : ''}`;
    const groups = {
      under: el('g', { class: cls, opacity: m.emphasis.toFixed(2) }, this.gUnder),
      arrow: el('g', { class: cls, opacity: m.emphasis.toFixed(2) }, this.gArrows),
      label: el('g', { class: cls, opacity: Math.max(0.55, m.emphasis).toFixed(2) }, this.gLabels),
    };
    const steps = stepsLabel(m.steps);
    const label = markLabel(m);
    let lx, ly;

    if (m.type === 'place') {
      const t = pos(m.territory);
      if (!t) return;
      el('circle', { cx: t.x, cy: t.y, r: r * 1.75, class: 'tr-glow' }, groups.under);
      el('circle', { cx: t.x, cy: t.y, r: r + 5, class: 'tr-ring' }, groups.under);
      lx = t.x + r * 0.45; ly = t.y - r - this.pillFont * 0.7;
      this.pill(groups.label, lx, ly, steps, label, 'start');
    } else {
      const a = pos(m.from), b = pos(m.to);
      if (!a || !b || a === b) return;
      const dx = b.x - a.x, dy = b.y - a.y, d = Math.hypot(dx, dy) || 1;
      const ux = dx / d, uy = dy / d;
      const sx = a.x + ux * (r + 4), sy = a.y + uy * (r + 4);
      const ex = b.x - ux * (r + 8), ey = b.y - uy * (r + 8);
      const bend = 0.13 + 0.16 * (m.slot || 0);
      const mx = (sx + ex) / 2 - uy * d * bend, my = (sy + ey) / 2 + ux * d * bend;
      let head = 'ah-move';
      if (m.type === 'attack') head = m.outcome === 'conquered' ? 'ah-fill' : m.outcome === 'repelled' ? 'ah-bar' : 'ah-open';
      el('path', { d: `M${sx},${sy} Q${mx},${my} ${ex},${ey}`, class: 'tr-arrow-halo' }, groups.arrow);
      el('path', { d: `M${sx},${sy} Q${mx},${my} ${ex},${ey}`, class: 'tr-arrow', 'marker-end': `url(#${head})` }, groups.arrow);
      if (m.type === 'attack' && m.conquered) el('circle', { cx: b.x, cy: b.y, r: r + 6, class: 'tr-ring conquered' }, groups.under);
      if (m.state === 'current') el('circle', { cx: a.x, cy: a.y, r: r + 5, class: 'tr-ring source' }, groups.under);
      // Label at the curve's midpoint (quadratic Bézier at t=0.5).
      lx = 0.25 * sx + 0.5 * mx + 0.25 * ex;
      ly = 0.25 * sy + 0.5 * my + 0.25 * ey;
      this.pill(groups.label, lx, ly, steps, label, 'middle');
    }

    const title = this.describeMark ? this.describeMark(m) : '';
    for (const g of Object.values(groups)) {
      if (title) el('title', {}, g).textContent = title;
      g.addEventListener('mouseenter', () => this.onMarkHover && this.onMarkHover(m));
      g.addEventListener('mouseleave', () => this.onMarkHover && this.onMarkHover(null));
      g.addEventListener('click', (e) => { e.stopPropagation(); if (this.onMarkClick) this.onMarkClick(m); });
    }
    const list = this.markEls.get(m.key) || [];
    list.push(...Object.values(groups));
    this.markEls.set(m.key, list);
  }

  /** Step-number chip (dark) followed by a label chip, e.g. [1, 3][+5]. */
  pill(parent, x, y, steps, label, anchor) {
    const fs = this.pillFont, cw = fs * 0.6, h = fs + 7, padX = 5;
    const sw = steps.length * cw + padX * 2;
    const lw = label ? label.length * cw + padX * 2 : 0;
    const total = sw + lw;
    const x0 = anchor === 'middle' ? x - total / 2 : x;
    const y0 = y - h / 2;
    const g = el('g', { class: 'tr-pill' }, parent);
    el('rect', { x: x0, y: y0, width: total, height: h, rx: h / 2, class: 'pill-bg' }, g);
    el('rect', { x: x0, y: y0, width: sw, height: h, rx: h / 2, class: 'pill-steps' }, g);
    if (lw) el('rect', { x: x0 + sw - h / 2, y: y0, width: h / 2, height: h, class: 'pill-steps' }, g);
    const st = el('text', { x: x0 + sw / 2, y, class: 'pill-steps-text' }, g);
    st.textContent = steps;
    if (lw) {
      const lt = el('text', { x: x0 + sw + lw / 2, y, class: 'pill-label-text' }, g);
      lt.textContent = label;
    }
  }

  /**
   * Hover link from the action log: emphasise marks with these keys and dim the rest.
   * `preview` marks (for an action outside the drawn trail) are drawn temporarily.
   */
  hover(keys, preview = []) {
    for (const els of this.markEls.values()) for (const g of els) g.classList.remove('hovered');
    this.gLabels.querySelectorAll('.preview').forEach((g) => g.remove());
    this.gArrows.querySelectorAll('.preview').forEach((g) => g.remove());
    this.gUnder.querySelectorAll('.preview').forEach((g) => g.remove());
    for (const k of [...this.markEls.keys()]) if (k.startsWith('preview:')) this.markEls.delete(k);
    const any = (keys && keys.size) || preview.length;
    this.svg?.classList.toggle('trail-hovering', Boolean(any));
    if (!any) return;
    for (const k of keys || []) for (const g of this.markEls.get(k) || []) g.classList.add('hovered');
    for (const m of preview) this.drawMark({ ...m, key: 'preview:' + m.key, emphasis: 1 }, 'preview hovered');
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
