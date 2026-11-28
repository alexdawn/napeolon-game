// Entry point: loading (URL params, file pickers, drag-and-drop) and wiring the views together.
import { parseLog, Replay, seatCount, makeNamer, nationsOf, indexMap, describeAction, victoryCities, unrestThresholds } from './log.js';
import { MapView, fallbackMap } from './map.js';
import { LineChart } from './chart.js';
import { Timeline } from './timeline.js';
import { ActionLog, DecisionPanel, PlayerLegend, RegionLegend, ResultBanner, resultText } from './panels.js';
import { seatColor, setSeatColours } from './colors.js';
import { AttitudePanel } from './attitudes.js';
import { turnGroups, buildTrail, summarizeTurn } from './trail.js';
import { analyzeShapes, isShapesFile, shapesPathFor } from './shapes.js';
import { REPO_ROOT, fetchText, fetchLogText, fileText, fillChartLegend } from './common.js';
import { isLogName } from './gzip.js';
const $ = (id) => document.getElementById(id);

const ui = {
  app: $('app'), empty: $('empty'), notice: $('notice'), meta: $('game-meta'),
  warnBtn: $('warnings-btn'), warnPanel: $('warnings-panel'), status: $('status-line'),
};

const app = {
  log: null, map: null, replay: null, namer: null, nSeats: 0, pos: 0,
  warnings: [], logName: '', mapName: '',
  turnStarts: [], // positions where a new turn begins (pos = index of first action of the turn)
  groups: null, // turnGroups(actions)
  trailMode: 'sofar', // action | sofar | turn | steps
  marks: [],
};

// ---------------------------------------------------------------- views

const mapView = new MapView($('map'), {
  onTerritoryClick: () => {},
  onMarkHover: (m) => actionLog.setLinked(m ? m.idxs : null),
  onMarkClick: (m) => { timeline.pause(); timeline.seek(m.idxs[m.idxs.length - 1] + 1); },
  describeMark: (m) => m.idxs.map((i, k) => `${m.steps[k]}. ${describeAction(app.log.actions[i], app.namer)}`).join('\n'),
});
const chart = new LineChart($('chart'), {
  onSeek: (te) => timeline.seek(te._afterIndex),
});
const chartLegend = document.createElement('div');
chartLegend.className = 'filters';
$('chart').after(chartLegend);
const actionLog = new ActionLog($('action-log'), $('log-filters'), $('log-count'), {
  onSelect: (idx) => { timeline.pause(); timeline.seek(idx + 1); },
  onHover: (idx) => hoverAction(idx),
});

/** Log row hover -> emphasise the matching trail mark, or preview the action if it is not drawn. */
function hoverAction(idx) {
  if (idx === null || !app.log) { mapView.hover(null); return; }
  const keys = new Set(app.marks.filter((m) => m.idxs.includes(idx)).map((m) => m.key));
  if (keys.size) { mapView.hover(keys); return; }
  const [s] = app.groups.range(app.groups.groupOf[idx]);
  mapView.hover(null, buildTrail(app.log.actions, { turnStart: s, from: idx, to: idx + 1, current: idx }));
}

// ---------------------------------------------------------------- trail mode

