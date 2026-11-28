// Play page: wires the server (api.js), the controller (controller.js) and the shared viewer
// modules (map, log, panels) into a playable game with hot-seat support.
//
// Flow: the server sends log lines (redacted) and, when a human is to move, a prompt. New lines
// are appended to the replay and AI moves play back on the board at the chosen speed. When the
// playback reaches the end and a human is prompted, a full-screen cover ("Start <name>'s turn")
// is shown if a new human turn begins; only after it is clicked are that player's cards shown
// and the board interactive.
import { emptyLog, appendLines, Replay, seatCount, makeNamer, nationsOf, describeAction } from '../log.js';
import { MapView } from '../map.js';
import { LineChart } from '../chart.js';
import { ActionLog, PlayerLegend, RegionLegend, resultText } from '../panels.js';
import { seatColor, setSeatColours } from '../colors.js';
import { turnGroups, buildTrail, summarizeTurn } from '../trail.js';
import { loadMapWithShapes, fillChartLegend } from '../common.js';
import { Controller, promptMode, needsCover, turnKey, holdTime } from './controller.js';
import { odds, rollTable } from './odds.js';
import { httpApi } from './api.js';
import { NewGameForm } from './newgame.js';
import { SHIP_ICON, hasSeas } from '../naval.js';
import { AttitudePanel } from '../attitudes.js';

const api = httpApi;
const $ = (id) => document.getElementById(id);

function h(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === 'class') e.className = v;
    else if (k === 'style' && typeof v === 'object') Object.assign(e.style, v);
    else if (k.startsWith('on') && typeof v === 'function') e.addEventListener(k.slice(2), v);
    else e.setAttribute(k, v === true ? '' : v);
  }
  for (const c of children.flat()) if (c !== null && c !== undefined && c !== false) e.append(c instanceof Node ? c : String(c));
  return e;
}
const sw = (seat, cls = 'sw') => h('span', { class: cls, style: { background: seatColor(seat) } });

// ---------------------------------------------------------------- state

const g = {};
function resetGame() {
  clearTimeout(g.timer);
  Object.assign(g, {
    session: null, seats: [], humanSeats: new Set(), logFile: null,
    log: null, replay: null, map: null, namer: null, nSeats: 0, groups: null,
    since: 0, prompt: null, promptId: 0, finished: false, error: null,
    playPos: 0, viewPos: null, timer: null,
    revealedKey: null, revealedSeat: null, covered: false,
    busy: false, lastError: '', chosen: new Set(), endShown: false, marks: [],
    panelValue: null, panelKey: '',
  });
}
resetGame();
g.delay = 700; // ms each AI move stays on screen (0: instant)
const ctl = new Controller();

// ---------------------------------------------------------------- views

const mapView = new MapView($('map'), {
  onTerritoryClick: (t, e) => onMapClick(t, e),
  onSeaClick: (z, e) => onSeaClick(z, e),
  onMarkHover: (m) => actionLog.setLinked(m ? m.idxs : null),
  onMarkClick: (m) => goHistory(m.idxs[m.idxs.length - 1] + 1),
  describeMark: (m) => m.idxs.map((i, k) => `${m.steps[k]}. ${describeAction(g.log.actions[i], g.namer)}`).join('\n'),
});
const chart = new LineChart($('chart'), { onSeek: (te) => goHistory(te._afterIndex) });
const chartLegend = h('div', { class: 'filters' });
$('chart').after(chartLegend);
const actionLog = new ActionLog($('action-log'), $('log-filters'), $('log-count'), {
  onSelect: (idx) => goHistory(idx + 1),
  onHover: (idx) => hoverAction(idx),
});
const playerLegend = new PlayerLegend($('player-legend'));
const regionLegend = new RegionLegend($('region-legend'));
const attitudePanel = new AttitudePanel($('attitude-panel'));
document.querySelectorAll('#metric-toggle button').forEach((b) => b.addEventListener('click', () => {
  document.querySelectorAll('#metric-toggle button').forEach((x) => x.classList.toggle('on', x === b));
  chart.setMetric(b.dataset.metric);
}));

function hoverAction(idx) {
  if (idx === null || !g.log) { mapView.hover(null); return; }
  const keys = new Set(g.marks.filter((m) => m.idxs.includes(idx)).map((m) => m.key));
  if (keys.size) { mapView.hover(keys); return; }
  const [s] = g.groups.range(g.groups.groupOf[idx]);
  mapView.hover(null, buildTrail(g.log.actions, { turnStart: s, from: idx, to: idx + 1, current: idx }));
}

let toastTimer = null;
function toast(msg) {
  const t = $('toast');
  t.textContent = msg;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.hidden = true; }, 4000);
}
function setNotice(msg) { $('notice').hidden = !msg; $('notice').textContent = msg || ''; }

// ---------------------------------------------------------------- names

/** Display name of a seat: the human's name, or the AI label (spec). */
function seatName(seat) {
  const s = g.seats[seat];
  if (s && s.human) return s.name;
  return g.namer ? g.namer.player(seat) : s ? s.name : `Seat ${seat + 1}`;
}
const terr = (t) => (g.namer ? g.namer.terr(t) : `#${t}`);
const sea = (z) => (g.namer ? g.namer.sea(z) : `Sea ${z}`);

// ---------------------------------------------------------------- game start / ingest

const form = new NewGameForm(api, (cfg, resp) => startGame(resp));

function showScreen(which) {
  $('setup-screen').hidden = which !== 'setup';
  $('game').hidden = which !== 'game';
  $('new-game-btn').hidden = which !== 'game';
  $('f-cancel').hidden = !(which === 'setup' && g.session);
  if (which === 'setup') { $('cover').hidden = true; $('end-screen').hidden = true; closePopover(); closeModal(); }
}

