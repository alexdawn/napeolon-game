#!/usr/bin/env python3
"""Battles and army sizes from game logs, for the marshal ruleset (docs/rules-napoleonic.md).

Usage: tools/marshal_stats.py runs/x/logs/*.jsonl[.gz]

Per run: games, mean player-turns, turn-limit share, battles per game split into army vs
army, army vs garrison (either side) and garrison skirmishes (no army involved), the share of
battles won by the attacker in each class, the mean largest stack (any territory), the mean
size of fielded armies at turn ends, marshals lost per game and levels taken by skill.
"""
import json
import sys
from collections import Counter, defaultdict

from logio import open_log

acc = defaultdict(float)
skills = Counter()
for path in sys.argv[1:]:
    with open_log(path) as fh:
        lines = [json.loads(l) for l in fh]
    if not lines or lines[-1].get("type") != "result":
        continue
    acc["games"] += 1
    acc["turns"] += lines[-1]["turns"]
    acc["turn_limit"] += lines[-1]["reason"] == "turn_limit"
    armies = list(lines[1]["armies"])
    for l in lines:
        if l["type"] == "action":
            ev = l["events"]
            kind = l["action"]["kind"]
            for i, e in enumerate(ev):
                k = e["kind"]
                if k == "army_battle":
                    cls = "army_army" if e["attacker"] is not None and e["defender"] is not None else "army_garrison"
                    acc[cls] += 1
                    acc[cls + "_won"] += e["attacker_won"]
                elif k == "battle" and kind in ("blitz", "attack"):
                    if not any(x["kind"] == "army_battle" for x in ev[i + 1:]):
                        acc["skirmish"] += 1
                        acc["skirmish_won"] += any(x["kind"] == "conquered" and x["to"] == e["to"] for x in ev[i + 1:])
                if k == "battle":
                    acc["losses"] += e["attacker_losses"] + e["defender_losses"]
                elif k == "army_losses":
                    acc["losses"] += e["count"]
                    acc["joined_losses"] += e["count"]
                elif k == "pursuit":
                    acc["losses"] += e["count"]
                    acc["retreat_losses"] += e["count"]
                    acc["pursuit_losses"] += e["pursuit"]
                elif k == "army_joined":
                    acc["join_att" if e["player"] == l["player"] else "join_def"] += 1
                    acc["join_units"] += e["count"]
                elif k == "retreat":
                    acc["retreat_att" if e["attacker"] else "retreat_def"] += 1
                elif k == "marshal_lost":
                    acc["lost"] += 1
                    if e.get("fate"):
                        acc["fate_" + e["fate"]] += 1
                elif k == "marshal_level":
                    skills[e["skill"]] += 1
                # totals for the largest stack
                if k == "placed":
                    armies[e["territory"]] += e["count"]
                elif k == "battle":
                    armies[e["from"]] -= e["attacker_losses"]
                    armies[e["to"]] -= e["defender_losses"]
                elif k in ("moved", "army_moved"):
                    armies[e["from"]] -= e["count"]
                    armies[e["to"]] += e["count"]
                elif k in ("attrition", "army_losses", "pursuit"):
                    armies[e["territory"]] -= e["count"]
        elif l["type"] == "turn_end":
            acc["snaps"] += 1
            acc["max_stack"] += max(armies)
            fielded = [m["units"] for m in l.get("marshals", []) if m["territory"] is not None]
            if fielded:
                acc["army_size"] += sum(fielded) / len(fielded)
                acc["army_snaps"] += 1

g = acc["games"]
pct = lambda k: f"{acc[k + '_won'] / acc[k]:.0%}" if acc[k] else "-"
print(f"games {int(g)}  turns {acc['turns'] / g:.0f}  turn-limit {acc['turn_limit'] / g:.0%}  "
      f"battles/game: army-army {acc['army_army'] / g:.1f} ({pct('army_army')} attacker wins), "
      f"army-garrison {acc['army_garrison'] / g:.1f} ({pct('army_garrison')}), "
      f"skirmish {acc['skirmish'] / g:.1f} ({pct('skirmish')})")
print(f"  mean largest stack {acc['max_stack'] / max(acc['snaps'], 1):.1f}  "
      f"mean fielded army {acc['army_size'] / max(acc['army_snaps'], 1):.1f}  "
      f"marshals lost/game {acc['lost'] / g:.1f} (killed {acc['fate_killed'] / g:.1f}, captured {acc['fate_captured'] / g:.1f})  levels: {dict(skills)}")
print(f"  joins/game: attacker {acc['join_att'] / g:.1f}, defender {acc['join_def'] / g:.1f} ({acc['join_units'] / max(acc['join_att'] + acc['join_def'], 1):.1f} units each)")
print(f"  retreats/game: attacker {acc['retreat_att'] / g:.1f}, defender {acc['retreat_def'] / g:.1f}  "
      f"combat losses/game {acc['losses'] / g:.0f}: retreating {acc['retreat_losses'] / max(acc['losses'], 1):.1%} "
      f"(pursuit dice {acc['pursuit_losses'] / max(acc['losses'], 1):.1%}), joined armies {acc['joined_losses'] / max(acc['losses'], 1):.1%}")
