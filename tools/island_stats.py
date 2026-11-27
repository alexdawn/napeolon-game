#!/usr/bin/env python3
"""Regions taken and held per agent, from game logs (for naval maps, where a region is an island).

Usage: tools/island_stats.py runs/x/logs/*.jsonl[.gz]

Per agent (seat names without the #seat suffix), summed over its seats:
- taken: regions the seat came to own whole at some point in the game but didn't own at the
  start (each region counted once per game and seat);
- held: regions owned whole at the end that it didn't own at the start;
- beachheads: landings that took the coast; elim: seats knocked out;
- terr: mean territories at the end; TL: share of its games that hit the turn limit.
"""
import json
import sys
from collections import defaultdict

from logio import open_log

_maps = {}


def regions(path):
    if path not in _maps:
        m = json.load(open(path))
        reg = defaultdict(list)
        for t in m["territories"]:
            reg[t["region"]].append(t["id"])
        _maps[path] = dict(reg)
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
                    reg = regions(d["map_file"])
                    names = [p["name"].rsplit("#", 1)[0] for p in d["players"]]
                    np_ = len(names)
                    continue
                if d.get("type") == "setup":
                    owner = list(d["owner"])
                    start = [whole(owner, reg, p) for p in range(np_)]
                    taken = [set() for _ in range(np_)]
                    continue
                if d.get("type") == "result":
                    final = d
                    reason = d["reason"]
                    continue
                if owner is None:
                    continue
                for e in d.get("events", []):
                    k = e.get("kind")
                    if (k == "conquered") or (k == "landed" and e.get("conquered")):
                        p = e["player"]
                        owner[e["to"]] = p
                        if k == "landed":
                            agg[names[p]]["beachheads"] += 1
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
    print(f"{'agent':40} {'seats':>5} {'taken':>6} {'held':>6} {'beach':>6} {'elim':>5} {'terr':>6} {'TL':>5}")
    for name, a in sorted(agg.items()):
        n = a["seats"] or 1
        print(
            f"{name:40} {int(a['seats']):5} {int(a['taken']):6} {int(a['held']):6} "
            f"{int(a['beachheads']):6} {int(a['elim']):5} {a['terr'] / n:6.2f} {a['tl'] / n:5.2f}"
        )


if __name__ == "__main__":
    main(sys.argv[1:])