async function startGame(resp, { resume = false } = {}) {
  if (g.session && g.session !== resp.session && !g.finished) api.abandon(g.session).catch(() => {});
  resetGame();
  g.session = resp.session;
  g.seats = resp.seats || [];
  g.humanSeats = new Set(g.seats.filter((s) => s.human).map((s) => s.seat));
  g.logFile = resp.log_file;
  g.resume = resume;
  try { history.replaceState(null, '', `#session=${encodeURIComponent(g.session)}`); } catch { /* ignore */ }
  $('replay-link').hidden = !g.logFile;
  if (g.logFile) $('replay-link').href = `index.html?log=${encodeURIComponent('../' + g.logFile)}`;
  setNotice('');
  showScreen('game');
  ctl.setPrompt(null);
  await ingest(resp);
}

let ingestChain = Promise.resolve();
/** Apply a server response: new lines, prompt and status. Serialised. */
function ingest(resp) {
  ingestChain = ingestChain.then(() => doIngest(resp)).catch((e) => { console.error(e); setNotice(`Error: ${e.message}`); });
  return ingestChain;
}

async function doIngest(resp) {
  if (resp.session && resp.session !== g.session) return;
  const lines = resp.lines || [];
  if (lines.length) {
    if (!g.replay) {
      if (!g.log) g.log = emptyLog();
      appendLines(g.log, lines, { onWarn: (m) => console.warn('[play] ' + m) });
      if (g.log.header && g.log.setup) await initBoard();
    } else {
      g.replay.append(lines);
      g.groups = turnGroups(g.log.actions);
    }
  }
  if (Number.isInteger(resp.total)) g.since = resp.total;
  const old = g.prompt;
  g.prompt = resp.prompt || null;
  g.promptId = resp.prompt_id ?? g.promptId;
  g.finished = Boolean(resp.finished);
  g.error = resp.error || null;
  const sameTurn = old && g.prompt && turnKey(old) === turnKey(g.prompt) && old.seat === g.prompt.seat;
  ctl.setPrompt(g.prompt, { keep: sameTurn });
  if (!sameTurn || (old && g.prompt && old.hand.length !== g.prompt.hand.length)) g.chosen = new Set();
  if (g.resume && g.replay) { g.playPos = g.replay.length; g.resume = false; }
  schedule();
}

async function initBoard() {
  const header = g.log.header;
  // Show human seats by their names (the log calls them "<name>#<seat>").
  for (const p of header.players || []) if (p.agent === 'human' && p.config?.name) p.name = p.config.name;
  g.nSeats = seatCount(g.log);
  let loaded;
  try {
    loaded = await loadMapWithShapes(header.map_file);
  } catch (e) {
    setNotice(`Could not load the map ${header.map_file}: ${e.message}`);
    throw e;
  }
  g.map = loaded.map;
  setSeatColours(nationsOf(g.log)?.map((n) => n.colour) ?? null);
  g.namer = makeNamer(g.map, header, g.log.setup);
  g.replay = new Replay(g.log, { interval: 64, onWarn: (m) => console.warn('[play] ' + m) });
  g.groups = turnGroups(g.log.actions);
  mapView.setMap(g.map, g.namer, loaded.shapeInfo);
  playerLegend.setPlayers(header, g.nSeats, g.namer);
  attitudePanel.setPlayers(header, g.nSeats, g.namer, { focus: g.humanSeats.size ? g.humanSeats : null, you: g.humanSeats.size === 1, color: seatColor });
  regionLegend.setMap(g.map);
  // The action list and chart show only what has been played back so far (see syncShown).
  g.shown = [];
  g.shownTurnEnds = -1;
  chart.setData([], g.nSeats, g.namer);
  fillChartLegend(chartLegend, g.nSeats, g.namer);
  actionLog.setData(g.shown, g.namer, g.nSeats, { naval: hasSeas(g.map) });
  const humans = [...g.humanSeats].map(seatName);
  $('game-meta').textContent = [g.map.name || g.map.id, `seed ${header.seed}`,
    humans.length ? `${humans.length} human${humans.length > 1 ? 's' : ''}` : 'AIs only', g.logFile].filter(Boolean).join(' · ');
  document.title = `${humans.join(' vs ') || 'AI game'} — Play`;
}

// ---------------------------------------------------------------- playback

/** All received actions have been played back (and the last AI move has had its time on screen). */
const atLiveEnd = () => Boolean(g.replay) && g.playPos >= g.replay.length && g.timer === null;
const viewing = () => g.viewPos !== null;

/**
 * Advance the playback of new actions. Human actions are shown at once; each AI action is shown
 * and then held for holdTime() before the next, and the human gets the board only after the
 * last AI move has been held.
 */
function schedule() {
  clearTimeout(g.timer);
  g.timer = null;
  if (!g.replay) return;
  const acts = g.log.actions;
  while (g.playPos < acts.length && (g.delay === 0 || g.humanSeats.has(acts[g.playPos].player))) g.playPos++;
  if (g.playPos < acts.length) {
    const line = acts[g.playPos++];
    g.timer = setTimeout(schedule, holdTime(line, g.delay));
    render();
    return;
  }
  present();
}

/** The playback is at the end: show the end screen, the cover, or hand over to the human. */
function present() {
  if (g.finished) {
    render();
    if (!g.endShown) { g.endShown = true; showEnd(); }
    return;
  }
  const p = g.prompt;
  if (p && !viewing() && needsCover({ prompt: p, revealedKey: g.revealedKey, humans: g.humanSeats.size })) {
    showCover(p);
  } else if (p) {
    reveal(p);
    return;
  }
  render();
}

/** Show the full-screen "Start <name>'s turn" cover (cards are not rendered while it is up). */
function showCover(p) {
  g.covered = true;
  closePopover();
  const btn = $('cover-btn');
  btn.textContent = `Start ${seatName(p.seat)}'s turn`;
  btn.style.color = seatColor(p.seat);
  $('cover-note').textContent = g.humanSeats.size > 1
    ? 'Pass the device. Cards stay hidden until this button is clicked.'
    : 'Cards stay hidden until this button is clicked.';
  $('cover').hidden = false;
  btn.focus();
  render();
}

