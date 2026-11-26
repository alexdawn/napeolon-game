#!/usr/bin/env python3
"""Card-trading behaviour per agent from game logs: how often optional trades are taken or
held, forced trades, and armies per trade.

Usage: tools/card_stats.py runs/x/logs/*.jsonl[.gz]

Hands are rebuilt from events (see docs/log-format.md, "Hand order"). A decision is an
*optional* trade opportunity when it is made in the `reinforce` phase, the hand holds a valid
set, and the hand is below the forced-trade size; the agent then either trades (`took`) or
places (`held`). Under fixed values, `took_max` counts optional trades worth 10, and
`held_with_max` counts holds while a 10-set was available.
"""
import json
import sys
from collections import defaultdict
from itertools import combinations

from logio import open_log

VALUE = {"infantry": 4, "cavalry": 6, "artillery": 8}


def set_value_fixed(cards):
    """Mirror of engine::cards::set_value_fixed; None if not a set."""
    kinds = [c["kind"] for c in cards]
    wilds = kinds.count("wild")
    real = sorted(set(k for k in kinds if k != "wild"))
    if len(real) == 1:
        return max(10, VALUE[real[0]]) if wilds else VALUE[real[0]]
    if (wilds, len(real)) in ((0, 3), (1, 2), (3, 0)):
        return 10
    return None


def best_set(hand):
    vals = [v for c in combinations(hand, 3) if (v := set_value_fixed(list(c))) is not None]
    return max(vals) if vals else None


acc = defaultdict(lambda: defaultdict(int))
for path in sys.argv[1:]:
    with open_log(path) as f:
        lines = [json.loads(line) for line in f]
    header = lines[0]
    forced_size = header.get("rules", {}).get("forced_trade_hand", 5)
    seat_agent = {p["seat"]: p["name"].rsplit("#", 1)[0] for p in header["players"]}
    hands = defaultdict(list)
    for d in lines:
        if d.get("type") != "action":
            continue
        p, act, a = d["player"], d["action"], acc[seat_agent[d["player"]]]
        hand = hands[p]
        best = best_set(hand)
        if d["phase"] == "reinforce" and best is not None and len(hand) < forced_size:
            a["optional"] += 1
            if act["kind"] == "trade_cards":
                a["took"] += 1
                a["took_max"] += best_set([hand[i] for i in act["cards"]]) == 10
            else:
                a["held"] += 1
                a["held_with_max"] += best == 10
        elif act["kind"] == "trade_cards":
            a["forced"] += 1
        for e in d["events"]:
            k = e["kind"]
            if k == "card_drawn":
                hands[e["player"]].append(e["card"])
            elif k == "cards_traded":
                for i in sorted(act["cards"], reverse=True):
                    del hands[e["player"]][i]
                acc[seat_agent[e["player"]]]["trades"] += 1
                acc[seat_agent[e["player"]]]["trade_armies"] += e["armies"]
            elif k == "eliminated":
                hands[e["by"]].extend(hands[e["player"]])
                hands[e["player"]] = []

cols = ["optional", "took", "held", "took_max", "held_with_max", "forced", "trades", "armies/trade"]
print(f"{'agent':<70} " + " ".join(f"{c:>13}" for c in cols))
for agent, a in sorted(acc.items()):
    a["armies/trade"] = f"{a['trade_armies'] / a['trades']:.2f}" if a["trades"] else "-"
    print(f"{agent:<70} " + " ".join(f"{a[c]:>13}" for c in cols))
