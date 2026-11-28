// SVG map view. Territories are drawn as shapes when a shapes file is loaded (see shapes.js),
// otherwise as nodes joined by adjacency edges. On top: army badges, the action trail (marks from
// trail.js), pan/zoom (panzoom.js) and a territory tooltip.
import { stepsLabel, markLabel } from './trail.js';
import { seatColor, regionColor } from './colors.js';
import { PanZoom, screenScale } from './panzoom.js';
import { medianNearest } from './shapes.js';
import { SeaLayer } from './seamap.js';
import { hasSeas } from './naval.js';
import { ArmyLayer } from './armylayer.js';
import { armiesByTerritory, armyLine, trainOf } from './armies.js';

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

export class MapView {
  /**
   * @param opts.onMarkHover(mark|null)  hovering a trail mark (linked with the action log)
   * @param opts.onMarkClick(mark)       clicking a trail mark
   * @param opts.describeMark(mark)      tooltip text for a mark
   * @param opts.onSeaClick(sea, event)  clicking a sea zone or its ship badges (naval maps)
   */
  constructor(container, { onTerritoryClick, onSeaClick, onMarkHover, onMarkClick, describeMark } = {}) {
    this.container = container;
    this.onTerritoryClick = onTerritoryClick;
    this.onSeaClick = onSeaClick;
    this.onMarkHover = onMarkHover;
    this.onMarkClick = onMarkClick;
    this.describeMark = describeMark;
    this.map = null;
    this.nodes = new Map(); // territory id -> {g, body, count, nameG, t}
    this.shapeEls = new Map(); // territory id -> <path>
    this.markEls = new Map(); // mark key -> [elements]
    this.marks = [];
    this.showAllEdges = false;
    new ResizeObserver(() => this.onZoom()).observe(container);
  }