function reveal(p) {
  g.revealedKey = turnKey(p);
  g.revealedSeat = p.seat;
  g.covered = false;
  $('cover').hidden = true;
  render();
}
$('cover-btn').addEventListener('click', () => { if (g.prompt) reveal(g.prompt); });

function skip() { if (g.replay) { clearTimeout(g.timer); g.timer = null; g.playPos = g.replay.length; schedule(); } }
function goHistory(pos) {
  if (!g.replay) return;
  pos = Math.max(0, Math.min(g.replay.length, pos));
  g.viewPos = pos >= g.playPos ? null : pos;
  closePopover();
  render();
  if (!viewing()) present();
}
function goLive() { g.viewPos = null; render(); present(); }

const pb = $('playback');
pb.addEventListener('click', (e) => {
  const b = e.target.closest('[data-act]');
  if (!b) return;
  const pos = viewing() ? g.viewPos : g.playPos;
  switch (b.dataset.act) {
    case 'back': goHistory(pos - 1); break;
    case 'fwd': goHistory(pos + 1); break;
    case 'live': goLive(); break;
    case 'skip': skip(); break;
    default: break;
  }
});
pb.querySelector('[data-act=speed]').addEventListener('change', (e) => {
  g.delay = Number(e.target.value);
  try { localStorage.setItem('play.delay', String(g.delay)); } catch { /* ignore */ }
  if (g.delay === 0) skip();
});
try {
  const s = localStorage.getItem('play.delay');
  if (s !== null && pb.querySelector(`[data-act=speed] option[value="${s}"]`)) { g.delay = Number(s); pb.querySelector('[data-act=speed]').value = s; }
} catch { /* ignore */ }
pb.querySelector('[data-role=slider]').addEventListener('input', (e) => goHistory(Number(e.target.value)));

// ---------------------------------------------------------------- input

/** May the human act right now? */
function inputReady() {
  return Boolean(g.prompt) && !g.finished && !g.busy && !viewing() && atLiveEnd() && !g.covered
    && g.revealedKey === turnKey(g.prompt);
}

function onMapClick(t, e) {
  if (!inputReady()) return;
  const r = ctl.click(t, { shift: Boolean(e && e.shiftKey) });
  if (r.kind === 'action') { submit(r.action); return; }
  if (r.kind === 'ignored') return;
  g.lastError = '';
  render();
  if (r.kind === 'target' && ctl.panel()?.kind === 'attack') openPopover(e);
}

function onSeaClick(z, e) {
  if (!inputReady()) return;
  const r = ctl.clickSea(z);
  if (r.kind === 'action') { submit(r.action); return; }
  if (r.kind === 'ignored') return;
  g.lastError = '';
  render();
}

async function submit(action) {
  if (!action || !inputReady()) return;
  const err = ctl.validate(action);
  if (err) { toast(err); return; }
  const p = g.prompt;
  g.busy = true;
  g.lastError = '';
  render();
  let r;
  try {
    r = await api.action(g.session, action, { seat: p.seat, promptId: g.promptId, since: g.since });
  } catch (e) {
    g.busy = false;
    if (e.status === 404) { setNotice('The server no longer has this game (was it restarted?). Start a new game.'); }
    toast(`Could not send the action: ${e.message}`);
    render();
    return;
  }
  g.busy = false;
  if (!r.accepted) { g.lastError = r.rejected || 'rejected'; toast(`Not allowed: ${g.lastError}`); }
  await ingest(r);
  // The server returns once a human is prompted; if it timed out (slow AIs), keep waiting.
  while (!r.finished && !r.prompt && g.session) {
    try { r = await api.state(g.session, g.since, true); } catch (e) { toast(e.message); break; }
    await ingest(r);
  }
}

document.addEventListener('keydown', (e) => {
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  const tag = e.target?.tagName || '';
  const typing = tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA';
  if ($('game').hidden) return;
  if (!$('cover').hidden) return; // the cover button has focus: Enter/Space click it
  if (e.key === 'Escape') {
    if (!$('popover').hidden) closePopover();
    else if (ctl.cancel()) render();
    e.preventDefault();
    return;
  }
  if (e.key === 'Enter' && tag !== 'BUTTON' && tag !== 'A' && !(typing && tag !== 'INPUT')) {
    if (confirmPanel()) e.preventDefault();
    return;
  }
  if (typing) return;
  const k = e.key.toLowerCase();
  const pn = inputReady() ? ctl.panel() : null;
  if (pn && pn.kind === 'attack' && ['1', '2', '3'].includes(k)) { if (Number(k) <= pn.maxDice) submit(ctl.attackAction(Number(k))); }
  else if (pn && pn.kind === 'attack' && k === 'b') submit(ctl.blitzAction());
  else if (k === 'e' && inputReady() && ctl.endAction()) submit(ctl.endAction());
  else if (k === 's') skip();
  else if (k === 'l') goLive();
  else if (e.key === 'ArrowLeft') goHistory((viewing() ? g.viewPos : g.playPos) - 1);
  else if (e.key === 'ArrowRight') goHistory((viewing() ? g.viewPos : g.playPos) + 1);
  else return;
  e.preventDefault();
});

/** Enter: confirm the open count panel. */
function confirmPanel() {
  if (!inputReady()) return false;
  const pn = ctl.panel();
  if (!pn) return false;
  if (pn.kind === 'move') { submit(ctl.moveShipAction()); return true; }
  if (pn.kind === 'unload') { submit(ctl.unloadAction()); return true; }
  if (pn.kind === 'build') { if (pn.options.length === 1) submit(ctl.buildAction(pn.options[0].kind)); return pn.options.length === 1; }
  if (pn.kind === 'ship') return false;
  const v = currentValue(pn);
  if (pn.kind === 'place') submit(ctl.placeAction(v));
  else if (pn.kind === 'load') submit(ctl.loadAction(v));
  else if (pn.kind === 'fortify') submit(ctl.fortifyAction(v));
  else if (pn.kind === 'occupy') submit(ctl.occupyAction(v));
  else return false;
  return true;
}

