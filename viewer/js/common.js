// Loading and small view helpers shared by the replay viewer (main.js) and the play page.
import { indexMap } from './log.js';
import { analyzeShapes, isShapesFile } from './shapes.js';
import { seatColor } from './colors.js';
import { bytesToText } from './gzip.js';

export const REPO_ROOT = new URL('../../', import.meta.url); // viewer/js/common.js -> repo root

export async function fetchText(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${res.status} ${res.statusText} for ${url}`);
  return res.text();
}

/** Fetch a game log, gunzipping it if it's compressed (.jsonl.gz). */
export async function fetchLogText(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${res.status} ${res.statusText} for ${url}`);
  return bytesToText(await res.arrayBuffer());
}

/** Read a dropped or picked File as text, gunzipping it if it's compressed. */
export async function fileText(file) {
  return bytesToText(await file.arrayBuffer());
}

/**
 * Load a map file (path relative to the repository root, or a URL) and its shapes file
 * (maps/<id>.shapes.json) if there is one. Returns {map, shapes, shapeInfo, warnings}.
 */
export async function loadMapWithShapes(mapPath) {
  const url = new URL(mapPath, REPO_ROOT);
  const map = JSON.parse(await fetchText(url));
  if (!map || !Array.isArray(map.territories)) throw new Error(`${mapPath} does not look like a map file`);
  indexMap(map);
  let shapes = null, shapeInfo = null;
  const warnings = [];
  if (map.id) {
    try {
      const res = await fetch(new URL(`maps/${map.id}.shapes.json`, REPO_ROOT));
      if (res.ok) {
        const obj = await res.json();
        if (isShapesFile(obj)) {
          shapes = obj;
          shapeInfo = analyzeShapes(map, shapes);
          warnings.push(...shapeInfo.warnings.map((w) => `shapes: ${w}`));
        }
      }
    } catch { /* no shapes: draw nodes */ }
  }
  return { map, shapes, shapeInfo, warnings };
}

/** Line-colour legend for the chart: one swatch and name per seat. */
export function fillChartLegend(el, nSeats, namer) {
  el.textContent = '';
  for (let s = 0; s < nSeats; s++) {
    const item = document.createElement('span');
    item.className = 'rg';
    const sw = document.createElement('span');
    Object.assign(sw.style, { display: 'inline-block', width: '14px', height: '3px', borderRadius: '2px', background: seatColor(s) });
    item.append(sw, namer.player(s));
    el.appendChild(item);
  }
}
