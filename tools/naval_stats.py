#!/usr/bin/env python3
"""Naval behaviour per agent from game logs: the invasion funnel and transport churn.

Usage: tools/naval_stats.py runs/x/logs/*.jsonl

Funnel: ships built (fleets / transports) -> loads -> landings on enemy coasts -> landings won,
plus armies carried, transports sunk with cargo, and fleet battles. Churn: a loaded transport
moving back to the sea it came from, in the same turn or the owner's next turn (reversals),
the flip-flop measure from docs/rules-naval.md.
"""
import json
import sys
from collections import defaultdict

acc = defaultdict(lambda: defaultdict(int))
games = 0
for path in sys.argv[1:]:
    with open(path) as f:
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
    # Each player's own turn count (turn numbers count every player's turns).
    own_turn, seen_turn = defaultdict(int), {}
    for l in lines:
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
            elif k == "landed":
                a = acc[names[e["player"]]]
                a["landings"] += 1
                a["landings_won"] += bool(e["conquered"])
                a["armies_landed"] += e["count"]
                cargo[e["ship"]] = 0
            elif k == "unloaded":
                acc[names[e["player"]]]["unloads_home"] += 1
                cargo[e["ship"]] = 0
            elif k == "ship_sunk":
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
print(f"{'agent':{w}s} " + " ".join(f"{c[:9]:>9s}" for c in cols))
for agent, a in sorted(acc.items()):
    print(f"{agent:{w}s} " + " ".join(f"{a[c]:9d}" for c in cols))
