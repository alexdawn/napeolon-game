// Playback controls: slider, step buttons, play/pause with speed, keyboard shortcuts.

export class Timeline {
  /**
   * @param root   element containing the controls (see index.html #timeline)
   * @param opts.onSeek(pos)      called when the user changes position
   * @param opts.turnBoundaries   function(pos, dir) -> pos of previous/next turn start
   * @param opts.describe(pos)    text for the position label
   */
  constructor(root, { onSeek, turnBoundary, describe }) {
    this.root = root;
    this.onSeek = onSeek;
    this.turnBoundary = turnBoundary;
    this.describe = describe;
    this.length = 0;
    this.pos = 0;
    this.playing = false;
    this.speed = 10;
    this.byTurn = false;
    this.stepTurns = false; // turn-steps mode: arrows and play move a whole turn at a time
    this.slider = root.querySelector('[data-role=slider]');
    this.posLabel = root.querySelector('[data-role=pos]');
    this.playBtn = root.querySelector('[data-act=play]');
    this._raf = null;

    root.addEventListener('click', (e) => {
      const b = e.target.closest('button[data-act]');
      if (!b) return;
      this.command(b.dataset.act);
    });
    root.querySelector('[data-act=speed]').addEventListener('change', (e) => { this.speed = Number(e.target.value) || 10; });
    root.querySelector('[data-act=by-turn]').addEventListener('change', (e) => { this.byTurn = e.target.checked; });
    // Coalesce slider input into one seek per frame (cheap even for huge logs thanks to snapshots).
    let pending = null;
    this.slider.addEventListener('input', () => {
      pending = Number(this.slider.value);
      if (this._sliderRaf) return;
      this._sliderRaf = requestAnimationFrame(() => {
        this._sliderRaf = null;
        if (pending !== null) this.seek(pending);
        pending = null;
      });
    });
    document.addEventListener('keydown', (e) => this.onKey(e));
  }

  setLength(n) {
    this.length = n;
    this.slider.max = String(n);
    this.pause();
  }

  /** Update the controls to show `pos` without emitting onSeek. */
  show(pos) {
    this.pos = pos;
    if (Number(this.slider.value) !== pos) this.slider.value = String(pos);
    if (this.posLabel) this.posLabel.textContent = this.describe ? this.describe(pos) : `${pos} / ${this.length}`;
  }

  seek(pos) {
    pos = Math.max(0, Math.min(this.length, Math.round(pos)));
    if (pos === this.pos && this._started) return;
    this._started = true;
    this.onSeek(pos);
  }

  command(act) {
    switch (act) {
      case 'start': this.pause(); this.seek(0); break;
      case 'end': this.pause(); this.seek(this.length); break;
      case 'back': this.pause(); this.seek(this.stepTurns ? this.turnBoundary(this.pos, -1) : this.pos - 1); break;
      case 'fwd': this.pause(); this.seek(this.stepTurns ? this.turnBoundary(this.pos, +1) : this.pos + 1); break;
      case 'prev-turn': this.pause(); this.seek(this.turnBoundary(this.pos, -1)); break;
      case 'next-turn': this.pause(); this.seek(this.turnBoundary(this.pos, +1)); break;
      case 'play': this.playing ? this.pause() : this.play(); break;
      default: break;
    }
  }

  play() {
    if (this.length === 0) return;
    if (this.pos >= this.length) this.seek(0);
    this.playing = true;
    this.playBtn.textContent = '⏸';
    this.playBtn.title = 'Pause (Space)';
    let last = performance.now();
    let acc = 0;
    const tick = (now) => {
      if (!this.playing) return;
      acc += ((now - last) / 1000) * this.speed;
      last = now;
      if (acc >= 1) {
        let target = this.pos;
        const steps = Math.floor(acc);
        acc -= steps;
        for (let i = 0; i < steps; i++) target = this.byTurn || this.stepTurns ? this.turnBoundary(target, +1) : target + 1;
        target = Math.min(target, this.length);
        this.seek(target);
        if (target >= this.length) { this.pause(); return; }
      }
      this._raf = requestAnimationFrame(tick);
    };
    this._raf = requestAnimationFrame(tick);
  }

  pause() {
    this.playing = false;
    if (this._raf) cancelAnimationFrame(this._raf);
    this._raf = null;
    if (this.playBtn) { this.playBtn.textContent = '▶'; this.playBtn.title = 'Play (Space)'; }
  }

  onKey(e) {
    if (this.length === 0) return;
    const tag = (e.target && e.target.tagName) || '';
    if (tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA' || e.target.isContentEditable) return;
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    let handled = true;
    switch (e.key) {
      case 'ArrowLeft': this.command(e.shiftKey ? 'prev-turn' : 'back'); break;
      case 'ArrowRight': this.command(e.shiftKey ? 'next-turn' : 'fwd'); break;
      case 'Home': this.command('start'); break;
      case 'End': this.command('end'); break;
      case ' ': if (tag === 'BUTTON') { handled = false; break; } this.command('play'); break;
      default: handled = false;
    }
    if (handled) e.preventDefault();
  }
}
