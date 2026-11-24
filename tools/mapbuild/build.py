#!/usr/bin/env python3
"""Build a real-geography map for the strategy engine.

    tools/mapbuild/.venv/bin/python -I tools/mapbuild/build.py <map-id> <source-file> [--out maps]

<map-id> is one of the keys in configs.py (us-states, gb-historic-counties, japan-provinces,
europe-napoleonic).
<source-file> is the downloaded shapefile (.shp) or GeoJSON (see fetch.sh).

Writes <out>/<id>.json (engine map), <out>/<id>.shapes.json (simplified polygons for the
viewer, same coordinate space) and <out>/<id>.report.md (sea lanes, degrees, bonuses).
"""
import argparse
import json
import math
import os
import sys
from collections import defaultdict

import numpy as np
import shapely
from pyproj import Transformer
from shapely.geometry import LineString, MultiPolygon, Polygon, box, shape
from shapely.ops import nearest_points, polylabel, unary_union

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from configs import CONFIGS  # noqa: E402

WIDTH = 1000.0
MARGIN = 25.0


# ---------------------------------------------------------------- loading

def load_groups(cfg, path):
    """Aggregate source units (e.g. Natural Earth admin-1) into territories.

    cfg["groups"] maps territory name -> list of selectors, matched against the record fields
    named in cfg["group_fields"]:
      "a0:XXX"         every unit whose country field equals XXX
      "rg:XXX:Region"  units of country XXX whose region field equals Region
      "a1:CODE"        the unit whose unit-code field equals CODE
    The most specific selector wins (a1 > rg > a0). Units matching nothing are dropped.
    Every selector must match at least one unit (catches typos). Returns
    ({name: (name, geometry)}, {name: [unit labels]})."""
    import shapefile
    f = cfg["group_fields"]
    by_a1, by_rg, by_a0 = {}, {}, {}
    for terr, sels in cfg["groups"].items():
        for sel in sels:
            kind, _, rest = sel.partition(":")
            table = {"a1": by_a1, "rg": by_rg, "a0": by_a0}[kind]
            if rest in table:
                raise SystemExit(f"selector {sel} used twice ({table[rest]}, {terr})")
            table[rest] = terr
    used = set()
    geoms, units = defaultdict(list), defaultdict(list)
    r = shapefile.Reader(path)
    for sr in r.iterShapeRecords():
        rec = sr.record.as_dict()
        a0, a1, rg = rec[f["a0"]], rec[f["a1"]], rec[f["rg"]]
        for kind, k, table in (("a1", a1, by_a1), ("rg", f"{a0}:{rg}", by_rg), ("a0", a0, by_a0)):
            if k in table:
                terr = table[k]
                used.add(f"{kind}:{k}")
                break
        else:
            continue
        geoms[terr].append(shapely.make_valid(shape(sr.shape.__geo_interface__)))
        units[terr].append(f"{rec[f['name']]} ({a0})")
    unused = sorted(s for sels in cfg["groups"].values() for s in sels if s not in used)
    if unused:
        raise SystemExit(f"selectors matched no source unit: {unused}")
    out = {k: (k, unary_union(gs)) for k, gs in geoms.items()}
    return out, {k: sorted(v) for k, v in units.items()}


def load_features(cfg, path):
    """Return {key: (display_name, shapely geometry in source CRS)}."""
    feats = []
    if cfg["loader"] == "shp":
        import shapefile
        r = shapefile.Reader(path)
        for sr in r.iterShapeRecords():
            rec = sr.record.as_dict()
            feats.append((rec[cfg["key_field"]], rec[cfg["name_field"]], shape(sr.shape.__geo_interface__)))
    else:
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
        for ft in data["features"]:
            p = ft["properties"]
            feats.append((p[cfg["key_field"]], p[cfg["name_field"]], shape(ft["geometry"])))

    rename = cfg.get("rename", {})
    table = cfg.get("names")
    geoms, labels = defaultdict(list), {}
    for key, name, geom in feats:
        if key in cfg.get("drop", []):
            continue
        parent = cfg.get("merge", {}).get(key, key)
        if parent == key:  # the parent feature supplies the display name
            labels[rename.get(key, key)] = rename.get(name, name)
        geoms[rename.get(parent, parent)].append(shapely.make_valid(geom))
    out = {}
    for key, gs in geoms.items():
        name = table[key] if table else labels[key]
        out[key] = (name, unary_union(gs) if len(gs) > 1 else gs[0])
    return out