// ---------------------------------------------------------------- count controls

function panelKey(pn) { return pn ? `${g.promptId}:${pn.kind}:${pn.territory ?? ''}:${pn.from ?? ''}:${pn.to ?? ''}:${pn.ship ?? ''}:${pn.zone ?? ''}` : ''; }
function currentValue(pn) {
  const key = panelKey(pn);
  if (g.panelKey !== key) { g.panelKey = key; g.panelValue = pn.value; }
  return Math.max(pn.min, Math.min(pn.max, g.panelValue));
}

/** [−] [n] [+] and a slider, kept in sync; the value lives in g.panelValue. */
function countCtl(pn, { slider = true } = {}) {
  const value = currentValue(pn);
  const num = h('input', { type: 'number', min: pn.min, max: pn.max, value, 'aria-label': 'Count' });
  const range = slider && pn.max > pn.min ? h('input', { type: 'range', min: pn.min, max: pn.max, value, 'aria-label': 'Count' }) : null;
  const set = (v) => {
    v = Math.max(pn.min, Math.min(pn.max, Math.round(Number(v)) || pn.min));
    g.panelValue = v;
    num.value = String(v);
    if (range) range.value = String(v);
  };
  num.addEventListener('input', () => { const v = Number(num.value); if (Number.isFinite(v)) { g.panelValue = Math.max(pn.min, Math.min(pn.max, Math.round(v))); if (range) range.value = String(g.panelValue); } });
  num.addEventListener('change', () => set(num.value));
  if (range) range.addEventListener('input', () => set(range.value));
  const step = (d) => h('button', { class: 'icon-btn small', type: 'button', onclick: () => set(g.panelValue + d) }, d < 0 ? '−' : '+');
  const quick = (label, v) => h('button', { class: 'btn small', type: 'button', onclick: () => set(v) }, label);
  return h('span', { class: 'count-ctl' }, step(-1), num, step(+1), range,
    pn.max > pn.min ? [quick(pn.min === 1 ? '1' : `min ${pn.min}`, pn.min), quick(`all ${pn.max}`, pn.max)] : null);
}

// ---------------------------------------------------------------- render

/** Extend the action list and chart up to the playback position (no spoilers of later moves). */
function syncShown() {
  if (g.shown.length < g.playPos) {
    g.shown.push(...g.log.actions.slice(g.shown.length, g.playPos));
    actionLog.refresh();
  }
  const tes = g.log.turnEnds.filter((te) => te._afterIndex <= g.playPos);
  if (tes.length !== g.shownTurnEnds) {
    g.shownTurnEnds = tes.length;
    chart.setData(tes, g.nSeats, g.namer);
  }
}

function render() {
  if (!g.replay) { renderActionBar(); return; }
  syncShown();
  const pos = viewing() ? g.viewPos : g.playPos;
  const state = g.replay.stateAt(pos);
  mapView.renderState(state);
  renderTrail(pos);
  const line = pos > 0 ? g.log.actions[pos - 1] : null;
  const ready = inputReady();
  const current = ready || (atLiveEnd() && !viewing() && g.prompt) ? g.prompt.seat : line ? line.player : g.log.setup?.current;
  playerLegend.update(state, g.nSeats, current);
  regionLegend.update(state, g.namer);
  attitudePanel.update(g.log, pos);
  actionLog.setCurrent(pos - 1);
  chart.setMarker(line ? line.turn : 0);
  renderStatus(line, current);
  renderPlayback(pos);
  mapView.setInteractive(ready ? ctl.highlight() : null);
  mapView.setSeaNotes(ready ? shipNotes(g.prompt) : null);
  renderActionBar();
  renderHand();
  renderModal();
  if (!ready || ctl.panel()?.kind !== 'attack') closePopover();
  else if (!$('popover').hidden) fillPopover();
}

function renderTrail(pos) {
  const idx = pos - 1;
  const sumEl = $('turn-summary');
  sumEl.textContent = '';
  if (idx < 0) { g.marks = []; mapView.drawTrail([]); actionLog.setTrail(null); return; }
  const [s, e] = g.groups.range(g.groups.groupOf[idx]);
  g.marks = buildTrail(g.log.actions, { turnStart: s, from: s, to: idx + 1, current: idx, fade: 'strong' });
  mapView.drawTrail(g.marks);
  actionLog.setTrail({ start: s, end: idx + 1, current: idx, from: s });
  const line = g.log.actions[idx];
  sumEl.append(h('b', {}, line.turn === 0 ? 'Setup' : `Turn ${line.turn} · ${g.namer.player(line.player)}`),
    ` — step ${idx - s + 1}${pos === e ? ` of ${e - s}` : ''}: ${summarizeTurn(g.log.actions, s, idx + 1, g.namer)}`);
}

function renderStatus(line, seat) {
  const s = $('status-line');
  s.textContent = '';
  const add = (label, value, color) => {
    const span = h('span', {}, color !== undefined ? h('span', { style: { display: 'inline-block', width: '10px', height: '10px', borderRadius: '50%', background: color, marginRight: '5px' } }) : null,
      label ? label + ' ' : '', h('strong', {}, value));
    s.appendChild(span);
  };
  const p = !viewing() && atLiveEnd() ? g.prompt : null;
  if (p) {
    add('Turn', String(p.turn || 'setup'));
    add('Round', String(p.round));
    add('', seatName(p.seat), seatColor(p.seat));
    add('phase', p.phase.replace(/_/g, ' '));
  } else if (line) {
    add('Turn', String(line.turn || 'setup'));
    add('Round', String(line.round ?? '?'));
    add('', g.namer.player(line.player), seatColor(line.player));
    add('phase', String(line.phase ?? '?').replace(/_/g, ' '));
  } else if (Number.isInteger(seat)) {
    add('', 'Start', undefined);
  }
  if (viewing()) add('·', 'viewing history');
  const r = resultText(g.log.result, g.namer);
  if (r && atLiveEnd() && !viewing()) add('·', `${r.head} (${r.reason})`);
}

