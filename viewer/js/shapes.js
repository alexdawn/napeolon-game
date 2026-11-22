// PURE: helpers for the optional shapes file (docs/log-format.md, "Optional shapes file").
// Builds SVG path strings once per map and works out which adjacencies are land borders and
// which are sea lanes (the territories' shapes don't touch). No DOM access, so node can test it.

/** Is this object a shapes file (rather than a map)? */
export function isShapesFile(obj) {
  return Boolean(obj && Array.isArray(obj.territories) && obj.territories.length
    && obj.territories.every((t) => t && Array.isArray(t.paths)));
}

function num(v) {
  // Shortest reasonable text for a coordinate (1 decimal is the format's precision).
  const r = Math.round(v * 10) / 10;
  return Object.is(r, -0) ? '0' : String(r);
}

/** SVG path data for a territory's rings; each ring is implicitly closed. Rings with < 3 points are skipped. */
export function ringsToPath(rings) {
  let d = '';
  for (const ring of rings || []) {
    if (!Array.isArray(ring) || ring.length < 3) continue;
    d += `M${num(ring[0][0])} ${num(ring[0][1])}`;
    for (let i = 1; i < ring.length; i++) d += `L${num(ring[i][0])} ${num(ring[i][1])}`;
    d += 'Z';
  }
  return d;
}

const key = (p) => `${Math.round(p[0] * 10)},${Math.round(p[1] * 10)}`;
const pairKey = (a, b) => (a < b ? `${a}-${b}` : `${b}-${a}`);

/**
 * Analyse a shapes file against its map.
 * @returns {{
 *   paths: Map<id, string>,               // path data per territory
 *   bbox: Map<id, [minX, minY, maxX, maxY]>,
 *   touching: Set<string>,                // "a-b" pairs whose shapes share at least one vertex
 *   seaLanes: Array<[a, b]>,              // adjacency pairs whose shapes don't touch
 *   landEdges: Array<[a, b]>,             // adjacency pairs whose shapes touch
 *   regionBorders: string,                // path data for borders between territories of different regions
 *   coast: string,                        // path data for edges with only one territory (coastlines)
 *   missing: number[],                    // map territory ids with no shape
 *   unlistedTouching: Array<[a, b]>,      // touching pairs that are not in the map's adjacency (data check)
 *   warnings: string[]
 * }}
 */
