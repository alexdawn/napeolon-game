// Attitudes (docs/attitudes.md): labels, reasons and a small panel, shared by the play page and
// the replay viewer. Reads the optional `attitudes` block of turn_end lines and the `attitude`
// object in header player configs; logs without them show nothing.

/** Short label for an attitude value (same thresholds as `ai::attitudes::label`). */
export function attitudeLabel(beta) {
  if (beta >= 0.4) return 'friendly';
  if (beta >= 0.15) return 'warm';
  if (beta > -0.1) return 'neutral';
  if (beta > -0.25) return 'wary';
  return 'hostile';
}

/** The seat's attitude role from the header ({role, personality|difficulty}), or null. */
export function seatRole(header, seat) {
  const p = header?.players?.find((x) => x.seat === seat) ?? header?.players?.[seat];
  return p?.config?.attitude ?? null;
}

/** Does this log carry attitudes? */
export function hasAttitudes(log) {
  return Boolean(log?.turnEnds?.some((te) => te.attitudes));
}

/** The last turn_end with attitudes written after at most `pos` actions, or null. */
export function attitudesAt(log, pos) {
  let best = null;
  for (const te of log?.turnEnds || []) {
    if (te._afterIndex > pos) break;
    if (te.attitudes) best = te;
  }
  return best;
}

/** Latest incident per (to, from) pair up to `pos` actions: Map key `${to}:${from}`. */
export function latestIncidents(log, pos) {
  const out = new Map();
  for (const te of log?.turnEnds || []) {
    if (te._afterIndex > pos) break;
    for (const inc of te.attitudes?.incidents || []) out.set(`${inc.to}:${inc.from}`, inc);
  }
  return out;
}

/**
 * What `inc.from` did, as `inc.to` would put it. With `you`, address the actor ("you broke its
 * North bonus"); otherwise use its name.
 */
export function reasonText(inc, name, you = false) {
  if (!inc) return '';
  const who = you ? 'you' : name(inc.from);
  switch (inc.kind) {
    case 'bonus': return `${who} broke its ${inc.region} bonus`;
    case 'took': return `${who} took ${inc.territory}`;
    case 'attacked': return `${who} attacked ${inc.territory || 'it'}`;
    case 'help': return `${who} hit ${(inc.victims || []).map(name).join(' and ') || 'its rivals'}`;
    case 'retook': return `it took ${inc.territory} back from ${you ? 'you' : name(inc.from)}`;
    default: return inc.text || '';
  }
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

/**
 * Panel listing each AI's attitude toward the focus seats (the humans in play, or everyone in a
 * replay): "Wolf: wary — you broke its North bonus". Hidden when the log has no attitudes.
 */
export class AttitudePanel {
  constructor(container) {
    this.el = container;
    this.focus = null;
  }

  /** @param focus seats whose treatment is shown (null: every seat); `you`: address them as "you". */
  setPlayers(header, nSeats, namer, { focus = null, you = false, color = null } = {}) {
    this.header = header;
    this.n = nSeats;
    this.namer = namer;
    this.focus = focus;
    this.you = you;
    this.color = color;
    this.ais = [];
    for (let s = 0; s < nSeats; s++) if (seatRole(header, s)?.role === 'ai') this.ais.push(s);
    this.el.hidden = true;
    this.el.textContent = '';
  }

  update(log, pos) {
    const te = attitudesAt(log, pos);
    if (!te || !this.ais.length) { this.el.hidden = true; return; }
    const beta = te.attitudes.beta;
    const pWin = te.attitudes.p_win || [];
    const inc = latestIncidents(log, pos);
    const name = (s) => this.namer.player(s);
    const targets = [...Array(this.n).keys()].filter((s) => (this.focus ? this.focus.has(s) : true));
    this.el.textContent = '';
    this.el.hidden = false;
    this.el.appendChild(el('div', 'att-title', 'Attitudes'));
    for (const t of targets) {
      if (te.alive && te.alive[t] === false) continue;
      const head = this.focus && this.focus.size === 1 ? null : el('div', 'att-target', `toward ${name(t)}`);
      if (head) this.el.appendChild(head);
      for (const a of this.ais) {
        if (a === t || (te.alive && te.alive[a] === false)) continue;
        const b = beta[a]?.[t] ?? 0;
        const label = attitudeLabel(b);
        const row = el('div', `att-row att-${label}`);
        const sw = el('span', 'sw');
        if (this.color) sw.style.background = this.color(a);
        const role = seatRole(this.header, a);
        const pers = role?.personality?.name;
        const nm = el('span', 'att-name', name(a));
        if (pers && !String(name(a)).includes(pers)) nm.appendChild(el('span', 'att-pers', ` (${pers})`));
        row.append(sw, nm, el('span', 'att-label', label));
        const parts = [];
        const why = inc.get(`${a}:${t}`);
        if (why) parts.push(reasonText(why, name, this.you));
        const fair = 1 / Math.max(1, pWin.filter((x) => x > 0).length);
        if ((pWin[t] ?? 0) > Math.max(0.45, fair + 0.15)) parts.push(this.you ? 'sees you as the leader' : 'sees them as the leader');
        if (parts.length) row.appendChild(el('span', 'att-why', parts.join(' · ')));
        row.title = `${name(a)} (${role?.personality?.name ?? 'ai'}) → ${name(t)}: β = ${b.toFixed(2)}`;
        this.el.appendChild(row);
      }
    }
  }
}