def polys_only(geom):
    """Keep only polygonal parts (make_valid can emit lines/points)."""
    if geom.is_empty:
        return MultiPolygon()
    if isinstance(geom, (Polygon, MultiPolygon)):
        return geom
    parts = [g for g in getattr(geom, "geoms", []) if isinstance(g, (Polygon, MultiPolygon))]
    return unary_union(parts) if parts else MultiPolygon()


def projector(src, dst):
    tr = Transformer.from_crs(src, dst, always_xy=True)

    def f(geom):
        return shapely.transform(geom, lambda a: np.column_stack(tr.transform(a[:, 0], a[:, 1])))
    return f


def parts(geom):
    return list(geom.geoms) if hasattr(geom, "geoms") else [geom]


# ---------------------------------------------------------------- graph

def build_graph(cfg, keys, geoms):
    """Land edges from shared borders, plus automatic narrow-water lanes."""
    snap, min_shared, sea = cfg["snap"], cfg["min_shared"], cfg["sea_dist"]
    fine = [g.simplify(cfg["simplify"]) for g in geoms]
    buffered = [g.buffer(snap) for g in fine]
    boundaries = [g.boundary for g in fine]
    tree = shapely.STRtree(fine)
    land, straits, touches = {}, {}, {}
    for i in range(len(keys)):
        for j in tree.query(fine[i], predicate="dwithin", distance=max(sea, 2 * snap)):
            j = int(j)
            if j <= i:
                continue
            d = fine[i].distance(fine[j])
            if d <= 2 * snap:
                shared = max(boundaries[i].intersection(buffered[j]).length,
                             boundaries[j].intersection(buffered[i]).length)
                if shared >= min_shared:
                    land[(i, j)] = shared
                    continue
                touches[(i, j)] = shared  # point or very short contact: not an edge
                if d <= snap:
                    continue
            if d <= sea and crosses_water(i, j, fine, tree):
                straits[(i, j)] = d
    return land, straits, touches, fine


def crosses_water(i, j, geoms, tree, max_land=0.25):
    """True if the shortest segment between i and j runs mostly over water, i.e. not through
    a third territory (rejects inland pairs that are merely close via a neighbour)."""
    a, b = nearest_points(geoms[i], geoms[j])
    seg = LineString([a, b])
    if seg.length == 0:
        return True
    over_land = sum(seg.intersection(geoms[k]).length for k in tree.query(seg) if k not in (i, j))
    return over_land <= max_land * seg.length


def components(n, edges):
    parent = list(range(n))

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x
    for a, b in edges:
        parent[find(a)] = find(b)
    comps = defaultdict(list)
    for i in range(n):
        comps[find(i)].append(i)
    return list(comps.values())


# ---------------------------------------------------------------- helpers

def label_point(geom, tol):
    biggest = max(parts(geom), key=lambda p: p.area)
    # Ignore holes (lakes, slivers between merged pieces): they pull polylabel off-centre.
    biggest = Polygon(biggest.exterior)
    try:
        pt = polylabel(biggest, tolerance=tol)
    except Exception:
        pt = biggest.representative_point()
    if not biggest.contains(pt):
        pt = biggest.representative_point()
    return pt


def rust_round(x):
    return math.floor(x + 0.5) if x >= 0 else -math.floor(-x + 0.5)


def fit_inset(geom, target_box):
    """Scale/translate geom so that its bbox fits (minx, miny, width) of target_box."""
    minx, miny, maxx, maxy = geom.bounds
    tx, ty, tw = target_box
    s = tw / (maxx - minx)
    return shapely.affinity.affine_transform(geom, [s, 0, 0, s, tx - minx * s, ty - miny * s])


# ---------------------------------------------------------------- main

