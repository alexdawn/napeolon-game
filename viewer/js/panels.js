// Side panels: action log (virtualised list), decision panel, legends, result banner.
import { describeAction, describeActionObject, actionCategory, totals, vpCounts, politicsText } from './log.js';
import { seatColor, regionColor } from './colors.js';
import { shipCountsBySeat, navalEventText, SHIP_ICON } from './naval.js';

function h(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === 'class') e.className = v;
    else if (k === 'style' && typeof v === 'object') Object.assign(e.style, v);
    else if (k.startsWith('on') && typeof v === 'function') e.addEventListener(k.slice(2), v);
    else e.setAttribute(k, v === true ? '' : v);
  }
  for (const c of children.flat()) {
    if (c === null || c === undefined || c === false) continue;
    e.append(c instanceof Node ? c : String(c));
  }
  return e;
}

// ---------------------------------------------------------------- action log

const CATEGORIES = [
  ['place', 'Place'], ['attack', 'Attack'], ['occupy', 'Occupy'], ['fortify', 'Fortify'], ['cards', 'Cards'], ['naval', 'Naval'], ['other', 'End/other'],
];
const ROW_H = 26;

export class ActionLog {
  constructor(listEl, filtersEl, countEl, { onSelect, onHover }) {
    this.onHover = onHover;
    this.trail = null; // {start, end, current}: rows in this range get step numbers
    this.linked = new Set();
    this.listEl = listEl;
    this.filtersEl = filtersEl;
    this.countEl = countEl;
    this.onSelect = onSelect;
    this.actions = [];
    this.texts = [];
    this.visible = []; // indices into actions
    this.current = -1; // action index
    this.filter = { seat: 'all', cats: new Set(CATEGORIES.map((c) => c[0])), decisionsOnly: false };
    this.spacer = h('div', { class: 'spacer' });
    this.listEl.appendChild(this.spacer);
    this.listEl.addEventListener('scroll', () => this.renderRows());
    new ResizeObserver(() => this.renderRows()).observe(this.listEl);
    let hovered = null;
    this.listEl.addEventListener('mouseover', (e) => {
      const row = e.target.closest('.row-item');
      const idx = row ? Number(row.dataset.idx) : null;
      if (idx !== hovered) { hovered = idx; if (this.onHover) this.onHover(idx); }
    });
    this.listEl.addEventListener('mouseleave', () => { hovered = null; if (this.onHover) this.onHover(null); });
    this.listEl.addEventListener('click', (e) => {
      const row = e.target.closest('.row-item');
      if (row) this.onSelect(Number(row.dataset.idx));
    });
  }

  /** `naval`: show the Naval filter even before any naval action (live play on a naval map). */
  setData(actions, namer, nSeats, { naval = false } = {}) {
    this.naval = naval;
    this.actions = actions;
    this.namer = namer;
    // Text is computed lazily (only for rendered rows) so huge logs load quickly.
    this.texts = new Array(actions.length);
    this.buildFilters(nSeats);
    this.applyFilter();
  }

  text(i) {
    return this.texts[i] ?? (this.texts[i] = describeAction(this.actions[i], this.namer));
  }

  /** The actions array grew (live play): show the new rows and keep the filters. */
  refresh() {
    this.texts.length = this.actions.length;
    this.applyFilter();
  }