function renderPlayback(pos) {
  const slider = pb.querySelector('[data-role=slider]');
  slider.max = String(g.playPos); // moves not yet played back stay hidden
  slider.value = String(pos);
  const a = pos > 0 ? g.log.actions[pos - 1] : null;
  pb.querySelector('[data-role=pos]').textContent = `${pos} / ${g.playPos}${a ? ` · turn ${a.turn}` : ''}`;
  const live = pb.querySelector('[data-act=live]');
  live.classList.toggle('live-on', !viewing());
  live.textContent = viewing() ? 'Back to live' : 'Live';
  pb.querySelector('[data-act=skip]').disabled = atLiveEnd();
}

function renderActionBar() {
  const bar = $('action-bar');
  bar.textContent = '';
  const btn = (label, onclick, { primary = false, key = '', title = '' } = {}) =>
    h('button', { class: `btn small${primary ? ' primary' : ''}`, type: 'button', onclick, title: title || null }, label, key ? h('span', { class: 'kbd' }, key) : null);
  const who = (seat) => h('span', { class: 'who' }, sw(seat), seatName(seat));
  const msg = (...c) => h('span', { class: 'msg' }, ...c);
  if (!g.replay) { bar.append(msg(g.session ? 'Loading…' : '')); return; }
  if (viewing()) { bar.append(msg('Viewing an earlier position. Input is paused.'), h('span', { class: 'spacer' }), btn('Back to live', goLive, { primary: true, key: 'L' })); return; }
  if (!atLiveEnd()) {
    // Playing back AI moves: what was just done, and the AI's own one-line explanation.
    const line = g.playPos > 0 ? g.log.actions[g.playPos - 1] : null;
    const skipLabel = g.humanSeats.size ? 'Skip to my turn' : 'Skip';
    if (line) {
      const text = describeAction(line, g.namer).replace(/^(Turn \d+|Setup) · /, '');
      bar.append(h('span', { class: 'who' }, sw(line.player)), msg(text));
    } else bar.append(msg('AI players are moving…'));
    bar.append(h('span', { class: 'spacer' }), btn(skipLabel, skip, { key: 'S', title: 'Show the remaining AI moves at once' }));
    const summary = line?.decision?.summary;
    if (summary) bar.append(h('span', { class: 'ai-summary' }, summary));
    return;
  }
  if (g.finished) {
    const r = resultText(g.log.result, g.namer);
    bar.append(msg(h('b', {}, 'Game over'), r ? ` — ${r.head} (${r.reason})` : g.error ? ` — ${g.error}` : ''), h('span', { class: 'spacer' }),
      btn('Result', () => showEnd()), btn('New game', newGame, { primary: true }));
    return;
  }
  const p = g.prompt;
  if (!p) { bar.append(msg('Waiting for the AI players…')); return; }
  if (g.covered || g.revealedKey !== turnKey(p)) { bar.append(who(p.seat), msg('is next.')); return; }
  if (g.busy) { bar.append(who(p.seat), msg('Sending…')); return; }
  bar.append(who(p.seat));
  const mode = promptMode(p);
  const pn = ctl.panel();
  switch (mode) {
    case 'setup':
      bar.append(msg(h('b', {}, `${p.pool}`), ` armies left to place. Click one of your territories to place 1 (shift-click to choose a count).`));
      if (pn) bar.append(msg('Place'), countCtl(pn), msg('on ', h('b', {}, terr(pn.territory))), btn('Place', () => confirmPanel(), { primary: true, key: '⏎' }), btn('Cancel', () => { ctl.cancel(); render(); }));
      break;
    case 'place':
      if (pn && pn.kind === 'build') { renderBuild(bar, pn, btn, msg); break; }
      if (!pn) {
        bar.append(msg('Reinforce: ', h('b', {}, `${p.pool}`), ` armies to place. Click one of your territories (shift-click places 1).`));
        if (p.build) bar.append(msg(`Or click a highlighted sea to build a ship (fleet ${SHIP_ICON.fleet} ${p.build.fleet_cost}, transport ${SHIP_ICON.transport} ${p.build.transport_cost}).`));
      } else bar.append(msg('Place'), countCtl(pn), msg(`of ${p.pool} on `, h('b', {}, terr(pn.territory))), btn('Place', () => confirmPanel(), { primary: true, key: '⏎' }), btn('Cancel', () => { ctl.cancel(); render(); }, { key: 'Esc' }));
      if (p.trade && p.trade.sets.length && !pn) bar.append(msg('· you can trade a card set below.'));
      break;
    case 'trade':
      bar.append(msg(h('b', {}, `You hold ${p.hand.length} cards`), ': trade a set first (below).'));
      break;
    case 'attack': {
      const src = ctl.source(ctl.sel);
      if (ctl.ship !== null && pn) renderShip(bar, pn, btn, msg);
      else if (!p.attack || !p.attack.length) bar.append(msg(ctl.activeShips().length ? 'No land attacks possible. Click a highlighted sea to command your ships.' : 'No attacks possible.'));
      else if (!src) bar.append(msg(`Attack: click one of your territories with 2+ armies, then an enemy neighbour.${ctl.activeShips().length ? ' Ships: click a highlighted sea.' : ''}`));
      else if (!pn) bar.append(msg('Attack from ', h('b', {}, terr(src.from)), ': click a highlighted enemy territory.'));
      else bar.append(msg('Attack ', h('b', {}, terr(pn.to)), ' from ', h('b', {}, terr(pn.from)), '.'), btn('Options…', (e) => openPopover(e)));
      bar.append(h('span', { class: 'spacer' }), btn('End attack', () => submit(ctl.endAction()), { primary: !src && ctl.ship === null, key: 'E', title: 'Move on to fortifying' }));
      break;
    }
    case 'occupy':
      bar.append(msg('Choose how many armies to move in.'));
      break;
    case 'fortify': {
      const src = ctl.source(ctl.sel);
      if (pn) bar.append(msg('Move'), countCtl(pn), msg('from ', h('b', {}, terr(pn.from)), ' to ', h('b', {}, terr(pn.to))), btn('Fortify', () => confirmPanel(), { primary: true, key: '⏎' }), btn('Cancel', () => { ctl.cancel(); render(); }, { key: 'Esc' }));
      else if (src) bar.append(msg('Fortify from ', h('b', {}, terr(src.from)), ': click a highlighted territory to move armies to.'));
      else bar.append(msg(p.fortify && p.fortify.length ? 'Fortify: one move between your connected territories, then the turn ends. Click a source.' : 'Nothing to fortify.'));
      bar.append(h('span', { class: 'spacer' }), btn('End turn', () => submit(ctl.endAction()), { primary: !pn, key: 'E', title: 'End the turn without fortifying' }));
      break;
    }
    default:
      bar.append(msg(p.phase));
  }
  if (g.lastError) bar.append(h('span', { class: 'err' }, `Not allowed: ${g.lastError}`));
}