def build(cfg, src_path, out_dir):
    import shapely.affinity  # noqa: F401
    if "groups" in cfg:
        feats, units = load_groups(cfg, src_path)
    else:
        feats, units = load_features(cfg, src_path), None
    to_plane = projector(cfg["src_crs"], cfg["crs"])
    clip = box(*cfg["clip_lonlat"]) if "clip_lonlat" in cfg else None
    if cfg.get("erase_lonlat"):
        # Boxes removed before projection (remote islands that belong to a unit, e.g. Jan Mayen).
        erase = unary_union([box(*b) for b in cfg["erase_lonlat"]])
        clip = (clip if clip is not None else box(-180, -90, 180, 90)).difference(erase)

    region_names = list(cfg["regions"].keys())
    region_of = {k: r for r, ks in enumerate(cfg["regions"].values()) for k in ks}
    missing = set(feats) - set(region_of)
    unknown = set(region_of) - set(feats)
    if missing or unknown:
        raise SystemExit(f"region table mismatch: not in regions {sorted(missing)}, not in data {sorted(unknown)}")

    # Order: by region, then west-to-east within region (stable, readable ids).
    keys = sorted(feats, key=lambda k: (region_of[k], feats[k][0]))
    names = [feats[k][0] for k in keys]
    geoms = []
    for k in keys:
        g = feats[k][1]
        if clip is not None:
            g = g.intersection(clip)
        g = polys_only(to_plane(polys_only(g)))
        if not g.is_valid:
            g = g.buffer(0)
        geoms.append(g)
    idx = {k: i for i, k in enumerate(keys)}
    n = len(keys)

    land, straits, touches, fine = build_graph(cfg, keys, geoms)
    coarse = [g.simplify(max(cfg["simplify"], cfg["sea_dist"] / 40)) for g in fine]

    # Lanes: automatic straits, manual lanes, then connectivity fixes.
    lanes = {}  # (i, j) -> (distance_m, kind, note)
    for (i, j), d in straits.items():
        lanes[(i, j)] = (d, "strait", "")
    warnings = []
    for a, b, note in cfg["manual_lanes"]:
        i, j = sorted((idx[a], idx[b]))
        if (i, j) in land:
            warnings.append(f"manual lane {names[i]}–{names[j]} already land-adjacent; ignored")
            continue
        d = coarse[i].distance(coarse[j])
        kind = "strait" if (i, j) in lanes else "manual"
        lanes[(i, j)] = (d, kind, note)
    for a, b in cfg.get("exclude_edges", []):
        i, j = sorted((idx[a], idx[b]))
        land.pop((i, j), None)
        lanes.pop((i, j), None)

    while True:
        comps = components(n, list(land) + list(lanes))
        if len(comps) == 1:
            break
        comps.sort(key=len)
        small = comps[0]
        rest = [x for c in comps[1:] for x in c]
        best = min(((coarse[i].distance(coarse[j]), i, j) for i in small for j in rest))
        d, i, j = best
        i, j = sorted((i, j))
        lanes[(i, j)] = (d, "connect", "auto: shortest lane joining a disconnected component")

    edges = sorted(set(land) | set(lanes))
    nbrs = defaultdict(set)
    for a, b in edges:
        nbrs[a].add(b)
        nbrs[b].add(a)
    isolated = [names[i] for i in range(n) if not nbrs[i]]
    assert not isolated, isolated

    # Display geometry (insets for far-off territories).
    disp = list(geoms)
    insets = cfg.get("insets", {})
    if insets:
        main = unary_union([g for k, g in zip(keys, geoms) if k not in insets])
        mx0, my0, mx1, my1 = main.bounds
        w = mx1 - mx0
        for k, ins in insets.items():
            g = polys_only(projector(cfg["src_crs"], ins["crs"])(feats[k][1]))
            disp[idx[k]] = fit_inset(g, (mx0 + ins["left_frac"] * w, my0 + ins["bottom_frac"] * w,
                                         ins["width_frac"] * w))

    allb = unary_union(disp).bounds
    bx0, by0, bx1, by1 = allb
    scale = (WIDTH - 2 * MARGIN) / (bx1 - bx0)
    height = round((by1 - by0) * scale + 2 * MARGIN)

    def to_px(x, y):
        return (MARGIN + (x - bx0) * scale, MARGIN + (by1 - y) * scale)

    def geom_to_px(g):
        return shapely.transform(g, lambda a: np.column_stack(to_px(a[:, 0], a[:, 1])))

    label_tol = 1.0 / scale  # ~1 px
    pts = [to_px(*label_point(g, label_tol).coords[0]) for g in disp]

    # Region bonuses (engine generator formula).
    regions = []
    region_stats = []
    for r, rname in enumerate(region_names):
        members = [i for i in range(n) if region_of[keys[i]] == r]
        borders = sum(1 for i in members if any(region_of[keys[m]] != r for m in nbrs[i]))
        bonus = max(1, rust_round((len(members) + 2 * borders) / 3.5))
        regions.append({"id": r, "name": rname, "bonus": bonus})
        region_stats.append((rname, len(members), borders, bonus))

    territories = [{"id": i, "name": names[i], "region": region_of[keys[i]],
                    "x": round(pts[i][0], 1), "y": round(pts[i][1], 1)} for i in range(n)]
    if "forage" in cfg:
        missing = [names[i] for i in range(n) if names[i] not in cfg["forage"]]
        if missing:
            raise SystemExit(f"forage values missing for: {missing}")
        for t in territories:
            t["forage"] = cfg["forage"][t["name"]]

    os.makedirs(out_dir, exist_ok=True)
    write_map(os.path.join(out_dir, cfg["id"] + ".json"), cfg, height, regions, territories, edges)
    shapes_size = write_shapes(os.path.join(out_dir, cfg["id"] + ".shapes.json"), cfg, height, disp,
                               geom_to_px, scale)
    write_report(os.path.join(out_dir, cfg["id"] + ".report.md"), cfg, keys, names, region_names,
                 region_of, edges, land, lanes, touches, nbrs, region_stats, warnings, geoms,
                 shapes_size, src_path, units)
    print(f"{cfg['id']}: {n} territories, {len(regions)} regions, {len(edges)} edges "
          f"({len(land)} land, {len(lanes)} sea lanes), height {height}, shapes {shapes_size // 1024} KB")
    for w_ in warnings:
        print("  warning:", w_)


