#!/usr/bin/env python3
"""Stack sizes and losses from game logs, for the forage ruleset (docs/rules-napoleonic.md).

Usage: tools/forage_stats.py runs/x/logs/*.jsonl[.gz]

Per run: games, mean player-turns, turn-limit share, mean largest stack (averaged over every
turn_end), mean share of armies above the forage limit (with the log's forage rules, or the
default ones when forage is off, so runs compare on the same yardstick; marshals' trains from
the turn_end snapshots), armies lost to
attrition and in combat (land battles and landings), and mean territories with more than one
army per player (spread).
"""
import json
import math
import sys
from collections import defaultdict

from logio import open_log

DEFAULT = {"base": 3, "bonus_scale": 2.0, "winter_every": 0, "winter_factor": 0.5}


def limits(map_def, forage):
    f = {**DEFAULT, **(forage or {})}
    size = defaultdict(int)
    for t in map_def["territories"]:
        size[t["region"]] += 1
    bonus = {r["id"]: r["bonus"] for r in map_def["regions"]}
    lim = [f["base"] + math.floor(f["bonus_scale"] * bonus[t["region"]] / size[t["region"]]) for t in map_def["territories"]]
    return lim, f


acc = defaultdict(float)
by_agent = defaultdict(float)
game_stack = []
maps = {}
for path in sys.argv[1:]:
    with open_log(path) as fh:
        lines = [json.loads(l) for l in fh]
    if not lines or lines[-1].get("type") != "result":
        continue
    h = lines[0]
    if h["map_file"] not in maps:
        with open(h["map_file"]) as m:
            maps[h["map_file"]] = json.load(m)
    forage = h["rules"].get("forage")
    lim, f = limits(maps[h["map_file"]], forage)
    owner, armies = list(lines[1]["owner"]), list(lines[1]["armies"])
    names = {p["seat"]: p["name"].rsplit("#", 1)[0] for p in h["players"]}
    snaps, stack_sum = 0, 0
    for l in lines:
        if l["type"] == "action":
            for e in l["events"]:
                k = e["kind"]
                if k == "placed":
                    armies[e["territory"]] += e["count"]
                elif k == "battle":
                    armies[e["from"]] -= e["attacker_losses"]
                    armies[e["to"]] -= e["defender_losses"]
                    acc["combat_loss"] += e["attacker_losses"] + e["defender_losses"]
                elif k == "conquered":
                    owner[e["to"]] = e["player"]
                elif k in ("moved", "army_moved"):
                    armies[e["from"]] -= e["count"]
                    armies[e["to"]] += e["count"]
                elif k == "attrition":
                    armies[e["territory"]] -= e["count"]
                    acc["attrition_loss"] += e["count"]
                    by_agent[names[e["player"]]] += e["count"]
        elif l["type"] == "turn_end":
            winter = f["winter_every"] and l["round"] % f["winter_every"] == 0
            total = sum(armies)
            over = 0
            # Marshals' forage trains (marshal ruleset), from the turn_end snapshot.
            mr = h["rules"].get("marshals", {})
            train = defaultdict(int)
            for m in l.get("marshals", []):
                if m["territory"] is not None:
                    train[m["territory"]] += mr.get("train_base", 4) + mr.get("train_step", 2) * m["supply"]
            for t, a in enumerate(armies):
                lt = max(1, math.floor(lim[t] * f["winter_factor"])) if winter else lim[t]
                over += max(0, a - lt - train[t])
            acc["max_stack"] += max(armies)
            stack_sum += max(armies)
            acc["over_share"] += over / max(total, 1)
            alive = sum(l["alive"])
            acc["spread"] += sum(1 for a in armies if a > 1) / max(alive, 1)
            snaps += 1
    acc["snaps"] += snaps
    game_stack.append(stack_sum / max(snaps, 1))
    acc["games"] += 1
    acc["turns"] += lines[-1]["turns"]
    acc["turn_limit"] += lines[-1]["reason"] == "turn_limit"

g, s = acc["games"], max(acc["snaps"], 1)
print(f"games {int(g)}  turns {acc['turns'] / g:.0f}  turn-limit {acc['turn_limit'] / g:.0%}  "
      f"max stack {acc['max_stack'] / s:.1f}  armies over limit {acc['over_share'] / s:.0%}  "
      f"spread {acc['spread'] / s:.1f}  attrition/game {acc['attrition_loss'] / g:.0f}  "
      f"combat/game {acc['combat_loss'] / g:.0f}")
game_stack.sort()
print(f"  median game's mean largest stack {game_stack[len(game_stack) // 2]:.1f}; attrition per game by agent: "
      + ", ".join(f"{a} {v / g:.0f}" for a, v in sorted(by_agent.items())))
