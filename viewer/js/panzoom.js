// Pan and zoom for the map SVG: wheel, drag, pinch, double-click, and buttons.
// The pure helpers at the top (zoomAt, clampView, screenSize) are unit tested under node.

/** Zoom view {k, x, y} to scale k2 keeping user-space point (px, py) fixed on screen. */
export function zoomAt(view, k2, px, py) {
  const f = k2 / view.k;
  return { k: k2, x: px - (px - view.x) * f, y: py - (py - view.y) * f };
}

/**
 * Keep the content box `vb` = {x, y, w, h} covering the viewport (no empty margins once zoomed in),
 * and k within [minK, maxK]. With transform translate(x, y) scale(k) the content spans
 * [x + k·vb.x, x + k·(vb.x + vb.w)].
 */
export function clampView(view, vb, minK = 1, maxK = 16) {
  const k = Math.min(maxK, Math.max(minK, view.k));
  const lo = (a, w) => a + w - k * (a + w), hi = (a) => a - k * a;
  const cl = (v, a, w) => Math.min(hi(a), Math.max(lo(a, w), v));
  return { k, x: cl(view.x, vb.x, vb.w), y: cl(view.y, vb.y, vb.h) };
}

/**
 * Screen size for an element whose natural size is `base` user units: grows with zoom like the map
 * but is clamped to [min, max] screen pixels. Returns the scale factor to apply in user space.
 */
export function screenScale(base, pxPerUnit, k, min, max) {
  const natural = base * pxPerUnit * k;
  if (!(natural > 0)) return 1;
  const s = Math.min(max, Math.max(min, natural));
  return s / natural;
}

export class PanZoom {
  /**
   * @param svg       the <svg> element (its viewBox defines the content box)
   * @param viewport  the <g> that receives transform="translate scale"
   * @param onChange  called (view) after every change, at most once per frame
   */
  constructor(svg, viewport, onChange) {
    this.svg = svg;
    this.viewport = viewport;
    this.onChange = onChange;
    const vb = svg.viewBox.baseVal;
    this.vb = { x: vb.x, y: vb.y, w: vb.width, h: vb.height };
    this.view = { k: 1, x: 0, y: 0 };
    this.pointers = new Map();
    this.suppressClick = false;
    this._raf = null;

    svg.addEventListener('wheel', (e) => {
      e.preventDefault();
      const p = this.toUser(e.clientX, e.clientY);
      const dy = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
      this.set(zoomAt(this.view, this.view.k * Math.exp(-dy * 0.0018), p.x, p.y));
    }, { passive: false });
    svg.addEventListener('dblclick', (e) => {
      const p = this.toUser(e.clientX, e.clientY);
      this.set(zoomAt(this.view, this.view.k * (e.shiftKey ? 0.5 : 2), p.x, p.y));
    });
    svg.addEventListener('pointerdown', (e) => this.down(e));
    svg.addEventListener('pointermove', (e) => this.move(e));
    svg.addEventListener('pointerup', (e) => this.up(e));
    svg.addEventListener('pointercancel', (e) => this.up(e));
    // Swallow the click that ends a drag, so marks/territories under the pointer don't fire.
    svg.addEventListener('click', (e) => {
      if (this.suppressClick) { e.stopPropagation(); e.preventDefault(); this.suppressClick = false; }
    }, true);
    this.apply();
  }

  /** Screen -> user coordinates of the svg (outside the viewport transform). */
  toUser(cx, cy) {
    const m = this.svg.getScreenCTM();
    if (!m) return { x: 0, y: 0 };
    const p = new DOMPoint(cx, cy).matrixTransform(m.inverse());
    return { x: p.x, y: p.y };
  }

  /** Screen pixels per user unit at k = 1. */
  pxPerUnit() {
    const m = this.svg.getScreenCTM();
    return m ? m.a : 1;
  }

  down(e) {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    this.pointers.set(e.pointerId, { x: e.clientX, y: e.clientY, x0: e.clientX, y0: e.clientY });
    this.panning = false;
    if (this.pointers.size === 2) this.startPinch();
  }

  startPinch() {
    const [a, b] = [...this.pointers.values()];
    this.pinch = { d: Math.hypot(a.x - b.x, a.y - b.y) || 1, view: { ...this.view }, mid: this.toUser((a.x + b.x) / 2, (a.y + b.y) / 2) };
    this.panning = true;
  }

  move(e) {
    const p = this.pointers.get(e.pointerId);
    if (!p) return;
    const dxs = e.clientX - p.x, dys = e.clientY - p.y;
    p.x = e.clientX; p.y = e.clientY;
    if (this.pointers.size === 2 && this.pinch) {
      const [a, b] = [...this.pointers.values()];
      const d = Math.hypot(a.x - b.x, a.y - b.y) || 1;
      const mid = this.toUser((a.x + b.x) / 2, (a.y + b.y) / 2);
      let v = zoomAt(this.pinch.view, this.pinch.view.k * (d / this.pinch.d), this.pinch.mid.x, this.pinch.mid.y);
      v = { ...v, x: v.x + (mid.x - this.pinch.mid.x), y: v.y + (mid.y - this.pinch.mid.y) };
      this.set(v);
      return;
    }
    if (this.pointers.size !== 1) return;
    if (!this.panning && Math.hypot(e.clientX - p.x0, e.clientY - p.y0) > 4) {
      this.panning = true;
      try { this.svg.setPointerCapture(e.pointerId); } catch { /* ignore */ }
      this.svg.classList.add('panning');
    }
    if (this.panning) {
      const s = 1 / this.pxPerUnit();
      this.set({ k: this.view.k, x: this.view.x + dxs * s, y: this.view.y + dys * s });
    }
  }

  up(e) {
    if (!this.pointers.has(e.pointerId)) return;
    this.pointers.delete(e.pointerId);
    if (this.panning && this.pointers.size === 0) {
      this.suppressClick = e.type === 'pointerup';
      setTimeout(() => { this.suppressClick = false; }, 0);
      this.panning = false;
      this.svg.classList.remove('panning');
    }
    if (this.pointers.size < 2) this.pinch = null;
    if (this.pointers.size === 1) { // continue as a pan with the remaining finger
      const [q] = this.pointers.values();
      q.x0 = q.x; q.y0 = q.y;
    }
  }

  zoomBy(f) {
    // Keep the screen centre (the viewBox centre in svg user space) fixed.
    this.set(zoomAt(this.view, this.view.k * f, this.vb.x + this.vb.w / 2, this.vb.y + this.vb.h / 2));
  }

  reset() { this.set({ k: 1, x: 0, y: 0 }); }

  set(v) {
    this.view = clampView(v, this.vb);
    this.apply();
  }

  apply() {
    const { k, x, y } = this.view;
    this.viewport.setAttribute('transform', `translate(${x.toFixed(2)} ${y.toFixed(2)}) scale(${k.toFixed(4)})`);
    this.svg.style.touchAction = k > 1.001 ? 'none' : 'pan-y';
    if (this._raf) return;
    this._raf = requestAnimationFrame(() => {
      this._raf = null;
      if (this.onChange) this.onChange(this.view);
    });
  }
}