  buildFilters(nSeats) {
    const f = this.filtersEl;
    f.textContent = '';
    const sel = h('select', { 'aria-label': 'Filter by player', onchange: (e) => { this.filter.seat = e.target.value; this.applyFilter(); } },
      h('option', { value: 'all' }, 'All players'),
      ...Array.from({ length: nSeats }, (_, s) => h('option', { value: String(s) }, this.namer.player(s))));
    f.appendChild(sel);
    const hasNaval = this.naval || this.actions.some((a) => actionCategory(a) === 'naval');
    for (const [cat, label] of CATEGORIES) {
      if (cat === 'naval' && !hasNaval) continue; // naval games only
      const chip = h('button', { class: 'chip on', 'aria-pressed': 'true', title: `Show/hide ${label.toLowerCase()} actions` }, label);
      chip.addEventListener('click', () => {
        if (this.filter.cats.has(cat)) this.filter.cats.delete(cat); else this.filter.cats.add(cat);
        const on = this.filter.cats.has(cat);
        chip.classList.toggle('on', on);
        chip.setAttribute('aria-pressed', String(on));
        this.applyFilter();
      });
      f.appendChild(chip);
    }
    const dec = h('button', { class: 'chip', 'aria-pressed': 'false', title: 'Only actions with a decision trace' }, 'Has decision');
    dec.addEventListener('click', () => {
      this.filter.decisionsOnly = !this.filter.decisionsOnly;
      dec.classList.toggle('on', this.filter.decisionsOnly);
      dec.setAttribute('aria-pressed', String(this.filter.decisionsOnly));
      this.applyFilter();
    });
    f.appendChild(dec);
  }

  applyFilter() {
    const { seat, cats, decisionsOnly } = this.filter;
    const seatN = seat === 'all' ? null : Number(seat);
    this.visible = [];
    for (let i = 0; i < this.actions.length; i++) {
      const a = this.actions[i];
      if (seatN !== null && a.player !== seatN) continue;
      if (!cats.has(actionCategory(a))) continue;
      if (decisionsOnly && !a.decision) continue;
      this.visible.push(i);
    }
    this.spacer.style.height = `${this.visible.length * ROW_H}px`;
    this.countEl.textContent = this.visible.length === this.actions.length
      ? `${this.actions.length} actions` : `${this.visible.length} of ${this.actions.length} shown`;
    this._rendered = null;
    this.renderRows();
    this.scrollToCurrent();
  }

  /** Index into `visible` of the row to highlight: the current action, or the last visible one before it. */
  currentRow() {
    if (this.current < 0) return -1;
    let lo = 0, hi = this.visible.length - 1, ans = -1;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      if (this.visible[mid] <= this.current) { ans = mid; lo = mid + 1; } else hi = mid - 1;
    }
    return ans;
  }

  /** Rows in [start, end) show their step number within the turn. */
  setTrail(trail) { this.trail = trail; }

  /** Highlight rows for these action indices (hover link from the map); scrolls the first into view. */
  setLinked(idxs) {
    this.linked = new Set(idxs || []);
    this.renderRows(true);
    if (this.linked.size) {
      const first = Math.min(...this.linked);
      const row = this.visible.indexOf(first);
      const el = this.listEl;
      if (row >= 0 && (row * ROW_H < el.scrollTop || row * ROW_H + ROW_H > el.scrollTop + el.clientHeight)) {
        el.scrollTop = Math.max(0, row * ROW_H - el.clientHeight / 3);
      }
    }
  }

  setCurrent(idx) {
    this.current = idx;
    this.renderRows(true);
    this.scrollToCurrent();
  }

  scrollToCurrent() {
    const row = this.currentRow();
    if (row < 0) { if (this.current < 0) this.listEl.scrollTop = 0; return; }
    const top = row * ROW_H;
    const el = this.listEl;
    if (top < el.scrollTop || top + ROW_H > el.scrollTop + el.clientHeight) {
      el.scrollTop = Math.max(0, top - el.clientHeight / 2 + ROW_H / 2);
    }
  }

  renderRows(force) {
    const el = this.listEl;
    const H = el.clientHeight || 300;
    const first = Math.max(0, Math.floor(el.scrollTop / ROW_H) - 10);
    const last = Math.min(this.visible.length, Math.ceil((el.scrollTop + H) / ROW_H) + 10);
    const key = `${first}:${last}:${this.current}`;
    if (!force && this._rendered === key) return;
    this._rendered = key;
    this.spacer.textContent = '';
    if (!this.visible.length) {
      this.spacer.appendChild(h('div', { class: 'log-empty' }, this.actions.length ? 'No actions match the filters.' : 'No actions.'));
      return;
    }
    const cur = this.currentRow();
    const frag = document.createDocumentFragment();
    for (let r = first; r < last; r++) {
      const i = this.visible[r];
      const a = this.actions[i];
      const txt = this.text(i);
      const prev = r > 0 ? this.actions[this.visible[r - 1]] : null;
      const cls = ['row-item'];
      if (r === cur) cls.push('current');
      if (this.linked.has(i)) cls.push('linked');
      const tr = this.trail;
      const inTrail = tr && i >= tr.start && i < tr.end;
      if (prev && prev.turn !== a.turn) cls.push('turn-start');
      frag.appendChild(h('div', { class: cls.join(' '), style: { top: `${r * ROW_H}px` }, 'data-idx': String(i), title: txt },
        h('span', { class: 'seq' }, a.seq ?? i),
        inTrail ? h('span', { class: `step${i > tr.current ? ' future' : ''}`, title: 'Step in this turn' }, i - tr.start + 1) : null,
        h('span', { class: 'sw', style: { background: seatColor(a.player) } }),
        h('span', { class: 'txt' }, txt),
        a.decision ? h('span', { class: 'dec', title: 'Has decision trace' }, '◆') : null));
    }
    this.spacer.appendChild(frag);
  }
}

