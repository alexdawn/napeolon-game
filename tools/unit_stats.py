#!/usr/bin/env python3
"""Unit types from game logs (docs/rules-napoleonic.md, step 4): what each agent buys and fields.

Usage: tools/unit_stats.py runs/x/logs/*.jsonl[.gz]

Per agent (name without the seat suffix): reinforcement points spent from the pool by type
(raised cavalry and artillery at the header's costs, placed infantry at 1; card bonuses left
out), the cavalry and artillery shares of its army units (pooled over turn_end snapshots),
pursuit hits its side scored (the `pursuit` part of pursuit events against the other side;
in a battle the pursuer is the side that didn't retreat) and pursuit hits per game.
"""
import json
import sys
from collections import defaultdict

from logio import open_log

acc = defaultdict(lambda: defaultdict(float))
games = 0
for path in sys.argv[1:]:
    with open_log(path) as fh:
        lines = [json.loads(l) for l in fh]
    if not lines or lines[-1].get("type") != "result":
        continue
    games += 1
    hdr = lines[0]
    names = [p["name"].rsplit("#", 1)[0] for p in hdr["players"]]
    units = hdr.get("rules", {}).get("units", {})
    cost = {"infantry": 1, "cavalry": units.get("cavalry_cost", 2), "artillery": units.get("artillery_cost", 2)}
    owner = list(lines[1]["owner"])
    for n in set(names):
        acc[n]["games"] += names.count(n)
    for l in lines:
        if l["type"] == "action":
            p = l["player"]
            for e in l["events"]:
                k = e["kind"]
                if k == "placed" and e.get("source") == "pool" and e["player"] == p:
                    u = e.get("unit", "infantry")
                    acc[names[p]]["pts_" + u] += e["count"] * cost[u]
                    acc[names[p]]["n_" + u] += e["count"]
                elif k == "conquered":
                    owner[e["to"]] = e["player"]
                elif k == "pursuit":
                    if e["player"] == p:
                        # The attacker retreated: the defender (target's owner) pursued.
                        r = next((x for x in l["events"] if x["kind"] == "retreat"), None)
                        pursuer = owner[r["territory"]] if r else None
                    else:
                        pursuer = p
                    if pursuer is not None:
                        acc[names[pursuer]]["pursuit"] += e.get("pursuit", 0)
                        acc[names[pursuer]]["retreat_hits"] += e["count"]
        elif l["type"] == "turn_end":
            for m in l.get("marshals", []):
                if m.get("territory") is None:
                    continue
                a = acc[names[m["owner"]]]
                a["army_units"] += m["units"]
                a["army_cav"] += m.get("cavalry", 0)
                a["army_art"] += m.get("artillery", 0)

print(f"{games} games")
print("agent | seat-games | points: inf / cav / art | cav pts share | art pts share | cav / art per game | army cav share | army art share | pursuit hits per game | retreat hits per game")
for n, a in sorted(acc.items()):
    pts = a["pts_infantry"] + a["pts_cavalry"] + a["pts_artillery"]
    g = max(a["games"], 1)
    au = max(a["army_units"], 1)
    print(f"{n} | {a['games']:.0f} | {a['pts_infantry']/g:.0f} / {a['pts_cavalry']/g:.1f} / {a['pts_artillery']/g:.1f} | "
          f"{a['pts_cavalry']/max(pts,1):.3f} | {a['pts_artillery']/max(pts,1):.3f} | {a['n_cavalry']/g:.1f} / {a['n_artillery']/g:.1f} | "
          f"{a['army_cav']/au:.3f} | {a['army_art']/au:.3f} | {a['pursuit']/g:.2f} | {a['retreat_hits']/g:.2f}")
