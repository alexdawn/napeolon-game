#!/usr/bin/env python3
"""How long each agent thinks per turn, from traced game logs.

Usage: tools/turn_times.py runs/x/*.jsonl[.gz]
Sums `decision.stats.time_us` over each player-turn (searching agents only; forced moves cost
~0) and reports per agent: decisions per turn, and mean / median / p90 / max seconds per turn.
"""
import json
import sys
from collections import defaultdict

from logio import open_log

per_turn = defaultdict(lambda: defaultdict(float))  # agent -> (file, turn) -> seconds
decisions = defaultdict(lambda: defaultdict(int))
for path in sys.argv[1:]:
    with open_log(path) as f:
        for line in f:
            d = json.loads(line)
            if d.get("type") != "action" or d["turn"] == 0:
                continue
            dec = d.get("decision") or {}
            st = dec.get("stats") or {}
            if "time_us" not in st:
                continue
            agent = dec["agent"].rsplit("#", 1)[0]
            per_turn[agent][(path, d["turn"])] += st["time_us"] / 1e6
            decisions[agent][(path, d["turn"])] += 1


def pct(xs, q):
    return xs[min(len(xs) - 1, int(q * len(xs)))]


print(f"{'agent':<62} {'turns':>6} {'dec/turn':>8} {'mean s':>7} {'median':>7} {'p90':>7} {'max':>7}")
for agent in sorted(per_turn):
    xs = sorted(per_turn[agent].values())
    n = len(xs)
    dpt = sum(decisions[agent].values()) / n
    print(f"{agent:<62} {n:>6} {dpt:>8.1f} {sum(xs) / n:>7.2f} {pct(xs, 0.5):>7.2f} {pct(xs, 0.9):>7.2f} {xs[-1]:>7.2f}")