// ---------------------------------------------------------------- decision panel

function sameAction(a, b) {
  if (!a || !b || a.kind !== b.kind) return false;
  for (const k of ['from', 'to', 'territory', 'count', 'dice']) {
    if (a[k] !== undefined && b[k] !== undefined && a[k] !== b[k]) return false;
  }
  if (Array.isArray(a.cards) && Array.isArray(b.cards) && a.cards.join() !== b.cards.join()) return false;
  return true;
}

export function eventText(e, namer) {
  const { terr, player } = namer;
  switch (e.kind) {
    case 'placed': return `${player(e.player)} placed ${e.count} on ${terr(e.territory)}${e.source ? ` (${e.source})` : ''}`;
    case 'battle': return `Battle ${terr(e.from)} → ${terr(e.to)}: attacker lost ${e.attacker_losses}, defender lost ${e.defender_losses}${e.rolls != null ? ` in ${e.rolls} roll${e.rolls === 1 ? '' : 's'}` : ''}`;
    case 'conquered': return `${player(e.player)} conquered ${terr(e.to)} from ${player(e.previous_owner)}`;
    case 'moved': return `${player(e.player)} moved ${e.count} ${terr(e.from)} → ${terr(e.to)}`;
    case 'army_moved': return `${player(e.player)}'s army ${e.marshal} marched ${e.count} ${terr(e.from)} → ${terr(e.to)}`;
    case 'army_battle': return `Army battle: ${e.attacker != null ? `army ${e.attacker}` : 'garrison'} vs ${e.defender != null ? `army ${e.defender}` : 'garrison'}, ${e.attacker_won ? 'attacker won' : 'defender held'}`;
    case 'marshal_victory': return `${player(e.player)}'s marshal ${e.marshal} won a battle`;
    case 'marshal_level': return `${player(e.player)}'s marshal ${e.marshal} rose to ${e.skill} ${e.level}`;
    case 'marshal_lost': return `${player(e.player)}'s marshal ${e.marshal} was ${e.fate ?? 'lost'} at ${terr(e.territory)}`;
    case 'marshal_placed': return `${player(e.player)}'s marshal ${e.marshal} took the field at ${terr(e.territory)} with ${e.units}`;
    case 'army_size': return `${player(e.player)}'s army ${e.marshal} now has ${e.units}`;
    case 'embarked': return `${player(e.player)}'s army ${e.marshal} embarked ${e.count} from ${terr(e.from)} on ${(e.ships || []).length} transports`;
    case 'army_landed': return `${player(e.player)}'s army ${e.marshal} came ashore on ${terr(e.to)} with ${e.count}`;
    case 'marshal_lost_at_sea': return `${player(e.player)}'s marshal ${e.marshal} was lost at sea`;
    case 'banked': return `${player(e.player)} banked ${e.amount} (treasury ${e.treasury}${e.lost ? `, ${e.lost} over the cap lost` : ''})`;
    case 'army_losses': return `${player(e.player)}'s army ${e.marshal} lost ${e.count} on ${terr(e.territory)} (joined the battle)`;
    case 'pursuit': return `${player(e.player)} lost ${e.count} retreating from ${terr(e.territory)}${e.pursuit ? ` (${e.pursuit} to pursuit)` : ''}`;
    case 'army_joined': return `${player(e.player)}'s army ${e.marshal} joined the battle at ${terr(e.to)} with ${e.count} from ${terr(e.from)}`;
    case 'retreat': return `${player(e.player)} retreated${e.attacker ? ' from the attack on' : ' from'} ${terr(e.territory)}${e.to != null ? ` to ${terr(e.to)}` : ''}`;
    case 'reinforcements_lost': return `${player(e.player)} could not muster ${e.count} reinforcements`;
    case 'attrition': return `${player(e.player)} lost ${e.count} to attrition on ${terr(e.territory)}`;
    case 'cards_traded': return `${player(e.player)} traded ${Array.isArray(e.cards) ? e.cards.map((c) => c.kind + (c.territory != null ? ` (${terr(c.territory)})` : '')).join(', ') : 'cards'} for ${e.armies} armies`;
    case 'card_drawn': return `${player(e.player)} drew a card${e.card ? `: ${e.card.kind}${e.card.territory != null ? ` (${terr(e.card.territory)})` : ''}` : ''}`;
    case 'eliminated': return `${player(e.player)} eliminated by ${player(e.by)}${e.cards_taken != null ? `, ${Array.isArray(e.cards_taken) ? e.cards_taken.length : e.cards_taken} cards taken` : ''}`;
    case 'unrest': return `${player(e.player)}'s unrest rose by ${e.rise} to ${e.level}${[e.leader && 'highest income', e.home && 'home lost', e.invaded && 'invaders ashore', e.passive && 'idle against its rival'].filter(Boolean).map((x) => ` (${x})`).join('')}`;
    case 'appeased': return `${player(e.player)} paid ${e.amount} to calm unrest (now ${e.level})`;
    case 'uprising': return e.taken
      ? `Uprising in ${terr(e.territory)}: ${player(e.rebels)} take it from ${player(e.player)} with ${e.armies} partisans; a garrison of ${e.losses} is lost`
      : `Uprising in ${terr(e.territory)}: ${e.armies} ${player(e.rebels)} partisans kill ${e.losses} of ${player(e.player)}'s garrison`;
    case 'liberated': return `${player(e.rebels)} in ${terr(e.territory)} welcome ${player(e.player)}: ${e.joined} join its army, ${e.disbanded} go home`;
    case 'subsidy': return `${player(e.player)} paid a subsidy of ${e.amount} to ${player(e.to)}`;
    case 'subsidy_received': return `${player(e.player)} received subsidies of ${e.amount}`;
    case 'offer_made': return `${player(e.player)} offered ${player(e.to)} a ${({ peace: 'non-aggression', access: 'military access', trade: 'trade' })[e.deal] ?? e.deal} treaty for ${e.rounds} rounds${e.payment ? ` with ${e.payment} points` : ''}`;
    case 'offer_answered': return `${player(e.player)} ${e.accepted ? 'accepted' : 'rejected'} ${player(e.from)}'s ${e.deal} ${e.counter ? 'counter' : 'offer'}${e.accepted ? ` (until round ${e.until}${e.payment ? `, ${e.payment} points paid` : ''})` : ''}`;
    case 'army_expelled': return Number.isInteger(e.to)
      ? `${player(e.player)}'s army ${e.marshal} (${e.count}) had to leave ${terr(e.from)} for ${terr(e.to)}: access over`
      : `${player(e.player)}'s army ${e.marshal} (${e.count}) in ${terr(e.from)} disbanded: access over`;
    case 'overstay': return `${player(e.player)}'s army ${e.marshal} overstays in ${player(e.host)}'s ${terr(e.territory)}: ${e.host_unrest ? `${player(e.host)}'s ` : ''}unrest +${e.unrest} to ${e.level}${e.beta ? `, ${player(e.host)}'s friendliness −${e.beta}` : ''}`;
    case 'offer_countered': return `${player(e.player)} countered ${player(e.to)}'s offer: a ${({ peace: 'non-aggression', access: 'military access', trade: 'trade' })[e.deal] ?? e.deal} treaty for ${e.rounds} rounds${e.payment ? ` with ${e.payment} points from ${player(e.to)}` : ''}`;
    case 'access_lost': return `${player(e.player)}'s access to ${player(e.host)} ended: army ${e.marshal} in ${terr(e.territory)} must leave or stay regardless`;
    case 'stayed_regardless': return `${player(e.player)}'s army ${e.marshal} stayed in ${player(e.host)}'s ${terr(e.territory)} regardless: ${e.won ? 'took it' : 'destroyed'} (lost ${(e.attacker_losses || []).reduce((x, y) => x + y, 0)}, killed ${(e.defender_losses || []).reduce((x, y) => x + y, 0)})`;
    case 'marshal_rookie': return `${e.name} takes command of ${player(e.player)}'s army ${e.marshal} (a rookie)`;
    case 'treaty_broken': return `${player(e.player)} broke its treaties with ${player(e.with)} (${(e.kinds || []).join(', ')}); unrest +${e.unrest} to ${e.level}`;
    case 'reform_unlocked': return `${player(e.player)} may now reform after defeat (${e.reason === 'capital' ? 'its capital is lost' : 'its army is broken'})`;
    case 'reformed': return `${player(e.player)} ${e.failed ? 'failed to reform' : 'reformed'}${e.reform ? ` (${e.reform})` : ''} for ${e.cost}${e.militia ? `, +${e.militia} militia` : ''}`;
    case 'revolt': return `Revolt in ${terr(e.territory)}: ${player(e.rebels)} take it from ${player(e.player)} with ${e.armies} armies; a garrison of ${e.lost} is lost`;
    case 'turn_started': return `Turn ${e.turn} started for ${player(e.player)} (round ${e.round}, ${e.reinforcements} reinforcements${e.treasury ? `, ${e.treasury} from the treasury` : ''})`;
    case 'game_over': return `Game over: ${e.reason}`;
    default: return navalEventText(e, namer) ?? `${e.kind ?? 'unknown event'} ${JSON.stringify(e)}`;
  }
}