  /** Build static geometry for a map. `shapeInfo` is analyzeShapes(map, shapes) or null. */
  setMap(map, namer, shapeInfo = null) {
    this.map = map;
    this.namer = namer;
    this.shapeInfo = shapeInfo && shapeInfo.paths.size ? shapeInfo : null;
    const sh = this.shapeInfo;
    this.container.textContent = '';
    this.nodes.clear();
    this.shapeEls.clear();
    this.lastOwner = null;
    const W = map.width || 1000, H = map.height || 700;
    const terrs = map.territories || [];
    this.spacing = medianNearest(terrs);
    this.r = sh
      ? Math.max(6, Math.min(20, this.spacing * 0.32))
      : Math.max(10, Math.min(26, Math.sqrt((W * H) / Math.max(1, terrs.length)) / 6.5));
    this.nameFont = sh ? Math.max(7, Math.min(13, this.spacing * 0.2)) : 11.5;
    this.pillFont = Math.max(8, Math.min(15, this.r * 0.6));
    const pad = sh ? 12 : this.r * 2.2;
    const svg = el('svg', { viewBox: `${-pad} ${-pad} ${W + 2 * pad} ${H + 2 * pad}`, preserveAspectRatio: 'xMidYMid meet', role: 'img', class: sh ? 'has-shapes' : '' });
    this.svg = svg;
    this.container.style.setProperty('--map-aspect', String(Math.max(0.55, Math.min(1.8, (W + 2 * pad) / (H + 2 * pad))).toFixed(3)));
    const defs = el('defs', {}, svg);
    // Arrowheads: filled (conquered / moves), open (partial), bar (repelled).
    const mk = (id, d, cls, refX = 8) => {
      const m = el('marker', { id, viewBox: '0 0 10 10', refX, refY: '5', markerWidth: '4.5', markerHeight: '4.5', orient: 'auto-start-reverse', markerUnits: 'strokeWidth' }, defs);
      el('path', { d, class: cls }, m);
    };
    mk('ah-fill', 'M0,0 L10,5 L0,10 z', 'ah-fill');
    mk('ah-open', 'M1,1 L9,5 L1,9', 'ah-open');
    mk('ah-bar', 'M5,0 L5,10', 'ah-bar', 5);
    mk('ah-move', 'M0,0 L10,5 L0,10 z', 'ah-move');
    if (hasSeas(map)) mk('ah-sea', 'M0,0 L10,5 L0,10 z', 'ah-sea');

    const vp = el('g', { class: 'viewport' }, svg);
    this.viewport = vp;
    const gShapes = el('g', { class: 'shapes' }, vp);
    const gBorders = el('g', { class: 'borders' }, vp);
    const gRegions = el('g', { class: 'regions' }, vp);
    const gEdges = el('g', { class: 'edges' }, vp);
    this.gUnder = el('g', { class: 'trail-under' }, vp);
    const gNodes = el('g', { class: 'nodes' }, vp);
    this.gArrows = el('g', { class: 'trail-arrows' }, vp);
    this.gNames = el('g', { class: 'names' }, vp);
    this.gRegionLabels = el('g', { class: 'region-labels' }, vp);
    this.gLabels = el('g', { class: 'trail-labels' }, vp);

    const byId = map._byId || new Map(terrs.map((t) => [t.id, t]));
    if (sh) {
      for (const t of terrs) {
        const d = sh.paths.get(t.id);
        if (!d) continue;
        const shape = el('path', { d, class: 'shape', 'data-id': t.id, 'fill-rule': 'evenodd' }, gShapes);
        shape.addEventListener('click', (e) => this.onTerritoryClick && this.onTerritoryClick(t.id, e));
        this.shapeEls.set(t.id, shape);
      }
      if (sh.coast) el('path', { d: sh.coast, class: 'coast' }, gBorders);
      if (sh.regionBorders) el('path', { d: sh.regionBorders, class: 'region-border' }, gBorders);
    } else {
      const haloR = this.r * 2.4;
      for (const t of terrs) el('circle', { cx: t.x, cy: t.y, r: haloR, class: 'region-halo', fill: regionColor(t.region) }, gRegions);
    }

    // Region labels: above the region (node maps) or at the centroid of its label points (shape maps).
    this.regionLabels = [];
    for (const reg of map.regions || []) {
      const mem = terrs.filter((t) => t.region === reg.id);
      if (!mem.length) continue;
      const cx = mem.reduce((s, t) => s + t.x, 0) / mem.length;
      const cy = sh ? mem.reduce((s, t) => s + t.y, 0) / mem.length : Math.min(...mem.map((t) => t.y)) - this.r * 1.6;
      const g = el('g', {}, this.gRegionLabels);
      const lab = el('text', { x: 0, y: 0, class: 'region-label', 'text-anchor': 'middle' }, g);
      lab.textContent = reg.name ?? `Region ${reg.id}`;
      this.regionLabels.push({ g, x: cx, y: cy });
    }

    const sea = sh ? new Set(sh.seaLanes.map(([a, b]) => `${a}-${b}`)) : null;
    for (const pair of map.adjacency || []) {
      const a = byId.get(pair[0]), b = byId.get(pair[1]);
      if (!a || !b) continue;
      let cls = a.region === b.region ? 'edge' : 'edge cross';
      if (sh && this.shapeEls.has(a.id) && this.shapeEls.has(b.id)) cls = sea.has(`${pair[0]}-${pair[1]}`) ? 'edge sea' : 'edge land';
      el('line', { x1: a.x, y1: a.y, x2: b.x, y2: b.y, class: cls }, gEdges);
    }
    svg.classList.toggle('show-all-edges', this.showAllEdges);

    for (const t of terrs) {
      const g = el('g', { class: 'terr', 'data-id': t.id, transform: `translate(${t.x} ${t.y})` }, gNodes);
      const body = el('circle', { cx: 0, cy: 0, r: this.r, class: 'body' }, g);
      const count = el('text', { x: 0, y: 0, class: 'count', style: `font-size:${(this.r * 0.68).toFixed(1)}px` }, g);
      const nameG = el('g', {}, this.gNames);
      const name = el('text', { x: 0, y: 0, class: 'name', style: `font-size:${this.nameFont}px` }, nameG);
      name.textContent = t.name ?? `#${t.id}`;
      g.addEventListener('click', (e) => this.onTerritoryClick && this.onTerritoryClick(t.id, e));
      this.nodes.set(t.id, { g, body, count, nameG, name, t });
    }
    // Naval maps: sea zones, coast links and ship badges (seamap.js).
    this.seas = hasSeas(map)
      ? new SeaLayer(map, vp, { edgesBefore: gEdges, nodesBefore: gNodes, badgesBefore: this.gArrows, namesParent: this.gNames }, this.r, this.nameFont,
        (id, e) => this.onSeaClick && this.onSeaClick(id, e))
      : null;

    // Marshal ruleset: army badges (drawn only when a state has armies).
    this.armies = new ArmyLayer(byId, vp, this.gArrows, this.r);

    this.container.appendChild(svg);
    this.tip = hel('div', 'map-tip', this.container);
    this.tip.hidden = true;
    this.buildControls();
    this.panzoom = new PanZoom(svg, vp, () => this.onZoom());
    this.bindTooltip();
    this.onZoom();
    if (this.interactive) this.setInteractive(this.interactive);
  }