def write_map(path, cfg, height, regions, territories, edges):
    lines = ["{", f' "id": {json.dumps(cfg["id"])},', f' "name": {json.dumps(cfg["name"], ensure_ascii=False)},',
             f' "width": {int(WIDTH)},', f' "height": {height},', ' "regions": [']
    lines.append(",\n".join("  " + json.dumps(r, ensure_ascii=False) for r in regions))
    lines.append(" ],")
    lines.append(' "territories": [')
    lines.append(",\n".join("  " + json.dumps(t, ensure_ascii=False) for t in territories))
    lines.append(" ],")
    lines.append(' "adjacency": [')
    lines.append(",\n".join(f"  [{a}, {b}]" for a, b in edges))
    lines.append(" ]")
    lines.append("}")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")


def write_shapes(path, cfg, height, disp, geom_to_px, scale):
    try:
        simp = list(shapely.coverage_simplify(np.array(disp, dtype=object), cfg["shapes_tol"]))
    except Exception:
        simp = [g.simplify(cfg["shapes_tol"]) for g in disp]
    min_area = 2.0  # px^2: drop specks
    out = []
    for i, g in enumerate(simp):
        g = polys_only(geom_to_px(g))
        paths = []
        polys = sorted(parts(g), key=lambda p: -p.area)
        for k, p in enumerate(polys):
            if p.is_empty or (p.area < min_area and k > 0):
                continue
            for ring in [p.exterior] + [r for r in p.interiors if Polygon(r).area >= 4 * min_area]:
                coords = [[round(x, 1), round(y, 1)] for x, y in ring.coords[:-1]]
                dedup = [c for m, c in enumerate(coords) if m == 0 or c != coords[m - 1]]
                if len(dedup) >= 3:
                    paths.append(dedup)
        out.append({"id": i, "paths": paths})
    doc = {"id": cfg["id"], "width": int(WIDTH), "height": height, "territories": out}
    text = json.dumps(doc, separators=(",", ":"))
    with open(path, "w", encoding="utf-8") as f:
        f.write(text + "\n")
    return len(text) + 1