export function formatStat(k, v) {
  if (typeof v === 'number') {
    if (/(_us|_micros)$/.test(k)) return v >= 1000 ? `${(v / 1000).toLocaleString(undefined, { maximumFractionDigits: 1 })} ms` : `${v} µs`;
    if (/_ms$/.test(k)) return v >= 1000 ? `${(v / 1000).toLocaleString(undefined, { maximumFractionDigits: 2 })} s` : `${v} ms`;
    if (Number.isInteger(v)) return v.toLocaleString();
    return v.toLocaleString(undefined, { maximumFractionDigits: Math.abs(v) < 1 ? 3 : 2 });
  }
  if (typeof v === 'boolean' || typeof v === 'string') return String(v);
  return JSON.stringify(v);
}

const PLAN_KEYS = new Set(['label', 'detail', 'children']);

/** Label parts of a plan node, plus any extra scalar fields (player, turn, visits, value...) as muted key=value. */
function planLabel(node) {
  const out = [];
  // Seat from the documented optional `player` field, or from MCTS-style labels like "T12 P0: blitz X from Y".
  const seat = Number.isInteger(node.player) ? node.player : Number((/^T\d+\s+P(\d+)\b/.exec(node.label ?? '') || [])[1]);
  if (Number.isInteger(seat)) out.push(h('span', { class: 'who', style: { background: seatColor(seat) }, title: `seat ${seat}` }));
  out.push(h('span', {}, node.label ?? '(unnamed)'));
  if (node.detail != null) out.push(h('span', { class: 'detail' }, String(node.detail)));
  const extra = Object.entries(node).filter(([k, v]) => !PLAN_KEYS.has(k) && k !== 'player' && (typeof v === 'number' || typeof v === 'string' || typeof v === 'boolean'));
  if (extra.length) out.push(h('span', { class: 'kv' }, extra.map(([k, v]) => `${k}=${formatStat(k, v)}`).join(' · ')));
  return out;
}