  buildControls() {
    const ctl = hel('div', 'map-ctl', this.container);
    const btn = (label, title, fn) => {
      const b = hel('button', 'icon-btn small', ctl);
      b.type = 'button'; b.textContent = label; b.title = title;
      b.addEventListener('click', fn);
      return b;
    };
    btn('+', 'Zoom in (wheel / pinch / double-click)', () => this.panzoom.zoomBy(1.6));
    btn('−', 'Zoom out', () => this.panzoom.zoomBy(1 / 1.6));
    btn('⟲', 'Reset zoom', () => this.panzoom.reset());
    if (this.shapeInfo) {
      const b = btn('⋯', 'Show all adjacency lines (land borders as well as sea lanes)', () => {
        this.showAllEdges = !this.showAllEdges;
        this.svg.classList.toggle('show-all-edges', this.showAllEdges);
        b.classList.toggle('on', this.showAllEdges);
        b.setAttribute('aria-pressed', String(this.showAllEdges));
      });
      b.classList.toggle('on', this.showAllEdges);
      b.setAttribute('aria-pressed', String(this.showAllEdges));
    }
  }

  bindTooltip() {
    const tip = this.tip;
    const hide = () => { tip.hidden = true; this.tipId = null; };
    this.svg.addEventListener('pointermove', (e) => {
      if (e.pointerType === 'touch' || this.svg.classList.contains('panning')) { hide(); return; }
      const target = e.target.closest?.('.shape, .terr, .sea-zone, .ship-stack, .army-stack');
      if (!target) { hide(); return; }
      const id = target.dataset.sea !== undefined ? `sea:${target.dataset.sea}` : Number(target.dataset.id);
      if (id !== this.tipId) { this.tipId = id; this.fillTip(id); }
      tip.hidden = false;
      const rect = this.container.getBoundingClientRect();
      let x = e.clientX - rect.left + 14, y = e.clientY - rect.top + 14;
      if (x + tip.offsetWidth > rect.width - 4) x = e.clientX - rect.left - tip.offsetWidth - 10;
      if (y + tip.offsetHeight > rect.height - 4) y = e.clientY - rect.top - tip.offsetHeight - 10;
      tip.style.left = `${x}px`; tip.style.top = `${y}px`;
    });
    this.svg.addEventListener('pointerleave', hide);
  }

  fillTip(id) {
    if (typeof id === 'string' && id.startsWith('sea:')) { this.seas?.fillTip(this.tip, Number(id.slice(4)), this.namer); return; }
    const n = this.nodes.get(id);
    if (!n || !this.state) return;
    const reg = this.map._regionById?.get(n.t.region);
    const owner = id < this.state.owner.length ? this.state.owner[id] : -1;
    const armies = id < this.state.armies.length ? this.state.armies[id] : 0;
    const tip = this.tip;
    tip.textContent = '';
    hel('div', 'tip-name', tip).textContent = n.t.name ?? `#${id}`;
    hel('div', 'tip-region', tip).textContent = reg ? `${reg.name}${reg.bonus != null ? ` (+${reg.bonus})` : ''}` : `Region ${n.t.region}`;
    const o = hel('div', 'tip-owner', tip);
    const sw = hel('span', 'sw', o); sw.style.background = seatColor(owner);
    o.append(owner >= 0 ? this.namer.player(owner) : 'unowned');
    hel('div', 'tip-armies', tip).textContent = `${armies} armies`;
    for (const m of armiesByTerritory(this.state).get(id) || []) hel('div', 'tip-ship', tip).textContent = armyLine(m, trainOf(m, this.header));
  }