// ---------------------------------------------------------------- naval

const pct0 = (x) => `${Math.round(x * 100)}%`;
const armies = (n) => `${n} ${n === 1 ? 'army' : 'armies'}`;

/** One ship for the action bar, e.g. "⛵ transport #5 · 1/2 aboard · 2 moves left". */
function shipLabel(sh) {
  const parts = [`${SHIP_ICON[sh.kind]} ${sh.kind} #${sh.ship}`];
  if (sh.kind === 'transport') parts.push(`${sh.cargo}/${sh.capacity} aboard${sh.loaded_this_turn ? ' (loaded this turn)' : ''}`);
  parts.push(`${sh.moves_left} ${sh.moves_left === 1 ? 'move' : 'moves'} left`);
  return parts.join(' · ');
}

/** Under each sea with the seat's ships: cargo and moves left per ship, e.g. "⚓2 ⛵1/2·2". */
function shipNotes(p) {
  const notes = new Map();
  if (!p || !p.ships || !p.ships.length) return notes;
  for (const sh of p.ships) {
    const t = sh.kind === 'fleet' ? `${SHIP_ICON.fleet}${sh.moves_left}` : `${SHIP_ICON.transport}${sh.cargo}/${sh.capacity}·${sh.moves_left}`;
    notes.set(sh.zone, notes.has(sh.zone) ? `${notes.get(sh.zone)} ${t}` : t);
  }
  return notes;
}

function renderBuild(bar, pn, btn, msg) {
  bar.append(msg('Build in ', h('b', {}, sea(pn.zone)), `: (pool ${pn.pool})`));
  for (const o of pn.options) {
    bar.append(btn(`Build ${o.kind} ${SHIP_ICON[o.kind]} (${o.cost})`, () => submit(ctl.buildAction(o.kind)), { primary: true,
      title: o.kind === 'fleet' ? 'Fights: 1 die per fleet, hits on 4+' : 'Carries armies; sunk if left alone with enemy fleets' }));
  }
  if (pn.sinks) bar.append(msg(`A fleet here sinks ${pn.sinks} enemy transport${pn.sinks > 1 ? 's' : ''}.`));
  bar.append(msg('Ships can sail from your next turn.'), btn('Cancel', () => { ctl.cancel(); render(); }, { key: 'Esc' }));
}

function renderShip(bar, pn, btn, msg) {
  const cancel = btn('Cancel', () => { ctl.cancel(); render(); }, { key: 'Esc' });
  switch (pn.kind) {
    case 'ship': {
      const sh = pn.info;
      bar.append(msg(h('b', {}, shipLabel(sh)), ` in ${sea(sh.zone)}.`));
      const what = [];
      if (sh.moves?.length) what.push('a highlighted sea to sail there');
      if (sh.load?.length) what.push('a highlighted coast of yours to load');
      if (sh.unload?.length) what.push(`a highlighted coast to unload${sh.unload.some((u) => u.landing) ? ' or land' : ''}`);
      bar.append(msg(`Click ${what.join(', ')}.`));
      if (sh.kind === 'transport' && sh.loaded_this_turn && !sh.unload?.length) bar.append(msg('Armies loaded this turn can be unloaded from next turn.'));
      for (const o of pn.others) bar.append(btn(`${SHIP_ICON[o.kind]} #${o.ship}${o.kind === 'transport' ? ` ${o.cargo}/${o.capacity}` : ''}`, () => { ctl.selectShip(o.ship); render(); }, { title: `Select ${shipLabel(o)}` }));
      bar.append(cancel);
      break;
    }
    case 'move': {
      const b = pn.battle;
      bar.append(msg(`Sail ${SHIP_ICON.fleet} fleet #${pn.ship} into `, h('b', {}, sea(pn.to)), ': sea battle, ',
        h('b', {}, `${b.attackers}`), ' of your fleets against ', h('b', {}, `${b.defenders}`), '. Win ', h('b', {}, pct0(b.p_win)),
        b.p_draw > 0.005 ? ` · both sunk ${pct0(b.p_draw)}` : '', ` · about ${b.expected_left.toFixed(1)} fleets left.`,
        pn.sinks ? ` Winning sinks ${pn.sinks} transport${pn.sinks > 1 ? 's' : ''} there.` : '', ' The fleet stops there.'));
      bar.append(btn('Sail and attack', () => submit(ctl.moveShipAction()), { primary: true, key: '⏎' }), cancel);
      break;
    }
    case 'load':
      bar.append(msg('Load'), countCtl(pn), msg('from ', h('b', {}, terr(pn.from)), ` onto transport #${pn.ship}`),
        btn('Load', () => confirmPanel(), { primary: true, key: '⏎' }));
      if (pn.unload) bar.append(btn(`Unload ${armies(pn.cargo)} here instead`, () => submit(ctl.unloadAction())));
      bar.append(cancel);
      break;
    case 'unload': {
      const l = pn.landing;
      if (!l) {
        bar.append(msg(`Unload ${armies(pn.cargo)} from transport #${pn.ship} onto `, h('b', {}, terr(pn.to)), '.'),
          btn('Unload', () => submit(ctl.unloadAction()), { primary: true, key: '⏎' }), cancel);
      } else {
        bar.append(msg(`Land ${armies(l.attackers)} on `, h('b', {}, terr(pn.to)), ` (${armies(l.defenders)}): all fight, no retreat. Win `,
          h('b', {}, pct0(l.p_win)), ` · about ${l.expected_left.toFixed(1)} of ${l.attackers} left.`),
        btn('Land', () => submit(ctl.unloadAction()), { primary: true, key: '⏎' }), cancel);
      }
      break;
    }
    default: break;
  }
}