/**
 * Render a plan tree. Single-child chains (e.g. an MCTS principal variation spanning several turns)
 * are flattened into a numbered list instead of nesting one level per move.
 */
function planNode(node, depth) {
  if (!node || typeof node !== 'object') return h('div', { class: 'leaf' }, String(node));
  const kids = (n) => (Array.isArray(n.children) ? n.children.filter((c) => c && typeof c === 'object') : []);
  const chain = [];
  let cur = node;
  while (kids(cur).length === 1) { cur = kids(cur)[0]; chain.push(cur); }
  const tail = kids(cur);
  if (!chain.length && !tail.length) return h('div', { class: 'leaf' }, ...planLabel(node));
  const count = chain.length >= 2 ? `(${chain.length} steps)` : `(${chain.length + tail.length})`;
  const d = h('details', { open: depth < 2 }, h('summary', {}, ...planLabel(node), h('span', { class: 'detail' }, count)));
  if (chain.length >= 2) {
    d.appendChild(h('ol', { class: 'pv' }, chain.map((n) => h('li', {}, ...planLabel(n)))));
    for (const k of tail) d.appendChild(planNode(k, depth + 1));
  } else {
    for (const k of kids(node)) d.appendChild(planNode(k, depth + 1));
  }
  return d;
}

export class DecisionPanel {
  constructor(el) { this.el = el; }