  /**
   * Victory cities (scenario logs): a star on each city's territory and the city in its label.
   * `cities` is a Map territory id -> city name (log.js `victoryCities`), or null.
   */
  setVictoryCities(cities) {
    for (const n of this.nodes.values()) {
      n.star?.remove();
      n.star = null;
      n.name.textContent = n.t.name ?? `#${n.t.id}`;
      n.name.classList.remove('vp-name');
    }
    for (const [id, city] of cities || []) {
      const n = this.nodes.get(id);
      if (!n) continue;
      const star = el('text', { x: (this.r * 0.85).toFixed(1), y: (-this.r * 0.75).toFixed(1), class: 'vp-star', style: `font-size:${(this.r * 0.9).toFixed(1)}px` }, n.g);
      star.textContent = '★';
      el('title', {}, star).textContent = `${city} (victory city, 1 VP)`;
      n.star = star;
      n.name.textContent = `★ ${city} · ${n.t.name ?? '#' + n.t.id}`;
      n.name.classList.add('vp-name');
    }
  }

  /** Resize badges, names and labels for the zoom level, and redraw the trail to match. */
  onZoom() {
    if (!this.svg || !this.panzoom) return;
    const ppu = this.panzoom.pxPerUnit();
    if (!(ppu > 0)) return;
    const k = this.panzoom.view.k;
    const ns = screenScale(this.r, ppu, k, 6, Math.max(13, this.r * ppu));
    const nl = screenScale(this.nameFont, ppu, k, 9, Math.max(11.5, this.nameFont * ppu));
    const rl = screenScale(13, ppu, k, 10, Math.max(13, 13 * ppu));
    this.ls = screenScale(this.pillFont, ppu, k, 9.5, Math.max(12.5, this.pillFont * ppu));
    this.effR = this.r * ns;
    this.svg.style.setProperty('--px', `${(1 / (ppu * k)).toFixed(4)}px`);
    for (const n of this.nodes.values()) {
      n.g.setAttribute('transform', `translate(${n.t.x} ${n.t.y}) scale(${ns.toFixed(4)})`);
      n.nameG.setAttribute('transform', `translate(${n.t.x} ${(n.t.y + this.effR + 2 / (ppu * k)).toFixed(2)}) scale(${nl.toFixed(4)})`);
    }
    this.seas?.onZoom(ns, nl, this.effR, 1 / (ppu * k));
    this.armies?.onZoom(ns);
    for (const r of this.regionLabels) r.g.setAttribute('transform', `translate(${r.x} ${r.y}) scale(${rl.toFixed(4)})`);
    // Names would collide when territories are close on screen: show them only when there is room.
    this.svg.classList.toggle('names-hidden', Boolean(this.shapeInfo) && this.spacing * ppu * k < 58);
    this.svg.classList.toggle('zoomed', k > 1.01);
    if (this.marks.length) this.drawTrail(this.marks, { keepHover: true });
  }

  /** Update owner colours and army counts from a state. */
  renderState(state) {
    if (!this.map) return;
    this.state = state;
    const last = this.lastOwner;
    for (const [id, n] of this.nodes) {
      const owner = id < state.owner.length ? state.owner[id] : -1;
      const armies = id < state.armies.length ? state.armies[id] : 0;
      if (!last || last[id] !== owner) {
        const c = seatColor(owner);
        n.body.style.fill = c;
        const s = this.shapeEls.get(id);
        if (s) s.style.fill = c;
      }
      n.count.textContent = String(armies);
      n.g.classList.toggle('eliminated-owner', owner >= 0 && state.alive[owner] === false);
    }
    this.lastOwner = Int32Array.from(state.owner);
    this.seas?.render(state);
    this.armies?.render(state);
    if (this.tipId != null && !this.tip.hidden) this.fillTip(this.tipId);
  }

  /**
   * Highlight territories for interactive play: `selectable` ids can be clicked now, `selected`
   * is the chosen one (or null), `targets` are valid second clicks. Everything else is dimmed.
   * Pass null to switch the highlighting off. Kept across renderState calls.
   */
  setInteractive(opts) {
    this.interactive = opts || null;
    if (!this.svg) return;
    const on = Boolean(opts);
    const sel = new Set(opts?.selectable || []);
    const tg = new Set(opts?.targets || []);
    const chosen = opts?.selected ?? null;
    this.svg.classList.toggle('interactive', on);
    for (const [id, n] of this.nodes) {
      const flags = {
        selectable: on && sel.has(id) && id !== chosen,
        selected: on && id === chosen,
        target: on && tg.has(id),
        dim: on && !sel.has(id) && !tg.has(id) && id !== chosen,
      };
      const shape = this.shapeEls.get(id);
      for (const [k, v] of Object.entries(flags)) {
        n.g.classList.toggle(k, v);
        if (shape) shape.classList.toggle(k, v);
      }
    }
    this.seas?.setInteractive(on ? opts.seas || { selectable: [], selected: null, targets: [] } : null);
  }

