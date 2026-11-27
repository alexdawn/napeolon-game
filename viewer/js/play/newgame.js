// New-game form: map, seats (human or AI with presets and a free-text spec), seed, rules.
import { seatColor } from '../colors.js';
import { PRESETS, presetSpec, matchPreset, usesTime, DEFAULT_TIME_MS } from './presets.js';
import { PERSONALITIES, personalitySelect, attitudeConfig } from './attitudes-form.js';

const $ = (id) => document.getElementById(id);
const STORE = 'play.form.v1';

function h(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === 'class') e.className = v;
    else if (k.startsWith('on') && typeof v === 'function') e.addEventListener(k.slice(2), v);
    else e.setAttribute(k, v === true ? '' : v);
  }
  for (const c of children.flat()) if (c !== null && c !== undefined && c !== false) e.append(c instanceof Node ? c : String(c));
  return e;
}

const DEFAULT_SEATS = [
  { type: 'human', name: 'Player 1', preset: 'greedy', spec: 'greedy' },
  { type: 'ai', name: 'Player 2', preset: 'greedy', spec: 'greedy' },
  { type: 'ai', name: 'Player 3', preset: 'wolf', spec: 'wolf' },
];

export class NewGameForm {
  /** @param api transport (play/api.js); @param onStart(cfg, response) called once a game has started */
  constructor(api, onStart) {
    this.api = api;
    this.onStart = onStart;
    this.maps = [];
    this.rows = [];
    this.seatData = DEFAULT_SEATS.map((s) => ({ ...s }));
    this.form = $('new-game');
    this.form.addEventListener('submit', (e) => { e.preventDefault(); this.start(); });
    $('f-players').addEventListener('change', () => this.setPlayers(Number($('f-players').value)));
    $('f-map').addEventListener('change', () => this.mapChanged());
    $('f-time').addEventListener('change', () => this.timeChanged());
    $('f-rules').addEventListener('change', () => this.checkRules());
    this.validateTimers = new Map();
  }

  get timeMs() {
    const t = Math.round(Number($('f-time').value));
    return Number.isFinite(t) && t > 0 ? t : DEFAULT_TIME_MS;
  }

  /** Fill the form from the server's options and the last saved settings. */
  setOptions(options) {
    this.maps = options.maps || [];
    this.personalities = options.personalities || PERSONALITIES;
    const sel = $('f-map');
    sel.textContent = '';
    for (const m of this.maps) {
      sel.appendChild(h('option', { value: m.file }, `${m.name}${/territor/i.test(m.name) ? '' : ` (${m.territories} territories)`}${m.naval ? ' (naval: not supported yet)' : ''}`));
    }
    let saved = null;
    try { saved = JSON.parse(localStorage.getItem(STORE) || 'null'); } catch { /* ignore */ }
    if (saved) {
      if (this.maps.some((m) => m.file === saved.map)) sel.value = saved.map;
      if (Array.isArray(saved.seats) && saved.seats.length >= 2) this.seatData = saved.seats;
      for (const [id, v] of Object.entries(saved.fields || {})) if ($(id) && v !== undefined) $(id).value = v;
    } else {
      const def = this.maps.find((m) => m.file === 'maps/gen-1-42.json') || this.maps.find((m) => !m.naval);
      if (def) sel.value = def.file;
    }
    $('f-players').value = String(this.seatData.length);
    this.mapChanged();
    this.setPlayers(this.seatData.length);
  }

  save() {
    const fields = {};
    for (const id of ['f-time', 'f-seed', 'f-cards', 'f-setup', 'f-fortify', 'f-rules', 'f-difficulty']) if ($(id)) fields[id] = $(id).value;
    try { localStorage.setItem(STORE, JSON.stringify({ map: $('f-map').value, seats: this.seatData, fields })); } catch { /* ignore */ }
  }

  selectedMap() { return this.maps.find((m) => m.file === $('f-map').value) || null; }

  mapChanged() {
    const m = this.selectedMap();
    const note = $('f-map-note');
    const naval = Boolean(m && m.naval);
    note.textContent = naval
      ? 'This is a naval map (seas and ships). Human play supports land maps only for now: pick another map.'
      : m ? `${m.regions} regions${m.shapes ? ', drawn with territory shapes' : ''}.` : '';
    note.classList.toggle('field-msg', naval);
    note.classList.toggle('err', naval);
    $('f-start').disabled = naval || !m;
    const max = m ? Math.min(8, m.territories) : 8;
    $('f-players').max = String(max);
    if (this.seatData.length > max) this.setPlayers(max);
  }

  setPlayers(n) {
    const max = Number($('f-players').max) || 8;
    n = Math.max(2, Math.min(max, Math.round(n) || 2));
    $('f-players').value = String(n);
    while (this.seatData.length < n) {
      const i = this.seatData.length;
      this.seatData.push({ type: 'ai', name: `Player ${i + 1}`, preset: 'greedy', spec: 'greedy' });
    }
    this.seatData.length = n;
    this.renderSeats();
  }

  timeChanged() {
    for (const s of this.seatData) {
      if (s.type === 'ai' && s.preset !== 'custom' && usesTime(s.preset)) s.spec = presetSpec(s.preset, this.timeMs);
    }
    this.renderSeats();
  }