  show(line, namer, header) {
    const el = this.el;
    el.textContent = '';
    if (!line) {
      el.appendChild(h('p', { class: 'muted' }, 'Initial position (setup). Step forward to see actions.'));
      return;
    }
    el.appendChild(h('div', { class: 'headline' }, describeAction(line, namer)));
    el.appendChild(h('div', { class: 'muted small' },
      `seq ${line.seq ?? '?'} · turn ${line.turn ?? '?'} · round ${line.round ?? '?'} · phase ${line.phase ?? '?'}`));
    if (line.events.length) {
      el.appendChild(h('h4', {}, 'Events'));
      el.appendChild(h('ul', { class: 'events' }, line.events.map((e) => h('li', {}, eventText(e, namer)))));
    }
    const d = line.decision;
    if (!d || typeof d !== 'object') {
      el.appendChild(h('h4', {}, 'Decision'));
      el.appendChild(h('p', { class: 'muted small' }, 'No decision trace for this action.'));
      return;
    }
    el.appendChild(h('h4', {}, 'Decision', d.agent ? h('span', { class: 'tiny muted' }, String(d.agent)) : null));
    if (d.summary) el.appendChild(h('div', { class: 'summary' }, String(d.summary)));

    if (Array.isArray(d.candidates) && d.candidates.length) {
      el.appendChild(h('h4', {}, 'Candidates', h('span', { class: 'tiny muted' }, `${d.candidates.length}, best first`)));
      const scores = d.candidates.map((c) => Number(c?.score)).filter(Number.isFinite);
      const maxAbs = Math.max(1e-9, ...scores.map(Math.abs));
      const tbody = h('tbody');
      // Spec: candidates[0] is the action taken unless decision.chosen says otherwise.
      let chosenIdx = Number.isInteger(d.chosen) ? d.chosen : 0;
      if (!d.candidates[chosenIdx] || (!Number.isInteger(d.chosen) && !sameAction(d.candidates[0]?.action, line.action))) {
        const m = d.candidates.findIndex((c) => sameAction(c?.action, line.action));
        if (m >= 0) chosenIdx = m;
      }
      d.candidates.forEach((c, i) => {
        if (!c || typeof c !== 'object') return;
        const s = Number(c.score);
        const chosen = i === chosenIdx;
        tbody.appendChild(h('tr', { class: chosen ? 'chosen' : null, title: chosen ? 'Chosen action' : null },
          h('td', { class: 'num muted' }, i + 1),
          h('td', {}, describeActionObject(c.action, namer), chosen ? ' ✓' : ''),
          h('td', { class: 'num' }, Number.isFinite(s)
            ? [h('span', { class: 'bar', style: { width: `${Math.round((Math.abs(s) / maxAbs) * 40)}px` } }), String(Math.round(s * 1000) / 1000)]
            : '—'),
          h('td', { class: 'muted' }, c.note ?? '')));
      });
      el.appendChild(h('table', { class: 'cands' },
        h('thead', {}, h('tr', {}, h('th', { class: 'num' }, '#'), h('th', {}, 'Action'), h('th', { class: 'num' }, 'Score'), h('th', {}, 'Note'))),
        tbody));
    }

    if (d.plan && typeof d.plan === 'object') {
      const tree = h('div', { class: 'plan' }, planNode(d.plan, 0));
      const setAll = (open) => tree.querySelectorAll('details').forEach((x) => { x.open = open; });
      el.appendChild(h('h4', {}, 'Plan',
        h('button', { class: 'tiny-btn', onclick: () => setAll(true) }, 'expand all'),
        h('button', { class: 'tiny-btn', onclick: () => setAll(false) }, 'collapse all')));
      el.appendChild(tree);
    }

    if (d.stats && typeof d.stats === 'object') {
      el.appendChild(h('h4', {}, 'Stats'));
      el.appendChild(h('div', { class: 'stat-tiles' }, Object.entries(d.stats).map(([k, v]) =>
        h('div', { class: 'stat-tile', title: `${k}: ${typeof v === 'object' ? JSON.stringify(v) : v}` },
          h('div', { class: 'k' }, (typeof v === 'number' ? k.replace(/_(us|ms|micros)$/, '') : k).replace(/_/g, ' ')), h('div', { class: 'v' }, formatStat(k, v))))));
    }

    const known = new Set(['agent', 'summary', 'candidates', 'plan', 'stats']);
    const extra = Object.fromEntries(Object.entries(d).filter(([k]) => !known.has(k)));
    if (Object.keys(extra).length) {
      el.appendChild(h('h4', {}, 'Other fields'));
      el.appendChild(h('pre', { class: 'raw' }, JSON.stringify(extra, null, 2)));
    }
  }
}