const TRAIL_MODES = ['action', 'sofar', 'turn', 'steps'];
function setTrailMode(mode, { rerender = true } = {}) {
  if (!TRAIL_MODES.includes(mode)) return;
  app.trailMode = mode;
  try { localStorage.setItem('viewer.trail', mode); } catch { /* storage unavailable */ }
  document.querySelectorAll('#trail-toggle button').forEach((b) => {
    b.classList.toggle('on', b.dataset.trail === mode);
    b.setAttribute('aria-checked', String(b.dataset.trail === mode));
  });
  timeline.stepTurns = mode === 'steps';
  if (!rerender || !app.replay) return;
  // Turn steps shows finished turns: snap to the end of the current turn.
  if (mode === 'steps' && !isTurnBoundary(app.pos)) timeline.seek(turnBoundary(app.pos, +1));
  else render(app.pos);
}
function isTurnBoundary(pos) { return pos === 0 || pos === app.replay.length || app.turnStarts.includes(pos); }
document.querySelectorAll('#trail-toggle button').forEach((b) => b.addEventListener('click', () => setTrailMode(b.dataset.trail)));
document.addEventListener('keydown', (e) => {
  const tag = e.target?.tagName || '';
  if (tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA' || e.ctrlKey || e.metaKey || e.altKey) return;
  const k = Number(e.key);
  if (k >= 1 && k <= 4) { setTrailMode(TRAIL_MODES[k - 1]); e.preventDefault(); }
});

const decisionPanel = new DecisionPanel($('decision'));
const playerLegend = new PlayerLegend($('player-legend'));
const attitudePanel = new AttitudePanel($('attitude-panel'));
const regionLegend = new RegionLegend($('region-legend'));
const resultBanner = new ResultBanner($('result-banner'));

const timeline = new Timeline($('timeline'), {
  onSeek: (pos) => render(pos),
  turnBoundary: (pos, dir) => turnBoundary(pos, dir),
  describe: (pos) => {
    const n = app.replay ? app.replay.length : 0;
    const a = pos > 0 ? app.log.actions[pos - 1] : null;
    return `${pos} / ${n}${a ? ` · turn ${a.turn}` : ' · setup'}`;
  },
});

document.querySelectorAll('#metric-toggle button').forEach((b) => {
  b.addEventListener('click', () => {
    document.querySelectorAll('#metric-toggle button').forEach((x) => { x.classList.toggle('on', x === b); x.setAttribute('aria-checked', String(x === b)); });
    chart.setMetric(b.dataset.metric);
  });
});

function turnBoundary(pos, dir) {
  // Position just before the first action of a turn, i.e. "state at start of that turn".
  const ts = app.turnStarts;
  if (dir > 0) {
    for (const p of ts) if (p > pos) return p;
    return app.replay.length;
  }
  for (let i = ts.length - 1; i >= 0; i--) if (ts[i] < pos) return ts[i];
  return 0;
}

// ---------------------------------------------------------------- render

let hashTimer = null;
function render(pos) {
  if (!app.replay) return;
  app.pos = pos;
  const state = app.replay.stateAt(pos);
  const line = pos > 0 ? app.log.actions[pos - 1] : null;
  mapView.renderState(state);
  renderTrail(pos);
  timeline.show(pos);
  actionLog.setCurrent(pos - 1);
  decisionPanel.show(line, app.namer, app.log.header);
  const seat = line ? line.player : app.log.setup?.current;
  playerLegend.update(state, app.nSeats, seat);
  regionLegend.update(state, app.namer);
  attitudePanel.update(app.log, pos);
  chart.setMarker(line ? line.turn : 0);
  resultBanner.show(pos === app.replay.length && app.log.result);
  renderStatus(line, seat);
  clearTimeout(hashTimer);
  hashTimer = setTimeout(() => {
    const url = new URL(location.href);
    url.hash = `pos=${pos}&trail=${app.trailMode}`;
    history.replaceState(null, '', url);
  }, 250);
}

function renderTrail(pos) {
  const idx = pos - 1;
  const sumEl = $('turn-summary');
  if (idx < 0) {
    app.marks = [];
    mapView.drawTrail([]);
    actionLog.setTrail(null);
    sumEl.textContent = '';
    return;
  }
  const [s, e] = app.groups.range(app.groups.groupOf[idx]);
  const mode = app.trailMode;
  const from = mode === 'action' ? idx : s;
  const to = mode === 'action' || mode === 'sofar' ? idx + 1 : e;
  app.marks = buildTrail(app.log.actions, { turnStart: s, from, to, current: idx, fade: mode === 'steps' ? 'soft' : 'strong' });
  mapView.drawTrail(app.marks);
  actionLog.setTrail({ start: s, end: to, current: idx, from });
  const line = app.log.actions[idx];
  sumEl.textContent = '';
  const b = document.createElement('b');
  b.textContent = line.turn === 0 ? 'Setup' : `Turn ${line.turn} · ${app.namer.player(line.player)}`;
  sumEl.append(b, ` — step ${idx - s + 1} of ${e - s}${pos === e ? ' (turn complete)' : ''}: ${summarizeTurn(app.log.actions, s, e, app.namer)}`);
}

function renderStatus(line, seat) {
  const s = ui.status;
  s.textContent = '';
  const add = (label, value, color) => {
    const span = document.createElement('span');
    if (color) {
      const sw = document.createElement('span');
      Object.assign(sw.style, { display: 'inline-block', width: '10px', height: '10px', borderRadius: '50%', background: color, marginRight: '5px' });
      span.appendChild(sw);
    }
    if (label) span.append(label + ' ');
    const b = document.createElement('strong');
    b.textContent = value;
    span.appendChild(b);
    s.appendChild(span);
  };
  if (!line) {
    add('', 'Setup');
    if (Number.isInteger(seat)) add('first to act:', app.namer.player(seat), seatColor(seat));
  } else {
    add('Turn', String(line.turn ?? '?'));
    add('Round', String(line.round ?? '?'));
    add('', app.namer.player(line.player), seatColor(line.player));
    add('phase', String(line.phase ?? '?'));
  }
  const r = resultText(app.log.result, app.namer);
  if (r && app.pos === app.replay.length) add('·', `${r.head} (${r.reason})`);
}

// ---------------------------------------------------------------- loading

function setNotice(msg) {
  ui.notice.hidden = !msg;
  ui.notice.textContent = msg || '';
}

function setWarnings(list) {
  app.warnings = list;
  ui.warnBtn.hidden = list.length === 0;
  ui.warnBtn.textContent = `⚠ ${list.length} warning${list.length === 1 ? '' : 's'}`;
  ui.warnPanel.textContent = '';
  const ul = document.createElement('ul');
  for (const w of list) { const li = document.createElement('li'); li.textContent = w; ul.appendChild(li); }
  ui.warnPanel.appendChild(ul);
}
ui.warnBtn.addEventListener('click', () => { ui.warnPanel.hidden = !ui.warnPanel.hidden; });

function loadMapObject(obj, name, url = null) {
  if (!obj || !Array.isArray(obj.territories)) throw new Error(`${name} does not look like a map file (no territories array)`);
  if (isShapesFile(obj)) throw new Error(`${name} is a shapes file, not a map`);
  if (app.shapes && app.shapes.id && obj.id && app.shapes.id !== obj.id) app.shapes = null; // shapes belong to another map
  app.map = indexMap(obj);
  app.mapName = name;
  app.mapUrl = url;
}

function loadShapesObject(obj, name) {
  if (!isShapesFile(obj)) throw new Error(`${name} does not look like a shapes file (territories[].paths)`);
  app.shapes = obj;
  app.shapesName = name;
}

/**
 * Look for a shapes file for the current map: the explicit `shapes=` param, else
 * <map path>.shapes.json next to the map, else maps/<id>.shapes.json. Missing files are fine.
 */
async function tryShapes(explicitUrl) {
  if (!app.map) return;
  const candidates = [];
  if (explicitUrl) candidates.push(explicitUrl);
  else {
    if (app.shapes && (!app.shapes.id || app.shapes.id === app.map.id)) return; // already have matching shapes
    if (app.mapUrl) { const p = shapesPathFor(app.mapUrl.href); if (p) candidates.push(new URL(p)); }
    if (app.map.id) candidates.push(new URL(`maps/${app.map.id}.shapes.json`, REPO_ROOT));
  }
  const seen = new Set();
  for (const url of candidates) {
    if (seen.has(url.href)) continue;
    seen.add(url.href);
    try {
      const res = await fetch(url);
      if (!res.ok) continue;
      loadShapesObject(await res.json(), url.pathname.split('/').pop());
      return;
    } catch (e) {
      if (explicitUrl) throw e;
    }
  }
  if (explicitUrl) throw new Error(`could not load shapes ${explicitUrl}`);
}

function loadLogText(text, name) {
  const t0 = performance.now();
  const warnings = [];
  const log = parseLog(text, { onWarn: (m) => { warnings.push(m); console.warn('[log] ' + m); } });
  if (!log.setup && !log.actions.length) throw new Error(`${name}: no setup or action lines found — is this a game log?`);
  app.log = log;
  app.logName = name;
  app.parseWarnings = warnings;
  console.info(`[viewer] parsed ${name}: ${log.lineCount} lines, ${log.actions.length} actions in ${(performance.now() - t0).toFixed(0)} ms`);
}

async function tryHeaderMap() {
  const mf = app.log?.header?.map_file;
  if (!mf) return false;
  try {
    const url = new URL(mf, REPO_ROOT);
    loadMapObject(JSON.parse(await fetchText(url)), mf, url);
    return true;
  } catch (e) {
    console.warn('[viewer] could not load header map_file', mf, e);
    return false;
  }
}

/** (Re)build all views once a log (and ideally a map) is present. */
function start(initialPos) {
  const log = app.log;
  if (!log) return;
  const extra = [];
  const nTerr = log.setup?.owner?.length ?? 0;
  let map = app.map;
  if (!map) {
    map = indexMap(fallbackMap(nTerr));
    setNotice('No map loaded — showing territories on a circle. Use "Open map…" or drop the map file to see the real layout.');
  } else {
    setNotice('');
    if (log.header?.map_id && map.id && log.header.map_id !== map.id) extra.push(`map id "${map.id}" differs from log header map_id "${log.header.map_id}"`);
    if (nTerr && map.territories.length !== nTerr) extra.push(`map has ${map.territories.length} territories but setup has ${nTerr}`);
  }

  const t0 = performance.now();
  const replayWarnings = [];
  app.replay = new Replay(log, { interval: 64, onWarn: (m) => { replayWarnings.push(m); console.warn('[log] ' + m); } });
  console.info(`[viewer] replay built: ${app.replay.snapshots.length} snapshots in ${(performance.now() - t0).toFixed(0)} ms`);
  app.nSeats = seatCount(log);
  // Scenario logs name their nations and colour them (old logs: seat slots).
  setSeatColours(nationsOf(log)?.map((n) => n.colour) ?? null);
  app.namer = makeNamer(map, log.header, log.setup);
  app.groups = turnGroups(log.actions);
  app.turnStarts = app.groups.starts;
  let shapeInfo = null;
  if (app.shapes && app.map) {
    const t1 = performance.now();
    shapeInfo = analyzeShapes(map, app.shapes);
    console.info(`[viewer] shapes ${app.shapesName}: ${shapeInfo.paths.size} territories, ${shapeInfo.seaLanes.length} sea lanes, in ${(performance.now() - t1).toFixed(0)} ms`);
    extra.push(...shapeInfo.warnings.map((w) => `shapes: ${w}`));
  }
  setWarnings([...(app.parseWarnings || []), ...replayWarnings, ...extra]);

  const h = log.header || {};
  const parts = [map.name || map.id, h.ruleset, h.seed != null ? `seed ${h.seed}` : null, app.logName].filter(Boolean);
  ui.meta.textContent = parts.join(' · ');
  document.title = `${app.logName || 'Game'} — Replay Viewer`;

  ui.empty.hidden = true;
  ui.app.hidden = false;
  mapView.setMap(map, app.namer, shapeInfo);
  mapView.header = log.header; // marshal ruleset: rules for army trains in tooltips
  const cities = victoryCities(log); // scenario logs: victory cities (star, label, VP count)
  mapView.setVictoryCities(cities);
  playerLegend.setPlayers(h, app.nSeats, app.namer);
  playerLegend.setVictoryCities(cities);
  playerLegend.setUnrest(unrestThresholds(log));
  attitudePanel.setPlayers(h, app.nSeats, app.namer, { color: seatColor });
  regionLegend.setMap(map);
  chart.setData(log.turnEnds, app.nSeats, app.namer);
  fillChartLegend(chartLegend, app.nSeats, app.namer);
  actionLog.setData(log.actions, app.namer, app.nSeats);
  resultBanner.set(log.result, app.namer);
  timeline.setLength(log.actions.length);
  const pos = Number.isFinite(initialPos) ? Math.max(0, Math.min(log.actions.length, initialPos)) : 0;
  timeline._started = false;
  timeline.seek(pos);
}

async function loadFiles(files) {
  let logFile = null, mapFile = null, shapesFile = null;
  for (const f of files) {
    if (isLogName(f.name)) { logFile = f; continue; }
    if (/\.json$/i.test(f.name)) {
      // A .json could be a map or a single-line log; peek.
      const text = await f.text();
      try {
        const obj = JSON.parse(text);
        if (isShapesFile(obj)) { shapesFile = { f, obj }; continue; }
        if (Array.isArray(obj.territories)) { mapFile = { f, obj }; continue; }
      } catch { /* probably JSONL */ }
      logFile = f;
      continue;
    }
    logFile = logFile || f;
  }
  try {
    if (mapFile) loadMapObject(mapFile.obj, mapFile.f.name);
    if (shapesFile) loadShapesObject(shapesFile.obj, shapesFile.f.name);
    if (logFile) {
      loadLogText(await fileText(logFile), logFile.name);
      if (!mapFile && (!app.map || (app.log.header?.map_id && app.map.id !== app.log.header.map_id))) {
        app.map = null;
        await tryHeaderMap();
      }
    }
    if (!shapesFile) await tryShapes();
    if (app.log) start(logFile ? 0 : app.pos);
    else if (mapFile || shapesFile) setNotice(`Loaded ${[mapFile?.f.name, shapesFile?.f.name].filter(Boolean).join(' and ')}. Now load a game log.`);
  } catch (e) {
    console.error(e);
    setNotice(`Could not load: ${e.message}`);
  }
}

$('log-input').addEventListener('change', (e) => { if (e.target.files.length) loadFiles([...e.target.files]); e.target.value = ''; });
$('map-input').addEventListener('change', (e) => { if (e.target.files.length) loadFiles([...e.target.files]); e.target.value = ''; });

// Drag and drop anywhere on the page.
const overlay = $('drop-overlay');
let dragDepth = 0;
window.addEventListener('dragenter', (e) => { if (e.dataTransfer?.types?.includes('Files')) { dragDepth++; overlay.hidden = false; e.preventDefault(); } });
window.addEventListener('dragover', (e) => { if (e.dataTransfer?.types?.includes('Files')) e.preventDefault(); });
window.addEventListener('dragleave', () => { dragDepth = Math.max(0, dragDepth - 1); if (!dragDepth) overlay.hidden = true; });
window.addEventListener('drop', (e) => {
  e.preventDefault();
  dragDepth = 0;
  overlay.hidden = true;
  if (e.dataTransfer?.files?.length) loadFiles([...e.dataTransfer.files]);
});

/** List .jsonl and .jsonl.gz files under ../runs/ (python http.server directory listings), one level of subfolders deep. */
async function listRuns() {
  const out = [];
  const base = new URL('runs/', REPO_ROOT);
  const links = async (url) => {
    try {
      const html = await fetchText(url);
      return [...html.matchAll(/href="([^"]+)"/g)].map((m) => decodeURIComponent(m[1])).filter((x) => !x.startsWith('?') && !x.startsWith('/') && !x.startsWith('..'));
    } catch { return []; }
  };
  for (const l of await links(base)) {
    const isLog = (x) => /\.jsonl(\.gz)?$/.test(x);
    if (isLog(l)) out.push(`runs/${l}`);
    else if (l.endsWith('/')) for (const l2 of (await links(new URL(l, base))).slice(0, 200)) if (isLog(l2)) out.push(`runs/${l}${l2}`);
    if (out.length > 200) break;
  }
  return out;
}

async function showEmpty() {
  ui.app.hidden = true;
  ui.empty.hidden = false;
  const runs = await listRuns();
  const el = $('runs-list');
  el.textContent = '';
  if (!runs.length) return;
  const h = document.createElement('p');
  h.textContent = 'Logs found under runs/:';
  const ul = document.createElement('ul');
  for (const r of runs) {
    const li = document.createElement('li');
    const a = document.createElement('a');
    a.href = `?log=${encodeURIComponent('../' + r)}`;
    a.textContent = r;
    li.appendChild(a);
    ul.appendChild(li);
  }
  el.append(h, ul);
}

async function init() {
  const params = new URLSearchParams(location.search);
  const logParam = params.get('log');
  const mapParam = params.get('map');
  const shapesParam = params.get('shapes');
  const hashPos = Number((location.hash.match(/pos=(\d+)/) || [])[1]);
  try { const saved = localStorage.getItem('viewer.trail'); if (TRAIL_MODES.includes(saved)) setTrailMode(saved, { rerender: false }); } catch { /* ignore */ }
  const hashTrail = (location.hash.match(/trail=(\w+)/) || [])[1];
  if (hashTrail) setTrailMode(hashTrail, { rerender: false });
  if (!logParam) { await showEmpty(); return; }
  try {
    // Params resolve relative to the page (viewer/), so "../runs/x.jsonl" and "samples/x.jsonl" both work.
    const logUrl = new URL(logParam, location.href);
    let mapError = null;
    const [logText, mapText] = await Promise.all([
      fetchLogText(logUrl),
      mapParam ? fetchText(new URL(mapParam, location.href)).catch((e) => { mapError = e; return null; }) : Promise.resolve(null),
    ]);
    loadLogText(logText, logParam.split('/').pop());
    if (mapText) {
      try { loadMapObject(JSON.parse(mapText), mapParam, new URL(mapParam, location.href)); } catch (e) { mapError = e; }
    }
    if (!app.map) await tryHeaderMap();
    let shapesError = null;
    try { await tryShapes(shapesParam ? new URL(shapesParam, location.href) : null); } catch (e) { shapesError = e; }
    start(hashPos);
    if (shapesError) setNotice(`Could not load shapes "${shapesParam}" (${shapesError.message}); drawing territories as nodes.`);
    if (mapError) setNotice(`Could not load map "${mapParam}" (${mapError.message}); ${app.map ? `using ${app.mapName} from the log header instead` : 'showing a fallback layout'}.`);
  } catch (e) {
    console.error(e);
    setNotice(`Could not load: ${e.message}`);
    await showEmpty();
  }
}

init();