def write_report(path, cfg, keys, names, region_names, region_of, edges, land, lanes, touches, nbrs,
                 region_stats, warnings, geoms, shapes_size, src_path, units=None):
    n = len(keys)
    L = [f"# {cfg['name']} (`{cfg['id']}`) build report", "",
         "Generated by `tools/mapbuild/build.py`; do not edit by hand.", "",
         f"- Territories: {n}", f"- Regions: {len(region_names)}",
         f"- Edges: {len(edges)} ({len(land)} land borders, {len(lanes)} sea lanes)",
         f"- Source file: `{os.path.basename(src_path)}` (see `maps/SOURCES.md`)",
         f"- Projection: `{cfg['crs']}`", "",
         "## Thresholds", "",
         f"- Snap tolerance (border buffer): {cfg['snap']:g} m",
         f"- Minimum shared border for a land edge: {cfg['min_shared']:g} m",
         f"- Automatic strait lane if coasts are within: {cfg['sea_dist'] / 1000:g} km",
         f"- Adjacency pre-simplification: {cfg['simplify']:g} m; viewer shapes simplification: "
         f"{cfg['shapes_tol']:g} m ({shapes_size // 1024} KB)", ""]
    if warnings:
        L += ["## Warnings", ""] + [f"- {w}" for w in warnings] + [""]
    L += ["## Sea lanes", "",
          "Kinds: `strait` = automatic, coasts closer than the threshold; `manual` = added in "
          "`configs.py` with a reason; `connect` = added automatically to make the map connected.", "",
          "| A | B | Distance (km) | Kind | Note |", "|---|---|---:|---|---|"]
    for (i, j), (d, kind, note) in sorted(lanes.items(), key=lambda kv: kv[1][0]):
        L.append(f"| {names[i]} | {names[j]} | {d / 1000:.1f} | {kind} | {note} |")
    L += ["", "## Regions", "", "Bonus = max(1, round((size + 2 * borders) / 3.5)), borders = members "
          "adjacent to another region.", "", "| Region | Size | Border territories | Bonus |",
          "|---|---:|---:|---:|"]
    for rname, size, borders, bonus in region_stats:
        L.append(f"| {rname} | {size} | {borders} | {bonus} |")
    L += ["", "## Territories", "", "| Id | Name | Key | Region | Degree | Neighbours (sea lanes marked ~) |",
          "|---:|---|---|---|---:|---|"]
    for i in range(n):
        nb = []
        for m in sorted(nbrs[i], key=lambda m: names[m]):
            e = tuple(sorted((i, m)))
            nb.append(("~" if e in lanes else "") + names[m])
        L.append(f"| {i} | {names[i]} | {keys[i]} | {region_names[region_of[keys[i]]]} | {len(nbrs[i])} | "
                 f"{', '.join(nb)} |")
    L += ["", "## Near misses (contacts too short to count as a border)", "",
          "| A | B | Shared length (m) |", "|---|---|---:|"]
    for (i, j), s in sorted(touches.items()):
        if (i, j) not in lanes:
            L.append(f"| {names[i]} | {names[j]} | {s:.0f} |")
    L += ["", "## Short land borders (under 3 x minimum; worth a look)", "",
          "| A | B | Shared length (km) |", "|---|---|---:|"]
    for (i, j), s in sorted(land.items(), key=lambda kv: kv[1]):
        if s < 3 * cfg["min_shared"]:
            L.append(f"| {names[i]} | {names[j]} | {s / 1000:.1f} |")
    if units:
        L += ["", "## Territory composition (source units merged into each territory)", "",
              "| Territory | Units |", "|---|---|"]
        for i in range(n):
            L.append(f"| {names[i]} | {', '.join(units[keys[i]])} |")
    if cfg.get("doubtful"):
        L += ["", "## Notes on doubtful edges", ""]
        disp = dict(zip(keys, names))
        for a, b, note in cfg["doubtful"]:
            L.append(f"- **{disp.get(a, a)} – {disp.get(b, b)}**: {note}")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(L) + "\n")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("map", choices=sorted(CONFIGS))
    ap.add_argument("source")
    ap.add_argument("--out", default="maps")
    a = ap.parse_args()
    build(CONFIGS[a.map], a.source, a.out)


if __name__ == "__main__":
    main()