// ---------------------------------------------------------------- legends

export class PlayerLegend {
  constructor(el) { this.el = el; }

  setPlayers(header, nSeats, namer) {
    this.el.textContent = '';
    this.rows = [];
    for (let s = 0; s < nSeats; s++) {
      const p = header?.players?.find((x) => x.seat === s) ?? header?.players?.[s] ?? {};
      const cfg = p.config && Object.keys(p.config).length ? JSON.stringify(p.config) : '';
      const st = h('span', { class: 'st' });
      const row = h('div', { class: 'pl', title: `${namer.player(s)} — agent ${p.agent ?? '?'} ${cfg}` },
        h('span', { class: 'sw', style: { background: seatColor(s) } }),
        h('span', { class: 'nm' }, namer.player(s)),
        p.agent && !String(namer.player(s)).startsWith(p.agent) ? h('span', { class: 'ag' }, p.agent) : null,
        st);
      this.el.appendChild(row);
      this.rows.push({ row, st });
    }
  }

  /** Victory cities (Map territory id -> city) to count VP per seat, or null. */
  setVictoryCities(cities) { this.cities = cities; }

  /** Domestic unrest (setup line `unrest`): seat -> revolt threshold, or null. */
  setUnrest(unrest) { this.unrest = unrest; }

  update(state, nSeats, currentSeat) {
    const t = totals(state, nSeats); // armies include cargo aboard ships
    const sh = shipCountsBySeat(state, nSeats);
    const vp = this.cities ? vpCounts(state, this.cities, nSeats) : null;
    this.rows.forEach(({ row, st }, s) => {
      const ships = [sh.fleets[s] ? `${SHIP_ICON.fleet}${sh.fleets[s]}` : '', sh.transports[s] ? `${SHIP_ICON.transport}${sh.transports[s]}` : ''].filter(Boolean).join(' ');
      const un = this.unrest?.get(s) != null ? `⚑ unrest ${state.unrest?.[s] ?? 0}/${this.unrest.get(s)} · ` : '';
      const pol = politicsText(state, s);
      st.textContent = `${vp ? `★${vp[s]} VP · ` : ''}${un}${pol ? pol + ' · ' : ''}${t.territories[s]} terr · ${t.armies[s]} armies${state.cards[s] ? ` · ${state.cards[s]} cards` : ''}${state.treasury?.[s] ? ` · 💰${state.treasury[s]}` : ''}${ships ? ` · ${ships}` : ''}`;
      row.classList.toggle('out', state.alive[s] === false);
      row.classList.toggle('active', s === currentSeat);
    });
  }
}