// ---------------------------------------------------------------- cards

const CARD_SYM = { infantry: '♟', cavalry: '♞', artillery: '✸', wild: '★' };

function renderHand() {
  const hand = $('hand'), sets = $('trade-sets');
  hand.textContent = '';
  sets.textContent = '';
  const p = g.prompt;
  const atEnd = g.replay && atLiveEnd() && !viewing() && !g.finished;
  if (!p || !atEnd) {
    $('hand-title').textContent = 'Cards';
    $('hand-note').textContent = '';
    const counts = g.replay ? g.replay.stateAt(viewing() ? g.viewPos : g.playPos).cards : [];
    hand.append(h('span', { class: 'empty-hand' }, g.finished ? 'Game over.' : 'Cards are shown at the start of each human turn.',
      counts.length ? ` Hands: ${counts.map((c, s) => `${seatName(s)} ${c}`).join(' · ')}` : ''));
    return;
  }
  const revealed = !g.covered && g.revealedKey === turnKey(p);
  $('hand-title').textContent = `${seatName(p.seat)}'s cards`;
  if (revealed && p.hand.length && g.humanSeats.size > 1) {
    sets.append(h('button', { class: 'btn small', type: 'button', title: 'Cover the screen again (e.g. before passing the device)',
      onclick: () => showCover(p) }, 'Hide cards'));
  }
  if (!revealed) {
    $('hand-note').textContent = 'hidden until the turn starts';
    if (!p.hand.length) hand.append(h('span', { class: 'empty-hand' }, 'No cards.'));
    for (let i = 0; i < p.hand.length; i++) hand.append(h('div', { class: 'tcard back', 'aria-label': 'Hidden card' }));
    return;
  }
  const others = g.replay.stateAt(g.playPos).cards.map((c, s) => (s !== p.seat ? `${seatName(s)} ${c}` : null)).filter(Boolean);
  $('hand-note').textContent = others.length ? `other hands: ${others.join(' · ')}` : '';
  if (!p.hand.length) hand.append(h('span', { class: 'empty-hand' }, 'No cards yet. You get one at the end of a turn in which you conquered a territory.'));
  const ready = inputReady();
  const canTrade = ready && p.trade && p.trade.sets.length;
  const els = p.hand.map((c, i) => {
    const el = h('div', { class: `tcard${g.chosen.has(i) ? ' chosen' : ''}`, title: c.owned ? 'You own this territory: trading it gives the territory bonus' : '',
      onclick: () => {
        if (!canTrade) return;
        if (g.chosen.has(i)) g.chosen.delete(i); else if (g.chosen.size < 3) g.chosen.add(i);
        renderHand();
      } },
    c.owned ? h('span', { class: 'owned' }, '★') : null,
    h('span', { class: 'kind' }, c.kind),
    h('span', { class: 'sym' }, CARD_SYM[c.kind] || '?'),
    h('span', { class: 'terr-name' }, c.territory === null || c.territory === undefined ? 'wild' : terr(c.territory)));
    hand.append(el);
    return el;
  });
  if (!p.trade) return;
  if (p.trade.forced) sets.append(h('span', { class: 'forced' }, `You must trade (${p.hand.length} cards).`));
  if (!p.trade.sets.length) { if (p.hand.length >= 3) sets.append(h('span', { class: 'muted' }, 'No set to trade.')); return; }
  const chosenSet = ctl.tradeAction([...g.chosen]);
  if (g.chosen.size) {
    sets.append(h('button', { class: 'btn small primary', type: 'button', disabled: !(ready && chosenSet) || null, onclick: () => submit(chosenSet) },
      chosenSet ? 'Trade the selected cards' : `Select 3 cards that form a set (${g.chosen.size}/3)`));
  }
  sets.append(h('span', { class: 'muted' }, 'Sets:'));
  for (const s of p.trade.sets) {
    const label = `${s.cards.map((i) => CARD_SYM[p.hand[i].kind]).join('')} → ${s.armies} armies${s.bonus ? ` (+${s.bonus} on ${terr(s.bonus_territory)})` : ''}`;
    const b = h('button', { class: 'btn small', type: 'button', disabled: !ready || null, onclick: () => submit({ kind: 'trade_cards', cards: s.cards }) }, label);
    b.addEventListener('mouseenter', () => s.cards.forEach((i) => els[i].classList.add('in-set')));
    b.addEventListener('mouseleave', () => s.cards.forEach((i) => els[i].classList.remove('in-set')));
    sets.append(b);
  }
}

// ---------------------------------------------------------------- attack popover

let popAnchor = null;
function openPopover(e) {
  const pn = ctl.panel();
  if (!pn || pn.kind !== 'attack') return;
  popAnchor = e && Number.isFinite(e.clientX) && e.clientX > 0 ? { x: e.clientX, y: e.clientY } : null;
  $('popover').hidden = false;
  fillPopover();
}
function closePopover() { $('popover').hidden = true; }

function pct(x) { return `${Math.round(x * 100)}%`; }

