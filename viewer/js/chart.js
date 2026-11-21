// Hand-rolled SVG line chart of per-seat stats from turn_end lines.
import { seatColor } from './colors.js';

const NS = 'http://www.w3.org/2000/svg';
function el(name, attrs = {}, parent) {
  const e = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v);
  if (parent) parent.appendChild(e);
  return e;
}

function niceStep(max, ticks = 4) {
  const raw = max / ticks;
  const mag = 10 ** Math.floor(Math.log10(raw || 1));
  const n = raw / mag;
  return (n <= 1 ? 1 : n <= 2 ? 2 : n <= 5 ? 5 : 10) * mag;
}

export class LineChart {
  /** onSeek(turnEnd) is called when the user clicks the chart. */
  constructor(container, { onSeek } = {}) {
    this.container = container;
    this.onSeek = onSeek;
    this.metric = 'territories';
    this.turnEnds = [];
    this.nSeats = 0;
    this.namer = null;
    this.markerTurn = null;
    this.tooltip = document.createElement('div');
    this.tooltip.className = 'tooltip';
    this.tooltip.hidden = true;
    this.ro = new ResizeObserver(() => this.draw());
    this.ro.observe(container);
  }

  setData(turnEnds, nSeats, namer) {
    this.turnEnds = turnEnds.filter((te) => Number.isFinite(te.turn));
    this.nSeats = nSeats;
    this.namer = namer;
    this.draw();
  }

  setMetric(m) { this.metric = m; this.draw(); }

  /** Vertical marker at a turn number (may be fractional or 0 for setup). */
  setMarker(turn) {
    this.markerTurn = turn;
    if (this.markerEl && this.x) {
      const x = this.x(turn);
      this.markerEl.setAttribute('x1', x);
      this.markerEl.setAttribute('x2', x);
      this.markerEl.style.display = turn == null ? 'none' : '';
    }
  }

  value(te, seat) {
    const arr = te[this.metric];
    if (!Array.isArray(arr)) return null;
    const v = arr[seat];
    if (typeof v === 'boolean') return v ? 1 : 0;
    return Number.isFinite(v) ? v : null;
  }

  draw() {
    const c = this.container;
    c.textContent = '';
    c.appendChild(this.tooltip);
    const W = c.clientWidth, H = c.clientHeight;
    if (!W || !H) return;
    const tes = this.turnEnds;
    if (!tes.length) {
      const p = document.createElement('div');
      p.className = 'log-empty';
      p.textContent = 'No turn_end lines in this log.';
      c.appendChild(p);
      return;
    }
    const m = { l: 34, r: 10, t: 10, b: 20 };
    const iw = W - m.l - m.r, ih = H - m.t - m.b;
    const minT = 0;
    const maxT = Math.max(1, tes[tes.length - 1].turn);
    let maxV = 0;
    for (const te of tes) for (let s = 0; s < this.nSeats; s++) maxV = Math.max(maxV, this.value(te, s) ?? 0);
    const step = niceStep(maxV || 1);
    const top = Math.max(step, Math.ceil(maxV / step) * step);
    const x = (t) => m.l + ((t - minT) / (maxT - minT)) * iw;
    const y = (v) => m.t + ih - (v / top) * ih;
    this.x = x;

    const svg = el('svg', { viewBox: `0 0 ${W} ${H}`, role: 'img', 'aria-label': `${this.metric} per player over turns` });
    for (let v = 0; v <= top + 1e-9; v += step) {
      el('line', { x1: m.l, x2: W - m.r, y1: y(v), y2: y(v), class: 'grid' }, svg);
      const lab = el('text', { x: m.l - 6, y: y(v) + 4, 'text-anchor': 'end', class: 'axis-label' }, svg);
      lab.textContent = String(Math.round(v * 100) / 100);
    }
    const tStep = niceStep(maxT, Math.max(2, Math.floor(iw / 70)));
    for (let t = tStep; t <= maxT; t += tStep) {
      const lab = el('text', { x: x(t), y: H - 5, 'text-anchor': 'middle', class: 'axis-label' }, svg);
      lab.textContent = String(t);
    }

    for (let s = 0; s < this.nSeats; s++) {
      let d = '';
      let pen = false;
      for (const te of tes) {
        const v = this.value(te, s);
        if (v === null) { pen = false; continue; }
        d += `${pen ? 'L' : 'M'}${x(te.turn).toFixed(1)},${y(v).toFixed(1)}`;
        pen = true;
      }
      if (d) el('path', { d, class: 'series', stroke: seatColor(s) }, svg);
    }

    const hover = el('line', { y1: m.t, y2: m.t + ih, class: 'hover-line', style: 'display:none' }, svg);
    const dots = el('g', { style: 'display:none' }, svg);
    this.markerEl = el('line', { y1: m.t - 4, y2: m.t + ih, class: 'marker' }, svg);
    this.setMarker(this.markerTurn);
    const hit = el('rect', { x: m.l, y: 0, width: iw, height: H, class: 'hit' }, svg);

    const nearest = (evt) => {
      const rect = svg.getBoundingClientRect();
      const px = ((evt.clientX - rect.left) / rect.width) * W;
      const t = minT + ((px - m.l) / iw) * (maxT - minT);
      // binary search turn_end by turn
      let lo = 0, hi = tes.length - 1;
      while (lo < hi) { const mid = (lo + hi) >> 1; if (tes[mid].turn < t) lo = mid + 1; else hi = mid; }
      if (lo > 0 && Math.abs(tes[lo - 1].turn - t) < Math.abs(tes[lo].turn - t)) lo--;
      return tes[lo];
    };
    hit.addEventListener('mousemove', (evt) => {
      const te = nearest(evt);
      const hx = x(te.turn);
      hover.setAttribute('x1', hx); hover.setAttribute('x2', hx); hover.style.display = '';
      dots.textContent = '';
      dots.style.display = '';
      const rows = [];
      for (let s = 0; s < this.nSeats; s++) {
        const v = this.value(te, s);
        if (v === null) continue;
        el('circle', { cx: hx, cy: y(v), r: 4, fill: seatColor(s), class: 'dot' }, dots);
        rows.push({ s, v });
      }
      rows.sort((a, b) => b.v - a.v);
      const tt = this.tooltip;
      tt.textContent = '';
      const head = document.createElement('div');
      head.innerHTML = `<b>Turn ${te.turn}</b> <span class="muted">· ${this.metric}</span>`;
      tt.appendChild(head);
      for (const { s, v } of rows) {
        const row = document.createElement('div');
        row.className = 'row';
        const sw = document.createElement('span'); sw.className = 'sw'; sw.style.background = seatColor(s);
        const nm = document.createElement('span'); nm.textContent = this.namer ? this.namer.player(s) : `Seat ${s}`;
        const b = document.createElement('b'); b.textContent = String(v);
        row.append(sw, nm, b);
        tt.appendChild(row);
      }
      tt.hidden = false;
      const rect = svg.getBoundingClientRect();
      const left = (hx / W) * rect.width;
      const ttW = tt.offsetWidth;
      tt.style.left = `${left + 12 + ttW > rect.width ? left - ttW - 12 : left + 12}px`;
      tt.style.top = '6px';
    });
    hit.addEventListener('mouseleave', () => {
      hover.style.display = 'none'; dots.style.display = 'none'; this.tooltip.hidden = true;
    });
    hit.addEventListener('click', (evt) => { if (this.onSeek) this.onSeek(nearest(evt)); });
    c.insertBefore(svg, this.tooltip);
  }
}