  /** Naval maps: a short note under each listed sea (Map sea id -> text), e.g. own ships' moves left. */
  setSeaNotes(notes) {
    this.seas?.setNotes(notes);
  }

  /** Screen position (client coordinates) of a territory's badge, for anchoring popovers. */
  clientPos(id) {
    if (typeof id === 'string' && id.startsWith('sea:')) {
      const g = this.seas?.zones.get(Number(id.slice(4)))?.g.querySelector('.sea-body');
      if (!g) return null;
      const r = g.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2, r: r.width / 2 };
    }
    const n = this.nodes.get(id);
    if (!n) return null;
    const r = n.body.getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2, r: r.width / 2 };
  }

  // ------------------------------------------------------------ trail

  /** Draw trail marks (see trail.js buildTrail). */
  drawTrail(marks, { keepHover = false } = {}) {
    const hover = keepHover ? this.hoverState : null;
    this.gUnder.textContent = '';
    this.gArrows.textContent = '';
    this.gLabels.textContent = '';
    this.markEls.clear();
    this.marks = marks;
    const order = { future: 0, past: 1, current: 2 };
    const sorted = [...marks].sort((a, b) => order[a.state] - order[b.state] || a.emphasis - b.emphasis);
    for (const m of sorted) this.drawMark(m, '');
    this.svg?.classList.remove('trail-hovering');
    if (hover) this.hover(hover.keys, hover.preview);
    else this.hoverState = null;
  }

  shapeOverlay(parent, id, cls) {
    const d = this.shapeInfo?.paths.get(id);
    if (d) el('path', { d, class: `sh-hl ${cls}`, 'fill-rule': 'evenodd' }, parent);
  }

  drawMark(m, extraClass) {
    const r = this.effR ?? this.r;
    const pos = (id, sea = false) => (sea ? this.seas?.pos(id) : this.nodes.get(id)?.t);
    const cls = `mark mark-${m.type} state-${m.state}${m.outcome ? ' outcome-' + m.outcome : ''}${extraClass ? ' ' + extraClass : ''}`;
    const groups = {
      under: el('g', { class: cls, opacity: m.emphasis.toFixed(2) }, this.gUnder),
      arrow: el('g', { class: cls, opacity: m.emphasis.toFixed(2) }, this.gArrows),
      label: el('g', { class: cls, opacity: Math.max(0.55, m.emphasis).toFixed(2) }, this.gLabels),
    };
    const steps = stepsLabel(m.steps);
    const label = markLabel(m);

    if (m.type === 'place') {
      const t = pos(m.territory);
      if (!t) return;
      this.shapeOverlay(groups.under, m.territory, 'placed');
      el('circle', { cx: t.x, cy: t.y, r: r * 1.75, class: 'tr-glow' }, groups.under);
      el('circle', { cx: t.x, cy: t.y, r: r * 1.25, class: 'tr-ring' }, groups.under);
      this.pill(groups.label, t.x + r * 0.45, t.y - r - this.pillFont * this.ls * 0.75, steps, label, 'start');
    } else if (m.zone !== undefined) {
      // Naval point marks at a sea zone (build, sea_battle).
      const z = pos(m.zone, true);
      if (!z) return;
      el('circle', { cx: z.x, cy: z.y, r: r * 1.6, class: 'tr-glow' }, groups.under);
      el('circle', { cx: z.x, cy: z.y, r: r * 1.15, class: `tr-ring${m.type === 'sea_battle' ? ' sea-battle' : ''}` }, groups.under);
      this.pill(groups.label, z.x + r * 0.45, z.y + r + this.pillFont * this.ls * 0.75, steps, label, 'start');
    } else {
      const a = pos(m.from, m.fromSea), b = pos(m.to, m.toSea);
      if (!a || !b || a === b) return;
      if (m.toSea) { /* no territory overlay for a sea target */ } else if (m.type === 'attack' || m.type === 'landing') {
        this.shapeOverlay(groups.under, m.to, m.conquered ? 'conquered' : 'target');
        if (m.state === 'current' && !m.fromSea) this.shapeOverlay(groups.under, m.from, 'source');
      } else this.shapeOverlay(groups.under, m.to, 'moved');
      const dx = b.x - a.x, dy = b.y - a.y, d = Math.hypot(dx, dy) || 1;
      const ux = dx / d, uy = dy / d;
      const gap = Math.min(r + 4 * (this.ls || 1), d * 0.3);
      const sx = a.x + ux * gap, sy = a.y + uy * gap;
      const ex = b.x - ux * (gap + 3), ey = b.y - uy * (gap + 3);
      const bend = 0.13 + 0.16 * (m.slot || 0);
      const mx = (sx + ex) / 2 - uy * d * bend, my = (sy + ey) / 2 + ux * d * bend;
      let head = 'ah-move';
      if (m.type === 'sail') head = 'ah-sea';
      if (m.type === 'march') head = 'ah-fill';
      if (m.type === 'attack' || m.type === 'landing') head = m.outcome === 'conquered' ? 'ah-fill' : m.outcome === 'repelled' ? 'ah-bar' : 'ah-open';
      el('path', { d: `M${sx},${sy} Q${mx},${my} ${ex},${ey}`, class: 'tr-arrow-halo' }, groups.arrow);
      el('path', { d: `M${sx},${sy} Q${mx},${my} ${ex},${ey}`, class: 'tr-arrow', 'marker-end': `url(#${head})` }, groups.arrow);
      if ((m.type === 'attack' || m.type === 'landing') && m.conquered) el('circle', { cx: b.x, cy: b.y, r: r * 1.3, class: 'tr-ring conquered' }, groups.under);
      if (m.state === 'current') el('circle', { cx: a.x, cy: a.y, r: r * 1.25, class: 'tr-ring source' }, groups.under);
      // Label at the curve's midpoint (quadratic Bézier at t = 0.5).
      this.pill(groups.label, 0.25 * sx + 0.5 * mx + 0.25 * ex, 0.25 * sy + 0.5 * my + 0.25 * ey, steps, label, 'middle');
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

  /** Step-number chip (dark) followed by a label chip, e.g. [1, 3][+5]. Drawn at a zoom-independent screen size. */
  pill(parent, x, y, steps, label, anchor) {
    const fs = this.pillFont, cw = fs * 0.6, h = fs + 7, padX = 5;
    const sw = steps.length * cw + padX * 2;
    const lw = label ? label.length * cw + padX * 2 : 0;
    const total = sw + lw;
    const x0 = anchor === 'middle' ? -total / 2 : 0;
    const y0 = -h / 2;
    const g = el('g', { class: 'tr-pill', transform: `translate(${x.toFixed(2)} ${y.toFixed(2)}) scale(${(this.ls || 1).toFixed(4)})` }, parent);
    el('rect', { x: x0, y: y0, width: total, height: h, rx: h / 2, class: 'pill-bg' }, g);
    el('rect', { x: x0, y: y0, width: sw, height: h, rx: h / 2, class: 'pill-steps' }, g);
    if (lw) el('rect', { x: x0 + sw - h / 2, y: y0, width: h / 2, height: h, class: 'pill-steps' }, g);
    const st = el('text', { x: x0 + sw / 2, y: 0, class: 'pill-steps-text', style: `font-size:${fs}px` }, g);
    st.textContent = steps;
    if (lw) {
      const lt = el('text', { x: x0 + sw + lw / 2, y: 0, class: 'pill-label-text', style: `font-size:${fs}px` }, g);
      lt.textContent = label;
    }
  }

  /**
   * Hover link from the action log: emphasise marks with these keys and dim the rest.
   * `preview` marks (for an action outside the drawn trail) are drawn temporarily.
   */
  hover(keys, preview = []) {
    this.hoverState = (keys && keys.size) || preview.length ? { keys, preview } : null;
    for (const els of this.markEls.values()) for (const g of els) g.classList.remove('hovered');
    for (const layer of [this.gLabels, this.gArrows, this.gUnder]) layer.querySelectorAll('.preview').forEach((g) => g.remove());
    for (const k of [...this.markEls.keys()]) if (k.startsWith('preview:')) this.markEls.delete(k);
    this.svg?.classList.toggle('trail-hovering', Boolean(this.hoverState));
    if (!this.hoverState) return;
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