export class RegionLegend {
  constructor(el) { this.el = el; }

  setMap(map) {
    this.map = map;
    this.el.textContent = '';
    this.items = [];
    for (const r of map.regions || []) {
      const own = h('span', { class: 'own', title: 'Controlled by' });
      own.style.display = 'none';
      const item = h('span', { class: 'rg' },
        h('span', { class: 'sw', style: { background: regionColor(r.id) } }),
        `${r.name ?? 'Region ' + r.id}${r.bonus != null ? ` +${r.bonus}` : ''}`, own);
      this.el.appendChild(item);
      this.items.push({ r, own, members: (map.territories || []).filter((t) => t.region === r.id).map((t) => t.id) });
    }
  }

  /** Mark regions wholly held by one seat with a dot in that seat's colour. */
  update(state, namer) {
    for (const { members, own } of this.items || []) {
      const o = members.length ? state.owner[members[0]] : -1;
      const held = o >= 0 && members.every((t) => state.owner[t] === o);
      own.style.display = held ? '' : 'none';
      if (held) { own.style.background = seatColor(o); own.title = `Held by ${namer.player(o)}`; }
    }
  }
}

// ---------------------------------------------------------------- result

export function resultText(result, namer) {
  if (!result) return null;
  const reason = result.reason === 'conquest' ? 'Conquest' : result.reason === 'turn_limit' ? 'Turn limit'
    : result.reason === 'victory' ? 'Victory cities' : String(result.reason ?? 'Game over');
  const head = result.winner != null ? `${namer.player(result.winner)} wins` : 'No winner';
  return { head, reason, detail: `${reason} after ${result.turns ?? '?'} turns, ${result.rounds ?? '?'} rounds` };
}

export class ResultBanner {
  constructor(el) {
    this.el = el;
    this.dismissed = false;
  }

  set(result, namer) {
    this.result = result;
    this.namer = namer;
    this.dismissed = false;
    this.el.hidden = true;
  }

  show(visible) {
    const r = this.result;
    if (!r || !visible || this.dismissed) { this.el.hidden = true; return; }
    if (this.el.hidden) {
      const t = resultText(r, this.namer);
      this.el.textContent = '';
      this.el.append(
        h('button', { class: 'close', title: 'Dismiss', onclick: () => { this.dismissed = true; this.el.hidden = true; } }, '×'),
        h('h3', {}, `🏁 ${t.head}`),
        h('div', { class: 'muted small' }, t.detail),
        Array.isArray(r.placements) ? h('ol', {}, r.placements.map((s) =>
          h('li', {}, h('span', { class: 'sw', style: { display: 'inline-block', width: '9px', height: '9px', borderRadius: '50%', background: seatColor(s), marginRight: '6px' } }), this.namer.player(s)))) : null);
      this.el.hidden = false;
    }
  }
}