function fillPopover() {
  const pn = ctl.panel();
  const pop = $('popover');
  if (!pn || pn.kind !== 'attack' || !inputReady()) { closePopover(); return; }
  const st = g.replay.stateAt(g.playPos);
  const a = st.armies[pn.from], d = st.armies[pn.to], owner = st.owner[pn.to];
  pop.textContent = '';
  pop.append(h('h4', {}, sw(g.prompt.seat), `${terr(pn.from)} (${a})`, ' → ', sw(owner), `${terr(pn.to)} (${d})`));
  const defDice = Math.min(2, d);
  for (let k = 1; k <= pn.maxDice; k++) {
    const outs = rollTable(k, defDice).slice().sort((x, y) => x.al - y.al);
    const text = outs.map((o) => {
      const what = o.al === 0 ? `they lose ${o.dl}` : o.dl === 0 ? `you lose ${o.al}` : 'each loses 1';
      return [`${what} `, h('b', {}, pct(o.p))];
    });
    pop.append(h('div', { class: 'opt' },
      h('button', { class: 'btn small', type: 'button', onclick: () => submit(ctl.attackAction(k)) }, `Roll ${k} ${k === 1 ? 'die' : 'dice'}`, h('span', { class: 'kbd' }, String(k))),
      h('div', { class: 'odds' }, `${k} v ${defDice}: `, ...text.flatMap((t, i) => (i ? [' · ', ...t] : t)))));
  }
  const p = odds.pWin(a - 1, d);
  const [ea] = odds.expectedSurvivors(a - 1, d);
  pop.append(h('div', { class: 'opt' },
    h('button', { class: 'btn small primary', type: 'button', onclick: () => submit(ctl.blitzAction()) }, 'Blitz', h('span', { class: 'kbd' }, 'B')),
    h('div', { class: 'odds' }, 'win ', h('b', {}, pct(p)), ` · about ${ea.toFixed(1)} of ${a - 1} attackers left`,
      h('div', { class: 'bar' }, h('span', { style: { width: pct(p) } })))));
  pop.append(h('div', { class: 'foot' }, h('button', { class: 'btn small', type: 'button', onclick: () => { ctl.cancel(); closePopover(); render(); } }, 'Cancel', h('span', { class: 'kbd' }, 'Esc'))));
  // Position next to the target territory, kept on screen.
  const anchor = mapView.clientPos(pn.to) || popAnchor || { x: window.innerWidth / 2, y: window.innerHeight / 2, r: 0 };
  const w = pop.offsetWidth, hgt = pop.offsetHeight;
  let x = anchor.x + (anchor.r || 0) + 12, y = anchor.y - hgt / 2;
  if (x + w > window.innerWidth - 8) x = anchor.x - (anchor.r || 0) - 12 - w;
  x = Math.max(8, Math.min(window.innerWidth - w - 8, x));
  y = Math.max(8, Math.min(window.innerHeight - hgt - 8, y));
  pop.style.left = `${x}px`;
  pop.style.top = `${y}px`;
}

// ---------------------------------------------------------------- occupy dialog

function renderModal() {
  const back = $('modal');
  const pn = inputReady() ? ctl.panel() : null;
  if (!pn || pn.kind !== 'occupy') { closeModal(); return; }
  const key = panelKey(pn);
  if (!back.hidden && back.dataset.key === key) return;
  back.dataset.key = key;
  const m = back.querySelector('.modal');
  m.textContent = '';
  m.append(h('h3', {}, `Conquered ${terr(pn.to)}!`),
    h('p', { class: 'muted small' }, `Move armies in from ${terr(pn.from)}: at least ${pn.min} (the dice you attacked with), at most ${pn.max}.`),
    countCtl(pn),
    h('div', { class: 'form-actions' }, h('button', { class: 'btn primary', type: 'button', onclick: () => confirmPanel() }, 'Move', h('span', { class: 'kbd' }, '⏎'))));
  back.hidden = false;
  m.querySelector('input[type=number]')?.focus();
}
function closeModal() { $('modal').hidden = true; $('modal').dataset.key = ''; }

// ---------------------------------------------------------------- end of game

function showEnd() {
  const r = g.log?.result;
  $('end-title').textContent = r ? `🏁 ${resultText(r, g.namer).head}` : g.error ? 'Game stopped' : 'Game over';
  $('end-detail').textContent = r ? resultText(r, g.namer).detail : g.error || '';
  const ol = $('end-placements');
  ol.textContent = '';
  for (const s of r?.placements || []) ol.append(h('li', {}, sw(s), seatName(s), g.humanSeats.has(s) ? h('span', { class: 'muted' }, ' (human)') : null));
  const link = $('end-replay');
  link.hidden = !g.logFile;
  if (g.logFile) link.href = `index.html?log=${encodeURIComponent('../' + g.logFile)}`;
  $('end-log').textContent = g.logFile ? `Log: ${g.logFile}` : '';
  $('end-screen').hidden = false;
}
$('end-close').addEventListener('click', () => { $('end-screen').hidden = true; });
$('end-new').addEventListener('click', () => newGame());

// ---------------------------------------------------------------- new game / init

async function newGame() {
  if (g.session && !g.finished && !confirm('Abandon the current game? (Its log so far stays on disk.)')) return;
  if (g.session && !g.finished) api.abandon(g.session).catch(() => {});
  if (g.session && !g.finished) { resetGame(); }
  $('end-screen').hidden = true;
  try { history.replaceState(null, '', location.pathname); } catch { /* ignore */ }
  showScreen('setup');
}
$('new-game-btn').addEventListener('click', () => newGame());
$('f-cancel').addEventListener('click', () => { if (g.session) showScreen('game'); render(); });

async function init() {
  let options;
  try {
    options = await api.options();
  } catch (e) {
    setNotice(`Can't reach the play server (${e.message}). Start it with: cargo run --release -p play, then open http://localhost:8077/`);
    return;
  }
  form.setOptions(options);
  const sid = (location.hash.match(/session=([^&]+)/) || [])[1];
  if (sid) {
    try {
      const r = await api.state(decodeURIComponent(sid), 0);
      await startGame(r, { resume: true });
      return;
    } catch {
      setNotice('That game is no longer on the server. Start a new one.');
    }
  }
  showScreen('setup');
}

init();

// For automated UI checks (and debugging in the console).
window.__play = { g, ctl, inputReady };