  renderSeats() {
    const box = $('f-seats');
    box.textContent = '';
    this.rows = this.seatData.map((s, i) => {
      const msg = h('div', { class: 'field-msg' });
      const typeSel = h('select', { class: 'seat-type', 'aria-label': `Seat ${i + 1} type` },
        h('option', { value: 'human' }, 'Human'), h('option', { value: 'ai' }, 'AI'));
      typeSel.value = s.type;
      const body = h('div', { class: 'seat-body' });
      if (s.type === 'human') {
        const name = h('input', { type: 'text', value: s.name || `Player ${i + 1}`, maxlength: 40, 'aria-label': `Seat ${i + 1} name`, placeholder: 'Name' });
        name.addEventListener('input', () => { s.name = name.value; });
        body.append(name, msg);
      } else {
        const preset = h('select', { 'aria-label': `Seat ${i + 1} AI preset` },
          ...PRESETS.map((p) => h('option', { value: p.id }, p.label)), h('option', { value: 'custom' }, 'Custom spec…'));
        s.preset = matchPreset(s.spec, this.timeMs);
        preset.value = s.preset;
        const spec = h('input', { type: 'text', class: 'spec', value: s.spec || '', spellcheck: 'false',
          'aria-label': `Seat ${i + 1} agent spec`, placeholder: 'kind:key=value,… e.g. greedy:attack_threshold=0.7' });
        preset.addEventListener('change', () => {
          s.preset = preset.value;
          if (s.preset !== 'custom') { s.spec = presetSpec(s.preset, this.timeMs); spec.value = s.spec; this.validateSeat(i); } else spec.focus();
        });
        spec.addEventListener('input', () => {
          s.spec = spec.value;
          s.preset = matchPreset(s.spec, this.timeMs);
          preset.value = s.preset;
          clearTimeout(this.validateTimers.get(i));
          this.validateTimers.set(i, setTimeout(() => this.validateSeat(i), 400));
        });
        body.append(preset, personalitySelect(s, i, this.personalities), spec, msg);
      }
      typeSel.addEventListener('change', () => {
        s.type = typeSel.value;
        if (s.type === 'ai' && !s.spec) s.spec = 'greedy';
        this.renderSeats();
      });
      const row = h('div', { class: 'seat-row' },
        h('span', { class: 'sw', style: `background:${seatColor(i)}` }),
        h('span', { class: 'seat-label' }, `Seat ${i + 1}`),
        typeSel, body);
      box.appendChild(row);
      return { row, msg };
    });
    this.seatData.forEach((s, i) => { if (s.type === 'ai') this.validateSeat(i); });
  }

  async validateSeat(i) {
    const s = this.seatData[i];
    const row = this.rows[i];
    if (!s || !row || s.type !== 'ai') return;
    const spec = s.spec;
    try {
      const r = await this.api.validate(spec);
      if (this.seatData[i] !== s || s.spec !== spec) return; // changed meanwhile
      row.msg.className = `field-msg ${r.ok ? 'ok' : 'err'}`;
      const cfg = r.config && Object.keys(r.config).length ? ` (${Object.keys(r.config).length} settings)` : '';
      row.msg.textContent = r.ok ? `✓ ${r.kind}${cfg}` : r.error;
      row.msg.title = r.ok ? JSON.stringify(r.config) : '';
    } catch (e) {
      row.msg.className = 'field-msg err';
      row.msg.textContent = `can't check: ${e.message}`;
    }
  }

  /** Rules object from the selects plus the JSON box, or throws with a message. */
  rules() {
    const r = { card_bonus: $('f-cards').value, setup: $('f-setup').value, fortify: $('f-fortify').value };
    const raw = $('f-rules').value.trim();
    if (raw) {
      let extra;
      try { extra = JSON.parse(raw); } catch (e) { throw new Error(`advanced rules: invalid JSON (${e.message})`); }
      if (!extra || typeof extra !== 'object' || Array.isArray(extra)) throw new Error('advanced rules: expected a JSON object');
      Object.assign(r, extra);
    }
    return r;
  }

  async checkRules() {
    const msg = $('f-rules-msg');
    try {
      const r = await this.api.validateRules(this.rules());
      msg.className = `field-msg ${r.ok ? 'ok' : 'err'}`;
      msg.textContent = r.ok ? '✓ rules OK' : r.error;
    } catch (e) {
      msg.className = 'field-msg err';
      msg.textContent = e.message;
    }
  }

  showError(text) {
    $('f-error').hidden = !text;
    $('f-error').textContent = text || '';
  }

  config() {
    const seedText = $('f-seed').value.trim();
    if (seedText && !/^\d+$/.test(seedText)) throw new Error('seed must be a whole number (or empty for random)');
    return {
      map: $('f-map').value,
      seats: this.seatData.map((s, i) => (s.type === 'human'
        ? { type: 'human', name: (s.name || '').trim() || `Player ${i + 1}` }
        : { type: 'ai', spec: (s.spec || '').trim() })),
      seed: seedText ? Number(seedText) : null,
      rules: this.rules(),
      ...attitudeConfig(this.seatData),
    };
  }

  async start() {
    this.showError('');
    let cfg;
    try { cfg = this.config(); } catch (e) { this.showError(e.message); return; }
    this.save();
    $('f-start').disabled = true;
    $('f-start').textContent = 'Starting…';
    try {
      const r = await this.api.newGame(cfg);
      if (r.error) {
        const m = /^seat (\d+)$/.exec(r.field || '');
        if (m && this.rows[m[1] - 1]) {
          const row = this.rows[m[1] - 1];
          row.msg.className = 'field-msg err';
          row.msg.textContent = r.error;
        }
        if (r.field === 'rules') { $('f-rules-msg').className = 'field-msg err'; $('f-rules-msg').textContent = r.error; }
        this.showError(r.field ? `${r.field}: ${r.error}` : r.error);
        return;
      }
      this.onStart(cfg, r);
    } catch (e) {
      this.showError(`Could not start the game: ${e.message}`);
    } finally {
      $('f-start').textContent = 'Start game';
      this.mapChanged();
    }
  }
}