export function analyzeShapes(map, shapes) {
  const warnings = [];
  const paths = new Map();
  const bbox = new Map();
  const rings = new Map();
  if (shapes.id && map.id && shapes.id !== map.id) warnings.push(`shapes id "${shapes.id}" differs from map id "${map.id}"`);
  if ((shapes.width && map.width && shapes.width !== map.width) || (shapes.height && map.height && shapes.height !== map.height)) {
    warnings.push(`shapes size ${shapes.width}×${shapes.height} differs from map size ${map.width}×${map.height}`);
  }
  const mapIds = new Set((map.territories || []).map((t) => t.id));
  for (const t of shapes.territories || []) {
    if (!mapIds.has(t.id)) { warnings.push(`shape for unknown territory id ${t.id} ignored`); continue; }
    const rs = (t.paths || []).filter((r) => Array.isArray(r) && r.length >= 3);
    rings.set(t.id, rs);
    paths.set(t.id, ringsToPath(rs));
    let b = [Infinity, Infinity, -Infinity, -Infinity];
    for (const r of rs) for (const [x, y] of r) b = [Math.min(b[0], x), Math.min(b[1], y), Math.max(b[2], x), Math.max(b[3], y)];
    bbox.set(t.id, b);
  }
  const missing = [...mapIds].filter((id) => !paths.has(id) || !paths.get(id));
  if (missing.length) warnings.push(`${missing.length} territories have no shape: ${missing.slice(0, 8).join(', ')}${missing.length > 8 ? '…' : ''}`);

  // Vertex -> territories, and edge -> territories.
  const vertexOwners = new Map();
  const edgeOwners = new Map();
  for (const [id, rs] of rings) {
    for (const r of rs) {
      for (let i = 0; i < r.length; i++) {
        const k = key(r[i]);
        let s = vertexOwners.get(k);
        if (!s) vertexOwners.set(k, (s = new Set()));
        s.add(id);
        const k2 = key(r[(i + 1) % r.length]);
        const ek = k < k2 ? `${k}|${k2}` : `${k2}|${k}`;
        let e = edgeOwners.get(ek);
        if (!e) edgeOwners.set(ek, (e = new Set()));
        e.add(id);
      }
    }
  }
  const touching = new Set();
  for (const s of vertexOwners.values()) {
    if (s.size < 2) continue;
    const ids = [...s];
    for (let i = 0; i < ids.length; i++) for (let j = i + 1; j < ids.length; j++) touching.add(pairKey(ids[i], ids[j]));
  }

  const seaLanes = [], landEdges = [];
  const adjKeys = new Set();
  for (const [a, b] of map.adjacency || []) {
    adjKeys.add(pairKey(a, b));
    if (!paths.has(a) || !paths.has(b)) continue; // no shapes: leave to the node-and-edge drawing
    (touching.has(pairKey(a, b)) ? landEdges : seaLanes).push([a, b]);
  }
  const unlistedTouching = [...touching].filter((k) => !adjKeys.has(k)).map((k) => k.split('-').map(Number));

  // Border lines: walk each ring and emit runs of edges that are region borders or coastline.
  const regionOf = new Map((map.territories || []).map((t) => [t.id, t.region]));
  let regionBorders = '', coast = '';
  for (const [id, rs] of rings) {
    for (const r of rs) {
      const n = r.length;
      const cls = new Array(n);
      for (let i = 0; i < n; i++) {
        const k = key(r[i]), k2 = key(r[(i + 1) % n]);
        const owners = edgeOwners.get(k < k2 ? `${k}|${k2}` : `${k2}|${k}`);
        if (owners.size === 1) cls[i] = 'coast';
        else {
          // Emit a shared edge once (from the lowest id), as a region border if any other owner is in another region.
          const others = [...owners].filter((o) => o !== id);
          if (others.some((o) => o < id)) cls[i] = null;
          else cls[i] = others.some((o) => regionOf.get(o) !== regionOf.get(id)) ? 'region' : null;
        }
      }
      // Start runs just after a class change so a run that wraps around the ring end stays whole.
      let start = 0;
      for (let i = 0; i < n; i++) if (cls[i] !== cls[(i - 1 + n) % n]) { start = i; break; }
      let cur = null, d = '';
      const flush = () => {
        if (cur === 'coast') coast += d;
        else if (cur === 'region') regionBorders += d;
        d = '';
      };
      for (let j = 0; j < n; j++) {
        const i = (start + j) % n;
        const c = cls[i];
        if (c !== cur) { flush(); cur = c; if (c) d = `M${num(r[i][0])} ${num(r[i][1])}`; }
        if (c) { const p = r[(i + 1) % n]; d += `L${num(p[0])} ${num(p[1])}`; }
      }
      flush();
    }
  }
  return { paths, bbox, touching, seaLanes, landEdges, regionBorders, coast, missing, unlistedTouching, warnings };
}

/** Shapes file path next to a map path: "maps/us-states.json" -> "maps/us-states.shapes.json". */
export function shapesPathFor(mapPath) {
  if (!mapPath) return null;
  const [p, q] = String(mapPath).split(/(?=[?#])/);
  if (/\.shapes\.json$/i.test(p)) return null;
  return (/\.json$/i.test(p) ? p.replace(/\.json$/i, '.shapes.json') : `${p}.shapes.json`) + (q || '');
}

/** Median distance from each label point to its nearest neighbour (used to size node badges). */
export function medianNearest(points) {
  if (points.length < 2) return 100;
  const d = points.map((p, i) => {
    let best = Infinity;
    for (let j = 0; j < points.length; j++) if (j !== i) best = Math.min(best, Math.hypot(p.x - points[j].x, p.y - points[j].y));
    return best;
  }).sort((a, b) => a - b);
  return d[Math.floor(d.length / 2)];
}
