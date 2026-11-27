#!/usr/bin/env python3
"""Naval behaviour per agent from game logs: the invasion funnel and transport churn.

Usage: tools/naval_stats.py runs/x/logs/*.jsonl[.gz]

Funnel: ships built (fleets / transports) -> loads -> landings on enemy coasts -> landings won,
plus armies carried, transports sunk with cargo, and fleet battles. Churn: a loaded transport
moving back to the sea it came from, in the same turn or the owner's next turn (reversals),
the flip-flop measure from docs/rules-naval.md.

Threat projection (`proj/turn`): at the end of each of the player's turns, the number of enemy
coastal territories within one turn's sailing (`ship_moves` seas) of the player's loaded
transports, averaged over all its turns (the coasts the opponents must guard; a fleet in being).
"""
import json
import os
import sys
from collections import defaultdict

from logio import open_log

_maps = {}


def sea_info(path):
    """(coast seas per territory, all-pairs sea distance) for a map file, cached."""
    if path not in _maps:
        m = json.load(open(path))
        ns = len(m.get("seas", []))
        nbr = defaultdict(list)
        for a, b in m.get("sea_adjacency", []):
            nbr[a].append(b)
            nbr[b].append(a)
        dist = []
        for z in range(ns):
            d = {z: 0}
            q = [z]
            for y in q:
                for x in nbr[y]:
                    if x not in d:
                        d[x] = d[y] + 1
                        q.append(x)
            dist.append(d)
        coast = defaultdict(list)
        for t, z in m.get("coasts", []):
            coast[z].append(t)
        _maps[path] = (coast, dist, ns)
    return _maps[path]

acc = defaultdict(lambda: defaultdict(int))
games = 0
for path in sys.argv[1:]:
    with open_log(path) as f:
        lines = [json.loads(l) for l in f]
    if not lines or lines[-1].get("type") != "result":
        continue
    games += 1
    names = {p["seat"]: p["name"].rsplit("#", 1)[0] for p in lines[0]["players"]}
    for p in names.values():
        acc[p]["games"] += 1
    winner = lines[-1].get("winner")
    if winner is not None:
        acc[names[winner]]["wins"] += 1
    cargo, last_from, owner = {}, {}, {}
    zone = {}
    hdr = lines[0]
    map_file = hdr.get("map_file")
    seas = sea_info(map_file) if map_file and os.path.exists(map_file) else None
    moves = (hdr.get("rules", {}).get("naval") or {}).get("ship_moves", 2)
    terr_owner = next((l["owner"][:] for l in lines if l.get("type") == "setup"), [])
    # Each player's own turn count (turn numbers count every player's turns).
    own_turn, seen_turn = defaultdict(int), {}
    for l in lines:
        if l.get("type") == "turn_end" and seas:
            p = l["player"]
            coast, dist, ns = seas
            reach = set()
            for sh, c in cargo.items():
                if c > 0 and owner.get(sh) == p and sh in zone:
                    reach |= {y for y, d in dist[zone[sh]].items() if d <= moves}
            proj = {t for y in reach for t in coast[y] if terr_owner[t] != p}
            acc[names[p]]["proj_sum"] += len(proj)
            acc[names[p]]["own_turns"] += 1
        if l.get("type") != "action":
            continue
        if seen_turn.get(l["player"]) != l["turn"]:
            seen_turn[l["player"]] = l["turn"]
            own_turn[l["player"]] += 1
        ot = own_turn[l["player"]]
        for e in l.get("events", []):
            k = e["kind"]
            if k == "ship_built":
                a = acc[names[e["player"]]]
                a["fleets_built" if e["ship_kind"] == "fleet" else "transports_built"] += 1
                cargo[e["ship"]] = 0
                owner[e["ship"]] = e["player"]
                zone[e["ship"]] = e["zone"]
            elif k == "loaded":
                acc[names[e["player"]]]["loads"] += 1
                acc[names[e["player"]]]["armies_loaded"] += e["count"]
                cargo[e["ship"]] = cargo.get(e["ship"], 0) + e["count"]
            elif k == "ship_moved":
                sh = e["ship"]
                if cargo.get(sh, 0) > 0:
                    prev = last_from.get(sh)
                    if prev is not None and prev[0] == e["to"]:
                        if prev[1] == ot:
                            acc[names[e["player"]]]["rev_same_turn"] += 1
                        elif prev[1] == ot - 1:
                            acc[names[e["player"]]]["rev_next_turn"] += 1
                    acc[names[e["player"]]]["loaded_moves"] += 1
                last_from[sh] = (e["from"], ot)
                zone[sh] = e["to"]
            elif k == "landed":
                a = acc[names[e["player"]]]
                a["landings"] += 1
                a["landings_won"] += bool(e["conquered"])
                a["armies_landed"] += e["count"]
                cargo[e["ship"]] = 0
                if e["conquered"] and terr_owner:
                    terr_owner[e["to"]] = e["player"]
            elif k == "unloaded":
                acc[names[e["player"]]]["unloads_home"] += 1
                cargo[e["ship"]] = 0
            elif k == "conquered" and terr_owner:
                terr_owner[e["to"]] = e["player"]
            elif k == "ship_sunk":
                cargo.pop(e["ship"], None)
                zone.pop(e["ship"], None)
                a = acc[names[e["owner"]]]
                a["ships_lost"] += 1
                a["cargo_lost"] += e["cargo"]
            elif k == "naval_battle":
                acc[names[e["attacker"]]]["fleet_battles"] += 1

cols = ["games", "wins", "fleets_built", "transports_built", "loads", "armies_loaded", "loaded_moves",
        "rev_same_turn", "rev_next_turn", "landings", "landings_won", "armies_landed", "unloads_home", "ships_lost", "cargo_lost",
        "fleet_battles"]
print(f"{games} games")
w = max(len(a) for a in acc) if acc else 10
print(f"{'agent':{w}s} " + " ".join(f"{c[:9]:>9s}" for c in cols) + "  proj/turn")
for agent, a in sorted(acc.items()):
    proj = a["proj_sum"] / a["own_turns"] if a["own_turns"] else 0.0
    print(f"{agent:{w}s} " + " ".join(f"{a[c]:9d}" for c in cols) + f"  {proj:9.2f}")
