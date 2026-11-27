#!/usr/bin/env python3
"""Regions taken and held per agent, from game logs (for naval maps, where a region is an island).

Usage: tools/island_stats.py runs/x/logs/*.jsonl[.gz]

Per agent (seat names without the #seat suffix), summed over its seats:
- taken: regions the seat came to own whole at some point in the game but didn't own at the
  start (each region counted once per game and seat);
- held: regions owned whole at the end that it didn't own at the start;
- beachheads: landings that took the coast; kept: share of those still ours at our next turn
  (a coast taken by several transports in one turn counts once); elim: seats knocked out;
- terr: mean territories at the end; TL: share of its games that hit the turn limit;
- ov0 / ov1: mean overseas territories at the start / end, where overseas means on a landmass
  (land-connected component) other than the seat's home one (where it started with the most).
"""
import json
import sys
from collections import defaultdict

from logio import open_log

_maps = {}


def regions(path):
    return load_map(path)[0]


def load_map(path):
    """(territories per region, landmass id per territory)."""
    if path not in _maps:
        m = json.load(open(path))
        reg = defaultdict(list)
        for t in m["territories"]:
            reg[t["region"]].append(t["id"])
        n = len(m["territories"])
        nb = defaultdict(list)
        for a, b in m["adjacency"]:
            nb[a].append(b)
            nb[b].append(a)
        land = [-1] * n
        for t in range(n):
            if land[t] < 0:
                land[t] = t
                q = [t]
                for u in q:
                    for v in nb[u]:
                        if land[v] < 0:
                            land[v] = t
                            q.append(v)
        _maps[path] = (dict(reg), land)
    return _maps[path]


def whole(owner, reg, p):
    return {r for r, ts in reg.items() if all(owner[t] == p for t in ts)}


def main(paths):
    agg = defaultdict(lambda: defaultdict(float))
    for path in paths:
        if path.endswith(".done"):
            continue
        header = None
        owner = None
        start = None
        taken = None
        final = None
        reason = None
        with open_log(path) as f:
            for line in f:
                d = json.loads(line)
                if header is None and "players" in d:
                    header = d
                    reg, landmass = load_map(d["map_file"])
                    names = [p["name"].rsplit("#", 1)[0] for p in d["players"]]
                    np_ = len(names)
                    continue
                if d.get("type") == "setup":
                    owner = list(d["owner"])
                    start = [whole(owner, reg, p) for p in range(np_)]
                    taken = [set() for _ in range(np_)]
                    pending = [set() for _ in range(np_)]
                    owner0 = list(owner)
                    continue
                if d.get("type") == "result":
                    final = d
                    reason = d["reason"]
                    continue
                if owner is None:
                    continue
                for e in d.get("events", []):
                    k = e.get("kind")
                    if k == "turn_started":
                        p = e["player"]
                        for t in pending[p]:
                            agg[names[p]]["kept"] += owner[t] == p
                            agg[names[p]]["beach_n"] += 1
                        pending[p] = set()
                    if (k == "conquered") or (k == "landed" and e.get("conquered")):
                        p = e["player"]
                        owner[e["to"]] = p
                        if k == "landed":
                            agg[names[p]]["beachheads"] += 1
                            pending[p].add(e["to"])
                        r = next(r for r, ts in reg.items() if e["to"] in ts)
                        if r not in start[p] and all(owner[t] == p for t in reg[r]):
                            taken[p].add(r)
        if owner is None or final is None:
            continue
        for p in range(np_):
            a = agg[names[p]]
            a["seats"] += 1
            a["taken"] += len(taken[p])
            a["held"] += len(whole(owner, reg, p) - start[p])
            terr = sum(o == p for o in owner)
            a["terr"] += terr
            a["elim"] += terr == 0
            a["tl"] += reason == "turn_limit"
            home_counts = defaultdict(int)
            for t, o in enumerate(owner0):
                if o == p:
                    home_counts[landmass[t]] += 1
            if home_counts:
                home = max(home_counts, key=lambda k: (home_counts[k], -k))
                a["ov0"] += sum(1 for t, o in enumerate(owner0) if o == p and landmass[t] != home)
                a["ov1"] += sum(1 for t, o in enumerate(owner) if o == p and landmass[t] != home)
    print(f"{'agent':40} {'seats':>5} {'taken':>6} {'held':>6} {'beach':>6} {'elim':>5} {'terr':>6} {'TL':>5} {'kept':>5} {'ov0':>5} {'ov1':>5}")
    for name, a in sorted(agg.items()):
        n = a["seats"] or 1
        print(
            f"{name:40} {int(a['seats']):5} {int(a['taken']):6} {int(a['held']):6} "
            f"{int(a['beachheads']):6} {int(a['elim']):5} {a['terr'] / n:6.2f} {a['tl'] / n:5.2f} {a['kept'] / max(a['beach_n'], 1):5.2f} {a['ov0'] / n:5.2f} {a['ov1'] / n:5.2f}"
        )


if __name__ == "__main__":
    main(sys.argv[1:])
